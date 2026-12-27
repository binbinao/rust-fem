//! Mesh import workflow: detect the MSH format, convert 4.x/binary inputs via
//! Gmsh, validate structure, and atomically persist the 2.2 ASCII file into the
//! Analysis Case directory before replacing the in-memory Mesh.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rust_fem::error::FemError;
use rust_fem::mesh::Mesh;

use crate::gmsh::{self, GmshConfig, GmshError};
use crate::project_io;
use crate::temp::TempDir;

const HEADER_PROBE_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImportProgress {
    Stage(String),
    Log(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MshFileFormat {
    Gmsh22Ascii,
    RequiresConversion { version: String, binary: bool },
}

#[derive(Debug)]
pub(crate) struct ImportedMesh {
    pub mesh: Mesh,
    pub relative_mesh_path: PathBuf,
    pub converted: bool,
}

fn temp_dir(tag: &str) -> Result<TempDir, GmshError> {
    TempDir::new(tag)
        .map_err(|error| GmshError::Io(format!("failed to create temporary directory: {error}")))
}

/// Inspect the `$MeshFormat` header without reading the entire mesh file.
pub(crate) fn detect_msh_format(path: &Path) -> Result<MshFileFormat, GmshError> {
    let file = File::open(path).map_err(|error| {
        GmshError::Io(format!("failed to open Mesh '{}': {error}", path.display()))
    })?;
    let mut prefix = Vec::new();
    file.take(HEADER_PROBE_BYTES)
        .read_to_end(&mut prefix)
        .map_err(|error| {
            GmshError::Io(format!("failed to read Mesh '{}': {error}", path.display()))
        })?;
    let text = String::from_utf8_lossy(&prefix);
    let mut lines = text.lines();
    let mut format_line = None;
    for line in lines.by_ref() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "$MeshFormat" {
            format_line = lines.find(|line| !line.trim().is_empty());
            break;
        }
        return Err(GmshError::MeshParse(FemError::GmshParse(format!(
            "missing $MeshFormat section (found '{trimmed}')"
        ))));
    }
    let Some(format_line) = format_line else {
        return Err(GmshError::MeshParse(FemError::GmshParse(
            "missing $MeshFormat section".into(),
        )));
    };
    let parts: Vec<&str> = format_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Err(GmshError::MeshParse(FemError::GmshParse(format!(
            "malformed $MeshFormat line: '{format_line}'"
        ))));
    }
    let version_token = parts[0];
    let version: f64 = version_token.parse().map_err(|_| {
        GmshError::MeshParse(FemError::GmshParse(format!(
            "invalid Gmsh version '{version_token}'"
        )))
    })?;
    let file_type: u32 = parts[1].parse().map_err(|_| {
        GmshError::MeshParse(FemError::GmshParse(format!(
            "invalid $MeshFormat file type '{}'",
            parts[1]
        )))
    })?;
    if (version - 2.2).abs() <= 1e-12 && file_type == 0 {
        Ok(MshFileFormat::Gmsh22Ascii)
    } else {
        Ok(MshFileFormat::RequiresConversion {
            version: version_token.to_string(),
            binary: file_type != 0,
        })
    }
}

/// Parse-level structural checks only; full `validate` is intentionally not
/// run during import.
pub(crate) fn structural_check(mesh: &Mesh) -> Result<(), FemError> {
    if mesh.nodes.is_empty() {
        return Err(FemError::Mesh("mesh contains no nodes".into()));
    }
    for (index, node) in mesh.nodes.iter().enumerate() {
        if !node.iter().all(|value| value.is_finite()) {
            return Err(FemError::Mesh(format!(
                "node {index} has non-finite coordinates"
            )));
        }
    }
    for cell in &mesh.cells {
        if cell.nodes.len() != cell.cell_type.node_count() {
            return Err(FemError::Mesh(format!(
                "cell {} has {} nodes, expected {} for {:?}",
                cell.id,
                cell.nodes.len(),
                cell.cell_type.node_count(),
                cell.cell_type
            )));
        }
        for &node in &cell.nodes {
            if node >= mesh.nodes.len() {
                return Err(FemError::Mesh(format!(
                    "cell {} references out-of-range node {node}",
                    cell.id
                )));
            }
        }
    }
    let domain_cells = mesh.domain_cells().len();
    if domain_cells == 0 {
        return Err(FemError::Mesh(format!(
            "mesh has no {}-dimensional domain cells",
            mesh.dim
        )));
    }
    Ok(())
}

