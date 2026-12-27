//! Throwaway prototype: verify the Gmsh CLI + MSH 2.2 file-exchange pipeline.
//!
//! This is NOT production code. It tests the decisions of tickets 05 and 09:
//! - probe `gmsh` binary/version (>= 4.0)
//! - probe CAD geometry (STEP/STP, IGES/IGS, BREP) via Gmsh CLI
//! - generate 2D Tri3 / 3D Tet4 meshes in MSH 2.2 ASCII with boundary
//!   physical groups `curve_<tag>` / `surface_<tag>` plus a `domain` group
//! - parse the generated mesh with the existing `rust-fem` Gmsh 2.2 parser
//! - bind physical groups in a real `LinearStaticAnalysis::run` solve
//! - parse existing 2.2 `.msh` and `.geo` fixtures
//! - convert MSH 4.2 (ASCII and binary) to 2.2 via Gmsh CLI and parse it
//! - expose duplicate domain cells from a 4.2 -> 2.2 multi-group conversion
//! - exercise failure paths: missing binary, old version, non-zero exit, kill

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rust_fem::analysis::LinearStaticAnalysis;
use rust_fem::io::config::CaseConfig;
use rust_fem::mesh::{CellType, Mesh, read_gmsh_22};

const MIN_GMSH_MAJOR: u32 = 4;

#[derive(Debug)]
enum GmshError {
    NotFound(String),
    UnsupportedVersion(String),
    SpawnFailed(String),
    NonZeroExit {
        stage: &'static str,
        code: Option<i32>,
        log_tail: String,
    },
    Io(String),
    Proto(String),
}

impl fmt::Display for GmshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(f, "GmshNotFound({path})"),
            Self::UnsupportedVersion(v) => write!(f, "GmshUnsupportedVersion({v})"),
            Self::SpawnFailed(e) => write!(f, "GmshSpawnFailed({e})"),
            Self::NonZeroExit {
                stage,
                code,
                log_tail,
            } => write!(
                f,
                "GmshNonZeroExit(stage={stage}, code={code:?}, tail={log_tail:?})"
            ),
            Self::Io(e) => write!(f, "Io({e})"),
            Self::Proto(e) => write!(f, "Proto({e})"),
        }
    }
}

fn log_tail(stdout: &str, stderr: &str) -> String {
    let combined = format!("{stdout}\n{stderr}");
    let lines: Vec<&str> = combined.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(8);
    lines[start..].join(" | ")
}

