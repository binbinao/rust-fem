//! CAD / `.geo` mesh generation workflow: run the Gmsh adapter into a
//! temporary 2.2 ASCII file, parse/structurally check it, then atomically
//! persist it into the Analysis Case directory.

use std::path::{Path, PathBuf};

use crate::gmsh::{self, GmshConfig, GmshError};
use crate::mesh_import::{self, ImportProgress, ImportedMesh, MshFileFormat};
use crate::temp::TempDir;

/// Target `.msh` path for a geometry input: `<geometry stem>.msh` inside the
/// project directory.
pub(crate) fn generated_mesh_target(
    geometry: &Path,
    project_dir: &Path,
) -> Result<(PathBuf, PathBuf), GmshError> {
    gmsh::classify_geometry(geometry)?;
    let Some(stem) = geometry.file_stem() else {
        return Err(GmshError::Io(format!(
            "几何路径 '{}' 没有文件主名",
            geometry.display()
        )));
    };
    let mut file_name = stem.to_os_string();
    file_name.push(".msh");
    let relative = PathBuf::from(file_name);
    Ok((project_dir.join(&relative), relative))
}

pub(crate) fn generate_mesh_to_project(
    geometry: &Path,
    project_dir: &Path,
    max_element_size: Option<f64>,
    gmsh_config: &GmshConfig,
    allow_overwrite: bool,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(ImportProgress),
) -> Result<ImportedMesh, GmshError> {
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    if let Some(size) = max_element_size
        && (!size.is_finite() || size <= 0.0)
    {
        return Err(GmshError::InvalidParameter(format!(
            "最大单元尺寸必须为有限正数，当前为 {size}"
        )));
    }
    let (target, relative_mesh_path) = generated_mesh_target(geometry, project_dir)?;
    let work_dir = TempDir::new("mesh-generate")
        .map_err(|error| GmshError::Io(format!("创建临时目录失败: {error}")))?;
    let generated_path = work_dir.path().join("generated.msh");

    on_progress(ImportProgress::Stage("正在使用 Gmsh 生成 Mesh…".into()));
    let info = gmsh::generate_mesh(
        gmsh_config,
        geometry,
        max_element_size,
        &generated_path,
        is_cancelled,
        &mut |line| on_progress(ImportProgress::Log(line.to_string())),
    )?;
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    on_progress(ImportProgress::Stage(format!(
        "已生成 {}D Mesh（{} 个域实体 / {} 个边界实体）；正在解析…",
        info.dim, info.domain_entities, info.boundary_entities
    )));
    match mesh_import::detect_msh_format(&generated_path)? {
        MshFileFormat::Gmsh22Ascii => {}
        MshFileFormat::RequiresConversion { version, binary } => {
            return Err(GmshError::Geometry(format!(
                "Gmsh 生成的 MSH {version}{} 不是要求的 2.2 ASCII",
                if binary { " 二进制" } else { "" }
            )));
        }
    }
    let mesh = mesh_import::parse_2_2_checked(&generated_path)?;
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    on_progress(ImportProgress::Stage("正在保存 Mesh 到项目…".into()));
    mesh_import::stage_file(
        &generated_path,
        project_dir,
        &target,
        allow_overwrite,
        is_cancelled,
    )?;
    Ok(ImportedMesh {
        mesh,
        relative_mesh_path,
        converted: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_path_uses_geometry_stem_and_rejects_iges() {
        let dir = Path::new("/tmp/project");
        let (target, relative) =
            generated_mesh_target(Path::new("/inputs/plate.step"), dir).unwrap();
        assert_eq!(relative, PathBuf::from("plate.msh"));
        assert_eq!(target, PathBuf::from("/tmp/project/plate.msh"));

        let error = generated_mesh_target(Path::new("/inputs/shape.igs"), dir).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("IGES"), "got: {message}");
        assert!(message.contains("仅曲面"), "got: {message}");
    }
}