/// Read and structurally check a Gmsh 2.2 ASCII mesh file.
pub(crate) fn parse_2_2_checked(path: &Path) -> Result<Mesh, GmshError> {
    let mesh = project_io::read_mesh_22(path).map_err(GmshError::MeshParse)?;
    structural_check(&mesh).map_err(GmshError::MeshParse)?;
    Ok(mesh)
}

struct PreparedMesh {
    mesh: Mesh,
    stage_source: PathBuf,
    converted: bool,
    _temp_dir: Option<TempDir>,
}

fn prepare_mesh(
    input: &Path,
    gmsh_config: &GmshConfig,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(ImportProgress),
) -> Result<PreparedMesh, GmshError> {
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    if !input.is_file() {
        return Err(GmshError::Io(format!(
            "Mesh file '{}' does not exist or is not a regular file",
            input.display()
        )));
    }
    match detect_msh_format(input)? {
        MshFileFormat::Gmsh22Ascii => {
            on_progress(ImportProgress::Stage("Reading Gmsh 2.2 ASCII Mesh…".into()));
            if is_cancelled() {
                return Err(GmshError::Cancelled);
            }
            let mesh = parse_2_2_checked(input)?;
            if is_cancelled() {
                return Err(GmshError::Cancelled);
            }
            Ok(PreparedMesh {
                mesh,
                stage_source: input.to_path_buf(),
                converted: false,
                _temp_dir: None,
            })
        }
        MshFileFormat::RequiresConversion { version, binary } => {
            on_progress(ImportProgress::Stage(format!(
                "Converting MSH {version}{} to Gmsh 2.2 ASCII…",
                if binary { " binary" } else { "" }
            )));
            let temp_dir = temp_dir("mesh-import")?;
            let converted_path = temp_dir.path().join("converted.msh");
            gmsh::convert_to_msh22(
                gmsh_config,
                input,
                &converted_path,
                is_cancelled,
                &mut |line| on_progress(ImportProgress::Log(line.to_string())),
            )?;
            if is_cancelled() {
                return Err(GmshError::Cancelled);
            }
            on_progress(ImportProgress::Stage("Parsing converted Mesh…".into()));
            let mesh = parse_2_2_checked(&converted_path)?;
            if is_cancelled() {
                return Err(GmshError::Cancelled);
            }
            Ok(PreparedMesh {
                mesh,
                stage_source: converted_path,
                converted: true,
                _temp_dir: Some(temp_dir),
            })
        }
    }
}

/// Parse an `.msh` file for `Open Analysis Case`, converting 4.x/binary inputs
/// through a temporary 2.2 ASCII file without overwriting the source.
pub(crate) fn load_mesh_for_open(
    input: &Path,
    gmsh_config: &GmshConfig,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(ImportProgress),
) -> Result<Mesh, GmshError> {
    let prepared = prepare_mesh(input, gmsh_config, is_cancelled, on_progress)?;
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    Ok(prepared.mesh)
}

/// Import `input` into `project_dir`, replacing `project_dir/<input file name>`
/// atomically after parsing and structural checks succeed. Existing files are
/// only overwritten when `allow_overwrite` is true.
pub(crate) fn import_mesh(
    input: &Path,
    project_dir: &Path,
    gmsh_config: &GmshConfig,
    allow_overwrite: bool,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(ImportProgress),
) -> Result<ImportedMesh, GmshError> {
    let Some(file_name) = input.file_name() else {
        return Err(GmshError::Io(format!(
            "Mesh import path '{}' has no file name",
            input.display()
        )));
    };
    let relative_mesh_path = PathBuf::from(file_name);
    let target = project_dir.join(file_name);
    let prepared = prepare_mesh(input, gmsh_config, is_cancelled, on_progress)?;
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    on_progress(ImportProgress::Stage("Saving Mesh to project…".into()));
    stage_copy(
        &prepared.stage_source,
        project_dir,
        &target,
        allow_overwrite,
        is_cancelled,
    )?;
    Ok(ImportedMesh {
        mesh: prepared.mesh,
        relative_mesh_path,
        converted: prepared.converted,
    })
}