fn find_gmsh() -> PathBuf {
    if let Ok(path) = env::var("RUST_FEM_GMSH") {
        return PathBuf::from(path);
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join("gmsh");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    for fallback in ["/opt/homebrew/bin/gmsh", "/usr/local/bin/gmsh"] {
        let candidate = PathBuf::from(fallback);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("gmsh")
}

fn parse_leading_u32(s: &str) -> Option<u32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

fn parse_version_token(token: &str) -> Option<(u32, u32, u32)> {
    let mut parts = token.split('.');
    let major = parse_leading_u32(parts.next()?)?;
    let minor = parse_leading_u32(parts.next().unwrap_or("0")).unwrap_or(0);
    let patch = parse_leading_u32(parts.next().unwrap_or("0")).unwrap_or(0);
    Some((major, minor, patch))
}

fn probe_gmsh_at(path: &Path) -> Result<(String, (u32, u32, u32)), GmshError> {
    if !path.is_file() {
        return Err(GmshError::NotFound(path.display().to_string()));
    }
    let output = Command::new(path)
        .arg("--version")
        .output()
        .map_err(|e| GmshError::SpawnFailed(format!("{}: {e}", path.display())))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if !output.status.success() {
        return Err(GmshError::NonZeroExit {
            stage: "probe",
            code: output.status.code(),
            log_tail: log_tail(&stdout, &stderr),
        });
    }
    let text = format!("{} {}", stdout.trim(), stderr.trim()).trim().to_string();
    let token = text
        .split_whitespace()
        .find(|tok| tok.chars().next().is_some_and(|c| c.is_ascii_digit()));
    let version = token
        .and_then(parse_version_token)
        .ok_or_else(|| GmshError::UnsupportedVersion(text.clone()))?;
    if version.0 < MIN_GMSH_MAJOR {
        return Err(GmshError::UnsupportedVersion(format!("{text} (< {MIN_GMSH_MAJOR}.0)")));
    }
    Ok((text, version))
}

fn gmsh_quote(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{s}\"")
}

struct Captured {
    stdout: String,
}

fn run_gmsh(gmsh: &Path, args: &[String], stage: &'static str) -> Result<Captured, GmshError> {
    let output = Command::new(gmsh)
        .args(args)
        .output()
        .map_err(|e| GmshError::SpawnFailed(format!("{}: {e}", gmsh.display())))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if !output.status.success() {
        return Err(GmshError::NonZeroExit {
            stage,
            code: output.status.code(),
            log_tail: log_tail(&stdout, &stderr),
        });
    }
    Ok(Captured { stdout })
}

#[derive(Debug, Clone)]
struct GeometryInfo {
    dim: usize,
    domain_entities: Vec<u32>,
    boundary_entities: Vec<u32>,
}

fn probe_geometry(gmsh: &Path, cad: &Path, workdir: &Path) -> Result<GeometryInfo, GmshError> {
    let stem = cad
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("geometry");
    let ext = cad.extension().and_then(|s| s.to_str()).unwrap_or("dat");
    let script = workdir.join(format!("probe_{stem}_{ext}.geo"));
    let script_text = format!(
        "SetFactory(\"OpenCASCADE\");\n\
         Merge {};\n\
         vols() = Volume{{:}};\n\
         surfs() = Surface{{:}};\n\
         Printf(\"PROTO counts %g %g\", #vols(), #surfs());\n\
         For i In {{0:#vols()-1}}\n\
           Printf(\"PROTO V %g\", vols(i));\n\
         EndFor\n\
         For i In {{0:#surfs()-1}}\n\
           Printf(\"PROTO S %g\", surfs(i));\n\
         EndFor\n\
         If (#vols() > 0)\n\
           b() = Boundary{{ Volume{{:}}; }};\n\
           Printf(\"PROTO dim 3\");\n\
           For i In {{0:#b()-1}}\n\
             Printf(\"PROTO B %g\", b(i));\n\
           EndFor\n\
         Else\n\
           c() = Boundary{{ Surface{{:}}; }};\n\
           Printf(\"PROTO dim 2\");\n\
           For i In {{0:#c()-1}}\n\
             Printf(\"PROTO B %g\", c(i));\n\
           EndFor\n\
         EndIf\n",
        gmsh_quote(cad)
    );
    fs::write(&script, script_text).map_err(|e| GmshError::Io(e.to_string()))?;
    let args = vec![
        "-0".to_string(),
        script.display().to_string(),
        "-nopopup".to_string(),
        "-v".to_string(),
        "3".to_string(),
    ];
    let captured = run_gmsh(gmsh, &args, "probe")?;

    let mut dim: Option<usize> = None;
    let mut volumes = Vec::new();
    let mut surfaces = Vec::new();
    let mut boundary = BTreeSet::new();
    for line in captured.stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("PROTO dim ") {
            dim = rest.trim().parse::<usize>().ok();
        } else if let Some(rest) = trimmed.strip_prefix("PROTO V ") {
            if let Ok(v) = rest.trim().parse::<u32>() {
                volumes.push(v);
            }
        } else if let Some(rest) = trimmed.strip_prefix("PROTO S ") {
            if let Ok(v) = rest.trim().parse::<u32>() {
                surfaces.push(v);
            }
        } else if let Some(rest) = trimmed.strip_prefix("PROTO B ") {
            if let Ok(v) = rest.trim().parse::<u32>() {
                boundary.insert(v);
            }
        }
    }
    let dim = dim.ok_or_else(|| {
        GmshError::Proto(format!(
            "no dimension found in probe stdout: {}",
            captured.stdout
        ))
    })?;
    let domain_entities = if dim == 3 { volumes } else { surfaces };
    if dim != 2 && dim != 3 {
        return Err(GmshError::Proto(format!("unsupported dimension {dim}")));
    }
    if domain_entities.is_empty() || boundary.is_empty() {
        return Err(GmshError::Proto(format!(
            "empty geometry info: dim={dim}, domain={domain_entities:?}, boundary={boundary:?}"
        )));
    }
    Ok(GeometryInfo {
        dim,
        domain_entities,
        boundary_entities: boundary.into_iter().collect(),
    })
}

fn generate_mesh(
    gmsh: &Path,
    cad: &Path,
    max_size: f64,
    workdir: &Path,
    tag: &str,
) -> Result<(PathBuf, Mesh, GeometryInfo), GmshError> {
    let info = probe_geometry(gmsh, cad, workdir)?;
    let script = workdir.join(format!("mesh_{tag}.geo"));
    let output_msh = workdir.join(format!("mesh_{tag}.msh"));

    let mut text = String::new();
    text.push_str("SetFactory(\"OpenCASCADE\");\n");
    text.push_str(&format!("Merge {};\n", gmsh_quote(cad)));
    text.push_str("Mesh.MshFileVersion = 2.2;\n");
    text.push_str("Mesh.Binary = 0;\n");
    // Prototype finding: SaveAll=1 on Gmsh 5.0.0 writes all elements with
    // physical tag 0, losing physical-group binding. With SaveAll=0 we must
    // declare a domain physical group explicitly.
    text.push_str("Mesh.SaveAll = 0;\n");
    text.push_str(&format!("Mesh.MeshSizeMax = {max_size};\n"));
    for &tag in &info.boundary_entities {
        if info.dim == 2 {
            text.push_str(&format!("Physical Curve(\"curve_{tag}\") = {{{tag}}};\n"));
        } else {
            text.push_str(&format!("Physical Surface(\"surface_{tag}\") = {{{tag}}};\n"));
        }
    }
    let domain_list = info
        .domain_entities
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if info.dim == 2 {
        text.push_str(&format!("Physical Surface(\"domain\") = {{{domain_list}}};\n"));
    } else {
        text.push_str(&format!("Physical Volume(\"domain\") = {{{domain_list}}};\n"));
    }
    fs::write(&script, text).map_err(|e| GmshError::Io(e.to_string()))?;

    let dim_arg = if info.dim == 2 { "-2" } else { "-3" };
    let args = vec![
        dim_arg.to_string(),
        script.display().to_string(),
        "-o".to_string(),
        output_msh.display().to_string(),
        "-nopopup".to_string(),
        "-v".to_string(),
        "2".to_string(),
    ];
    run_gmsh(gmsh, &args, "mesh")?;

    let header = fs::read_to_string(&output_msh)
        .map_err(|e| GmshError::Io(e.to_string()))?
        .lines()
        .take(3)
        .collect::<Vec<_>>()
        .join("\\n");
    if !header.starts_with("$MeshFormat\\n2.2 0 8") {
        return Err(GmshError::Proto(format!(
            "output is not MSH 2.2 ASCII: {header:?}"
        )));
    }

    let mesh = read_gmsh_22(&output_msh)
        .map_err(|e| GmshError::Proto(format!("parser failed: {e}")))?;
    Ok((output_msh, mesh, info))
}

fn convert_to_msh22(gmsh: &Path, input: &Path, output: &Path) -> Result<(), GmshError> {
    let args = vec![
        input.display().to_string(),
        "-format".to_string(),
        "msh22".to_string(),
        "-o".to_string(),
        output.display().to_string(),
        "-save".to_string(),
        "-nopopup".to_string(),
        "-v".to_string(),
        "2".to_string(),
    ];
    run_gmsh(gmsh, &args, "convert")?;
    Ok(())
}

fn duplicate_domain_cells(mesh: &Mesh) -> Vec<(CellType, Vec<usize>, usize)> {
    let mut counts: BTreeMap<(u8, Vec<usize>), (CellType, usize)> = BTreeMap::new();
    for cell in mesh.cells.iter().filter(|c| c.cell_type.dim() == mesh.dim) {
        let key_type = card(cell.cell_type);
        let mut nodes = cell.nodes.clone();
        nodes.sort_unstable();
        counts
            .entry((key_type, nodes))
            .and_modify(|(_, n)| *n += 1)
            .or_insert((cell.cell_type, 1));
    }
    counts
        .into_iter()
        .filter(|(_, (_, n))| *n > 1)
        .map(|((_, nodes), (ct, n))| (ct, nodes, n))
        .collect()
}

fn card(ct: CellType) -> u8 {
    match ct {
        CellType::Point => 15,
        CellType::Line2 => 1,
        CellType::Tri3 => 2,
        CellType::Quad4 => 3,
        CellType::Tet4 => 4,
        CellType::Hex8 => 5,
    }
}

fn boundary_group_centroid(mesh: &Mesh, boundary_dim: usize, name: &str) -> Option<[f64; 3]> {
    let tag = mesh.find_physical_tag(boundary_dim, name).ok()?;
    let cells = mesh.boundary_cells(tag).ok()?;
    let mut nodes = BTreeSet::new();
    for cell in cells {
        for &n in &cell.nodes {
            nodes.insert(n);
        }
    }
    if nodes.is_empty() {
        return None;
    }
    let mut sum = [0.0; 3];
    for &n in &nodes {
        let p = mesh.nodes[n];
        for k in 0..3 {
            sum[k] += p[k];
        }
    }
    let count = nodes.len() as f64;
    Some([sum[0] / count, sum[1] / count, sum[2] / count])
}