fn stage_copy(
    source: &Path,
    project_dir: &Path,
    target: &Path,
    allow_overwrite: bool,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<(), GmshError> {
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    if same_file(source, target) {
        return Ok(());
    }
    if target.exists() && !allow_overwrite {
        return Err(GmshError::Io(format!(
            "Mesh file '{}' already exists; overwrite was not confirmed",
            target.display()
        )));
    }
    fs::create_dir_all(project_dir).map_err(|error| {
        GmshError::Io(format!(
            "failed to create project directory '{}': {error}",
            project_dir.display()
        ))
    })?;
    let Some(file_name) = target.file_name() else {
        return Err(GmshError::Io(format!(
            "Mesh target '{}' has no file name",
            target.display()
        )));
    };
    let mut staging_name = OsString::from(".");
    staging_name.push(file_name);
    staging_name.push(format!(".{}.{}.tmp", std::process::id(), unique_nonce()));
    let staging = project_dir.join(staging_name);
    if let Err(error) = fs::copy(source, &staging) {
        let _ = fs::remove_file(&staging);
        return Err(GmshError::Io(format!(
            "failed to stage Mesh '{}': {error}",
            target.display()
        )));
    }
    if is_cancelled() {
        let _ = fs::remove_file(&staging);
        return Err(GmshError::Cancelled);
    }
    if let Err(error) = fs::rename(&staging, target) {
        let _ = fs::remove_file(&staging);
        return Err(GmshError::Io(format!(
            "failed to replace Mesh '{}': {error}",
            target.display()
        )));
    }
    Ok(())
}

/// Persist `source` into `project_dir` under `target` using a staged copy and
/// atomic rename. Used by both `.msh` import and CAD mesh generation.
pub(crate) fn stage_file(
    source: &Path,
    project_dir: &Path,
    target: &Path,
    allow_overwrite: bool,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<(), GmshError> {
    stage_copy(source, project_dir, target, allow_overwrite, is_cancelled)
}

fn unique_nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE_2D_MSH: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
2
1 1 "bottom"
2 10 "domain"
$EndPhysicalNames
$Nodes
4
1 0 0 0
2 1 0 0
3 1 1 0
4 0 1 0
$EndNodes
$Elements
3
1 2 2 10 1 1 2 3
2 2 2 10 1 1 3 4
3 1 2 1 1 1 2
$EndElements
"#;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "rust-fem-import-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_2_2_ascii_4_2_ascii_and_binary_headers() {
        let dir = temp_dir("detect");
        let v22 = dir.join("v22.msh");
        std::fs::write(&v22, SIMPLE_2D_MSH).unwrap();
        assert_eq!(detect_msh_format(&v22).unwrap(), MshFileFormat::Gmsh22Ascii);

        let v42 = dir.join("v42.msh");
        std::fs::write(&v42, "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n").unwrap();
        assert_eq!(
            detect_msh_format(&v42).unwrap(),
            MshFileFormat::RequiresConversion {
                version: "4.2".into(),
                binary: false
            }
        );

        let binary = dir.join("binary.msh");
        std::fs::write(&binary, b"$MeshFormat\n2.2 1 8\n\x00\x01\x02").unwrap();
        assert_eq!(
            detect_msh_format(&binary).unwrap(),
            MshFileFormat::RequiresConversion {
                version: "2.2".into(),
                binary: true
            }
        );

        let malformed = dir.join("malformed.msh");
        std::fs::write(&malformed, "not a mesh\n").unwrap();
        assert!(matches!(
            detect_msh_format(&malformed),
            Err(GmshError::MeshParse(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_2_2_ascii_copies_into_project_without_gmsh() {
        let dir = temp_dir("direct");
        let source_dir = dir.join("source");
        let project_dir = dir.join("project");
        std::fs::create_dir_all(&source_dir).unwrap();
        std::fs::create_dir_all(&project_dir).unwrap();
        let input = source_dir.join("part.msh");
        std::fs::write(&input, SIMPLE_2D_MSH).unwrap();

        let mut stages = Vec::new();
        let imported = import_mesh(
            &input,
            &project_dir,
            &GmshConfig::without_gmsh(),
            false,
            &|| false,
            &mut |progress| match progress {
                ImportProgress::Stage(stage) => stages.push(stage),
                ImportProgress::Log(_) => {}
            },
        )
        .expect("2.2 ASCII import should not require Gmsh");
        assert_eq!(imported.mesh.nodes.len(), 4);
        assert_eq!(imported.mesh.domain_cells().len(), 2);
        assert_eq!(imported.mesh.physical_groups.len(), 2);
        assert_eq!(imported.relative_mesh_path, PathBuf::from("part.msh"));
        assert!(!imported.converted);
        assert_eq!(
            std::fs::read_to_string(project_dir.join("part.msh")).unwrap(),
            SIMPLE_2D_MSH
        );
        assert!(stages.iter().any(|stage| stage.contains("Reading")));
        assert!(stages.iter().any(|stage| stage.contains("Saving")));
        // No staging leftovers.
        assert_eq!(
            std::fs::read_dir(&project_dir).unwrap().count(),
            1,
            "only the imported mesh file should remain in the project directory"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_element_types_report_explicit_errors() {
        let dir = temp_dir("unsupported");
        let project_dir = dir.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        let wedge = dir.join("wedge.msh");
        let wedge_mesh = SIMPLE_2D_MSH.replace(
            "3\n1 2 2 10 1 1 2 3\n2 2 2 10 1 1 3 4\n3 1 2 1 1 1 2",
            "1\n1 6 2 10 1 1 2 3 4 1 2",
        );
        std::fs::write(&wedge, wedge_mesh).unwrap();
        let error = import_mesh(
            &wedge,
            &project_dir,
            &GmshConfig::without_gmsh(),
            false,
            &|| false,
            &mut |_| {},
        )
        .unwrap_err();
        let message = error.to_string();
        assert!(matches!(error, GmshError::MeshParse(_)));
        assert!(message.contains("Prism6") && message.contains("unsupported"));
        assert!(!project_dir.join("wedge.msh").exists());

        let high_order = dir.join("quad9.msh");
        let high_order_mesh = SIMPLE_2D_MSH.replace(
            "3\n1 2 2 10 1 1 2 3\n2 2 2 10 1 1 3 4\n3 1 2 1 1 1 2",
            "1\n1 10 2 10 1 1 2 3 4 1 2 3 4 1 2",
        );
        std::fs::write(&high_order, high_order_mesh).unwrap();
        let error = import_mesh(
            &high_order,
            &project_dir,
            &GmshConfig::without_gmsh(),
            false,
            &|| false,
            &mut |_| {},
        )
        .unwrap_err();
        let message = error.to_string();
        assert!(matches!(error, GmshError::MeshParse(_)));
        assert!(message.contains("second-order"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_failure_preserves_existing_target_and_cleans_staging() {
        let dir = temp_dir("preserve");
        let source_dir = dir.join("source");
        let project_dir = dir.join("project");
        std::fs::create_dir_all(&source_dir).unwrap();
        std::fs::create_dir_all(&project_dir).unwrap();
        let target = project_dir.join("mesh.msh");
        std::fs::write(&target, "old target contents").unwrap();
        let input = source_dir.join("mesh.msh");
        std::fs::write(
            &input,
            "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\nnone\n",
        )
        .unwrap();

        let result = import_mesh(
            &input,
            &project_dir,
            &GmshConfig::without_gmsh(),
            true,
            &|| false,
            &mut |_| {},
        );
        assert!(matches!(result, Err(GmshError::MeshParse(_))));
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "old target contents"
        );
        assert_eq!(std::fs::read_dir(&project_dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn staging_cancel_before_rename_preserves_target_and_removes_temp_file() {
        let dir = temp_dir("stage-cancel");
        let project_dir = dir.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        let source = dir.join("source.msh");
        std::fs::write(&source, "new mesh bytes").unwrap();
        let target = project_dir.join("mesh.msh");
        std::fs::write(&target, "old target bytes").unwrap();
        let checks = std::cell::Cell::new(0usize);
        let is_cancelled = || {
            let current = checks.get();
            checks.set(current + 1);
            current >= 1
        };
        let result = stage_copy(&source, &project_dir, &target, true, &is_cancelled);
        assert!(matches!(result, Err(GmshError::Cancelled)));
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "old target bytes"
        );
        assert_eq!(std::fs::read_dir(&project_dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn structural_check_rejects_mesh_without_domain_cells() {
        let mesh = Mesh {
            dim: 2,
            nodes: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            cells: Vec::new(),
            physical_groups: vec![rust_fem::mesh::PhysicalGroup {
                dimension: 2,
                tag: 10,
                name: Some("domain".into()),
            }],
        };
        let error = structural_check(&mesh).unwrap_err();
        match error {
            FemError::Mesh(message) => {
                assert!(
                    message.contains("domain cells"),
                    "unexpected message: {message}"
                );
            }
            other => panic!("expected structural Mesh error, got {other:?}"),
        }
    }
}