fn boundary_group_names(mesh: &Mesh) -> Vec<String> {
    let bdim = mesh.dim - 1;
    mesh.physical_groups
        .iter()
        .filter(|g| g.dimension == bdim)
        .filter_map(|g| g.name.clone())
        .collect()
}

fn pick_boundary_groups(mesh: &Mesh) -> Option<(String, String)> {
    let bdim = mesh.dim - 1;
    let mut best_min: Option<(f64, String)> = None;
    let mut best_max: Option<(f64, String)> = None;
    for name in boundary_group_names(mesh) {
        let Some(centroid) = boundary_group_centroid(mesh, bdim, &name) else {
            continue;
        };
        let x = centroid[0];
        if best_min.as_ref().is_none_or(|(bx, _)| x < *bx) {
            best_min = Some((x, name.clone()));
        }
        if best_max.as_ref().is_none_or(|(bx, _)| x > *bx) {
            best_max = Some((x, name));
        }
    }
    match (best_min, best_max) {
        (Some((_, clamp)), Some((_, load))) if clamp != load => Some((clamp, load)),
        _ => None,
    }
}

fn run_solve(mesh: &Mesh, clamp: &str, load: &str) -> Result<(f64, f64), String> {
    let dim = mesh.dim;
    let kind = if dim == 2 { "PlaneStress" } else { "ThreeDimensional" };
    let components = if dim == 2 { "[0, 1]" } else { "[0, 1, 2]" };
    let json = format!(
        r#"{{
  "mesh_path": "/prototype/mesh.msh",
  "material": {{"youngs_modulus": 200000000000.0, "poisson_ratio": 0.3, "kind": "{kind}"}},
  "dirichlet": [{{"group": "{clamp}", "components": {components}}}],
  "surface_tractions": [{{"group": "{load}", "traction": [1000000.0, 0.0, 0.0]}}],
  "body_force": [0.0, 0.0, 0.0]
}}"#
    );
    let cfg: CaseConfig = serde_json::from_str(&json).map_err(|e| format!("config parse: {e}"))?;
    let (_res, report) = LinearStaticAnalysis::run(mesh, &cfg)
        .map_err(|e| format!("solve failed: {e}"))?;
    if !(report.max_displacement_norm > 0.0) {
        return Err("max_displacement_norm is not positive".into());
    }
    Ok((report.relative_residual, report.max_displacement_norm))
}

struct Checks {
    passed: usize,
    failed: usize,
}

impl Checks {
    fn new() -> Self {
        Self { passed: 0, failed: 0 }
    }

    fn check(&mut self, name: &str, cond: bool, detail: impl AsRef<str>) {
        let detail = detail.as_ref();
        if cond {
            self.passed += 1;
            println!("PASS  {name}  {}", detail);
        } else {
            self.failed += 1;
            println!("FAIL  {name}  {}", detail);
        }
    }
}

fn main() -> ExitCode {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures = base.join("fixtures");
    let repo_root = base
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| base.join("../.."));
    let workdir = env::temp_dir().join(format!("rust-fem-gmsh-proto-{}", std::process::id()));
    fs::create_dir_all(&workdir).expect("create temp workdir");
    let mut checks = Checks::new();

    println!("== 1. Probe Gmsh ==");
    let gmsh = find_gmsh();
    match probe_gmsh_at(&gmsh) {
        Ok((version, semver)) => {
            checks.check("probe_gmsh", semver.0 >= MIN_GMSH_MAJOR, format!("{version}"));
        }
        Err(e) => {
            checks.check("probe_gmsh", false, e.to_string());
            println!("SUMMARY passed={} failed={}", checks.passed, checks.failed);
            return ExitCode::FAILURE;
        }
    }

    println!("\n== 2. CAD probe + mesh generation + rust-fem parse + solve ==");
    let cad_cases: [(&str, usize, f64); 4] = [
        ("plate.step", 2, 0.3),
        ("plate.brep", 2, 0.3),
        ("box.step", 3, 1.0),
        ("box.brep", 3, 1.0),
    ];
    for (file, expected_dim, size) in cad_cases {
        let cad = fixtures.join(file);
        let tag = file.replace('.', "_");
        let result = generate_mesh(&gmsh, &cad, size, &workdir, &tag);
        let (msh_path, mesh, info) = match result {
            Ok(v) => v,
            Err(e) => {
                checks.check(file, false, format!("generate failed: {e}"));
                continue;
            }
        };
        let expected_domain_type = if expected_dim == 2 { CellType::Tri3 } else { CellType::Tet4 };
        let domain_cells = mesh.domain_cells();
        let domain_types: BTreeSet<String> =
            domain_cells.iter().map(|c| format!("{:?}", c.cell_type)).collect();
        let domain_type_ok = domain_cells
            .iter()
            .all(|c| c.cell_type == expected_domain_type);
        let bdim = expected_dim - 1;
        let mut boundary_ok = true;
        let mut boundary_count = 0usize;
        for name in boundary_group_names(&mesh) {
            match mesh.find_physical_tag(bdim, &name).and_then(|t| mesh.boundary_cells(t)) {
                Ok(cells) => boundary_count += cells.len(),
                Err(_) => boundary_ok = false,
            }
        }
        let prefix = if expected_dim == 2 { "curve_" } else { "surface_" };
        let names = boundary_group_names(&mesh);
        let all_named = !names.is_empty() && names.iter().all(|n| n.starts_with(prefix));
        let domain_group_ok = mesh.find_physical_tag(expected_dim, "domain").is_ok();
        let dups = duplicate_domain_cells(&mesh);
        let group_pair = pick_boundary_groups(&mesh);
        let solve_ok = match group_pair.as_ref() {
            Some((clamp, load)) => match run_solve(&mesh, clamp, load) {
                Ok((res, max_u)) => {
                    println!("      solve: clamp={clamp} load={load} residual={res:.3e} max_u={max_u:.3e}");
                    true
                }
                Err(err) => {
                    println!("      solve error: {err}");
                    false
                }
            },
            None => {
                println!("      could not pick distinct min/max-x boundary groups: {names:?}");
                false
            }
        };
        let ok = mesh.dim == expected_dim
            && info.dim == expected_dim
            && domain_type_ok
            && all_named
            && boundary_ok
            && domain_group_ok
            && dups.is_empty()
            && solve_ok
            && msh_path.exists();
        checks.check(
            file,
            ok,
            format!(
                "dim={} nodes={} domain_cells={} types={domain_types:?} boundary_groups={} boundary_cells={boundary_count} domain_group={domain_group_ok} duplicates={}",
                mesh.dim,
                mesh.nodes.len(),
                domain_cells.len(),
                names.len(),
                dups.len()
            ),
        );
    }

    println!("\n== 2b. SaveAll=1 finding on Gmsh 5.0.0 ==");
    {
        let cad = fixtures.join("box.step");
        match probe_geometry(&gmsh, &cad, &workdir) {
            Ok(info) => {
                let script = workdir.join("saveall1.geo");
                let mut text = String::new();
                text.push_str("SetFactory(\"OpenCASCADE\");\n");
                text.push_str(&format!("Merge {};\n", gmsh_quote(&cad)));
                text.push_str("Mesh.MshFileVersion = 2.2;\n");
                text.push_str("Mesh.Binary = 0;\n");
                text.push_str("Mesh.SaveAll = 1;\n");
                text.push_str("Mesh.MeshSizeMax = 1.0;\n");
                for &tag in &info.boundary_entities {
                    text.push_str(&format!(
                        "Physical Surface(\"surface_{tag}\") = {{{tag}}};\n"
                    ));
                }
                fs::write(&script, &text).expect("write saveall1 script");
                let out = workdir.join("saveall1.msh");
                let args = vec![
                    "-3".to_string(),
                    script.display().to_string(),
                    "-o".to_string(),
                    out.display().to_string(),
                    "-nopopup".to_string(),
                    "-v".to_string(),
                    "2".to_string(),
                ];
                match run_gmsh(&gmsh, &args, "saveall1").and_then(|_| {
                    read_gmsh_22(&out).map_err(|e| GmshError::Proto(e.to_string()))
                }) {
                    Ok(mesh) => {
                        let declared = mesh.physical_groups.len();
                        let all_zero_tags = !mesh.cells.is_empty()
                            && mesh.cells.iter().all(|c| c.physical_tag == Some(0));
                        let first_tag = mesh.physical_groups.first().map(|g| g.tag).unwrap_or(-1);
                        let binding_fails = mesh.boundary_cells(first_tag).is_err();
                        checks.check(
                            "saveall1_breaks_physical_binding",
                            declared > 0 && all_zero_tags && binding_fails,
                            format!(
                                "declared_groups={declared} all_physical_tags_zero={all_zero_tags} boundary_cells_fails={binding_fails} (use SaveAll=0 + explicit domain group)"
                            ),
                        );
                    }
                    Err(e) => checks.check(
                        "saveall1_breaks_physical_binding",
                        false,
                        format!("unexpected parse error: {e}"),
                    ),
                }
            }
            Err(e) => checks.check("saveall1_breaks_physical_binding", false, e.to_string()),
        }
    }

    println!("\n== 2c. IGES limitation finding ==");
    {
        let cad = fixtures.join("box.iges");
        match probe_geometry(&gmsh, &cad, &workdir) {
            Ok(info) => {
                checks.check(
                    "iges_is_surface_only",
                    info.dim == 2 && info.domain_entities.len() > 1 && info.domain_entities.len() != info.boundary_entities.len(),
                    format!(
                        "Gmsh/OCC box.iges has no solid volume: detected dim={} domains={} boundaries={} (IGES imports as surfaces)",
                        info.dim,
                        info.domain_entities.len(),
                        info.boundary_entities.len()
                    ),
                );
            }
            Err(e) => checks.check("iges_is_surface_only", false, e.to_string()),
        }
    }

    println!("\n== 3. Existing MSH 2.2 fixture direct parse ==");
    {
        let fixture = repo_root.join("tests/fixtures/lame_cylinder.msh");
        match read_gmsh_22(&fixture) {
            Ok(mesh) => {
                let domain = mesh.domain_cells();
                let quad_ok = domain.iter().all(|c| c.cell_type == CellType::Quad4);
                let groups: BTreeSet<String> = mesh
                    .physical_groups
                    .iter()
                    .filter_map(|g| g.name.clone())
                    .collect();
                let boundary_ok = ["inner", "outer", "y_axis", "x_axis"]
                    .iter()
                    .all(|name| {
                        mesh.find_physical_tag(1, name)
                            .and_then(|t| mesh.boundary_cells(t))
                            .is_ok()
                    });
                checks.check(
                    "lame_cylinder.msh",
                    mesh.dim == 2 && quad_ok && domain.len() == 9600 && boundary_ok,
                    format!(
                        "dim={} nodes={} domain_cells={} groups={groups:?}",
                        mesh.dim,
                        mesh.nodes.len(),
                        domain.len()
                    ),
                );
            }
            Err(e) => checks.check("lame_cylinder.msh", false, e.to_string()),
        }
    }

    println!("\n== 4. Existing .geo direct CLI meshing (msh22) ==");
    {
        let geo = repo_root.join("tests/fixtures/lame_cylinder.geo");
        let out = workdir.join("lame_from_geo.msh");
        let args = vec![
            "-2".to_string(),
            geo.display().to_string(),
            "-format".to_string(),
            "msh22".to_string(),
            "-o".to_string(),
            out.display().to_string(),
            "-nopopup".to_string(),
            "-v".to_string(),
            "2".to_string(),
        ];
        match run_gmsh(&gmsh, &args, "geo_mesh").and_then(|_| {
            read_gmsh_22(&out).map_err(|e| GmshError::Proto(e.to_string()))
        }) {
            Ok(mesh) => {
                let domain = mesh.domain_cells();
                checks.check(
                    "lame_cylinder.geo",
                    mesh.dim == 2 && domain.len() == 9600,
                    format!(
                        "dim={} nodes={} domain_cells={} groups={}",
                        mesh.dim,
                        mesh.nodes.len(),
                        domain.len(),
                        mesh.physical_groups.len()
                    ),
                );
            }
            Err(e) => checks.check("lame_cylinder.geo", false, e.to_string()),
        }
    }

    println!("\n== 5. MSH 4.2 ASCII and binary conversion to 2.2 ==");
    for (variant, binary) in [("ascii", 0), ("binary", 1)] {
        let cad = fixtures.join("box.step");
        let info = match probe_geometry(&gmsh, &cad, &workdir) {
            Ok(v) => v,
            Err(e) => {
                checks.check(
                    &format!("msh42_{variant}_convert"),
                    false,
                    format!("probe failed: {e}"),
                );
                continue;
            }
        };
        let script = workdir.join(format!("v42_{variant}.geo"));
        let mut text = String::new();
        text.push_str("SetFactory(\"OpenCASCADE\");\n");
        text.push_str(&format!("Merge {};\n", gmsh_quote(&cad)));
        text.push_str(&format!("Mesh.Binary = {binary};\n"));
        text.push_str("Mesh.MeshSizeMax = 1.0;\n");
        for &tag in &info.boundary_entities {
            text.push_str(&format!("Physical Surface(\"surface_{tag}\") = {{{tag}}};\n"));
        }
        let domains = info
            .domain_entities
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        text.push_str(&format!("Physical Volume(\"domain\") = {{{domains}}};\n"));
        fs::write(&script, &text).expect("write v42 script");
        let source = workdir.join(format!("v42_{variant}.msh"));
        let args = vec![
            "-3".to_string(),
            script.display().to_string(),
            "-o".to_string(),
            source.display().to_string(),
            "-nopopup".to_string(),
            "-v".to_string(),
            "2".to_string(),
        ];
        if let Err(e) = run_gmsh(&gmsh, &args, "gen_v42") {
            checks.check(
                &format!("msh42_{variant}_convert"),
                false,
                format!("generate v42 failed: {e}"),
            );
            continue;
        }
        let source_text = fs::read(&source).expect("read v42 output");
        let header_bytes = &source_text[..source_text.len().min(64)];
        let header = String::from_utf8_lossy(header_bytes);
        let header_42 = format!("$MeshFormat\n4.2 {binary} 8");
        let direct_parse_err = read_gmsh_22(&source).is_err();
        let converted = workdir.join(format!("v42_{variant}_to_22.msh"));
        let conv = convert_to_msh22(&gmsh, &source, &converted);
        match conv {
            Ok(()) => match read_gmsh_22(&converted) {
                Ok(mesh) => {
                    let bdim = 2;
                    let groups = boundary_group_names(&mesh);
                    let names_ok = groups.len() == 6
                        && groups.iter().all(|n| n.starts_with("surface_"))
                        && mesh.find_physical_tag(3, "domain").is_ok();
                    let boundary_ok = groups.iter().all(|n| {
                        mesh.find_physical_tag(bdim, n)
                            .and_then(|t| mesh.boundary_cells(t))
                            .is_ok()
                    });
                    let domain_cells = mesh.domain_cells();
                    let ok = header.starts_with(&header_42)
                        && direct_parse_err
                        && mesh.dim == 3
                        && domain_cells.len() == 900
                        && domain_cells.iter().all(|c| c.cell_type == CellType::Tet4)
                        && names_ok
                        && boundary_ok
                        && duplicate_domain_cells(&mesh).is_empty();
                    checks.check(
                        &format!("msh42_{variant}_convert"),
                        ok,
                        format!(
                            "header_ok={} direct_2.2_parse_rejected={direct_parse_err} dim={} nodes={} domain_cells={} groups={} names_ok={names_ok}",
                            header.starts_with(&header_42),
                            mesh.dim,
                            mesh.nodes.len(),
                            domain_cells.len(),
                            groups.len()
                        ),
                    );
                }
                Err(e) => checks.check(
                    &format!("msh42_{variant}_convert"),
                    false,
                    format!("parse converted failed: {e}"),
                ),
            },
            Err(e) => checks.check(
                &format!("msh42_{variant}_convert"),
                false,
                format!("convert failed: {e}"),
            ),
        }
    }

    println!("\n== 6. Duplicate domain cells from 4.2 multi-group conversion ==");
    {
        let cad = fixtures.join("box.step");
        let info = probe_geometry(&gmsh, &cad, &workdir).expect("probe box");
        let script = workdir.join("dup_v42.geo");
        let mut text = String::new();
        text.push_str("SetFactory(\"OpenCASCADE\");\n");
        text.push_str(&format!("Merge {};\n", gmsh_quote(&cad)));
        text.push_str("Mesh.MeshSizeMax = 1.0;\n");
        text.push_str("Physical Volume(\"domain_a\") = {1};\n");
        text.push_str("Physical Volume(\"domain_b\") = {1};\n");
        for &tag in &info.boundary_entities {
            text.push_str(&format!("Physical Surface(\"surface_{tag}\") = {{{tag}}};\n"));
        }
        fs::write(&script, &text).expect("write dup script");
        let source = workdir.join("dup_v42.msh");
        let args = vec![
            "-3".to_string(),
            script.display().to_string(),
            "-o".to_string(),
            source.display().to_string(),
            "-nopopup".to_string(),
            "-v".to_string(),
            "2".to_string(),
        ];
        match run_gmsh(&gmsh, &args, "gen_dup")
            .and_then(|_| {
                let converted = workdir.join("dup_v42_to_22.msh");
                convert_to_msh22(&gmsh, &source, &converted)?;
                read_gmsh_22(&converted).map_err(|e| GmshError::Proto(e.to_string()))
            }) {
            Ok(mesh) => {
                let dups = duplicate_domain_cells(&mesh);
                checks.check(
                    "duplicate_domain_detection",
                    mesh.domain_cells().len() == 1800 && dups.len() == 900,
                    format!(
                        "domain_cells={} duplicate_connectivities={} sample_n_nodes={}",
                        mesh.domain_cells().len(),
                        dups.len(),
                        dups.first().map(|(_, n, _)| n.len()).unwrap_or(0)
                    ),
                );
            }
            Err(e) => checks.check("duplicate_domain_detection", false, e.to_string()),
        }
    }

    println!("\n== 7. Failure paths ==");
    {
        let missing = workdir.join("no-such-gmsh");
        let missing_res = probe_gmsh_at(&missing);
        checks.check(
            "gmsh_missing",
            matches!(missing_res, Err(GmshError::NotFound(_))),
            format!("{missing_res:?}"),
        );

        let old_script = workdir.join("fake_old_gmsh.sh");
        fs::write(&old_script, "#!/bin/sh\necho 3.0.0\n").expect("write old script");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&old_script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let old_res = probe_gmsh_at(&old_script);
        checks.check(
            "gmsh_unsupported_version",
            matches!(old_res, Err(GmshError::UnsupportedVersion(_))),
            format!("{old_res:?}"),
        );

        let fail_script = workdir.join("fake_fail_gmsh.sh");
        fs::write(
            &fail_script,
            "#!/bin/sh\necho 'simulated gmsh failure' >&2\nexit 7\n",
        )
        .expect("write fail script");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&fail_script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let fail_res = probe_gmsh_at(&fail_script);
        let nonzero_ok = matches!(
            fail_res,
            Err(GmshError::NonZeroExit {
                stage: "probe",
                code: Some(7),
                ..
            })
        );
        checks.check(
            "gmsh_nonzero_exit",
            nonzero_ok,
            format!("{fail_res:?}"),
        );

        let bad_cad = workdir.join("bad.step");
        fs::write(&bad_cad, "this is not a STEP file\n").expect("write bad CAD");
        let bad_res = probe_geometry(&gmsh, &bad_cad, &workdir);
        checks.check(
            "gmsh_bad_cad_nonzero",
            matches!(bad_res, Err(GmshError::NonZeroExit { .. })),
            format!("{bad_res:?}"),
        );

        let fine_script = workdir.join("fine.geo");
        fs::write(
            &fine_script,
            "SetFactory(\"OpenCASCADE\");\n\
             Box(1) = {0, 0, 0, 1, 2, 3};\n\
             Mesh.MeshSizeMax = 0.005;\n\
             Mesh.MshFileVersion = 2.2;\n\
             Mesh.Binary = 0;\n\
             Mesh.SaveAll = 0;\n\
             Physical Volume(\"domain\") = {1};\n",
        )
        .expect("write fine script");
        let fine_out = workdir.join("fine.msh");
        let mut child = Command::new(&gmsh)
            .args([
                "-3",
                fine_script.to_str().unwrap(),
                "-o",
                fine_out.to_str().unwrap(),
                "-nopopup",
                "-v",
                "0",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn fine gmsh");
        thread::sleep(Duration::from_millis(200));
        let alive_before_kill = child.try_wait().ok().flatten().is_none();
        let kill_start = Instant::now();
        let kill_ok = child.kill().is_ok();
        let status = child.wait().expect("wait fine gmsh");
        let kill_elapsed = kill_start.elapsed();
        let cancel_ok = alive_before_kill
            && kill_ok
            && !status.success()
            && kill_elapsed < Duration::from_secs(2);
        checks.check(
            "gmsh_cancel_kill",
            cancel_ok,
            format!(
                "alive_before_kill={alive_before_kill} kill_ok={kill_ok} status={status:?} kill_elapsed_ms={}",
                kill_elapsed.as_millis()
            ),
        );
    }

    println!("\nSUMMARY passed={} failed={}", checks.passed, checks.failed);
    if checks.failed == 0 {
        let _ = fs::remove_dir_all(&workdir);
        ExitCode::SUCCESS
    } else {
        println!("artifacts kept at {}", workdir.display());
        ExitCode::FAILURE
    }
}
