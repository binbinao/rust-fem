//! Gmsh CLI adapter: discovery, version probing, and 2.2 ASCII conversion.
//!
//! Only this module invokes the external `gmsh` executable. It never links
//! libgmsh or uses FFI; all exchanges happen through files, command-line
//! arguments, and captured stdout/stderr text.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use rust_fem::error::FemError;

use crate::temp::TempDir;

pub const MIN_GMSH_VERSION: &str = "4.0";

#[derive(Debug, Clone)]
pub struct GmshConfig {
    override_program: Option<PathBuf>,
    path_env: Option<OsString>,
    fallback_paths: Vec<PathBuf>,
}

impl GmshConfig {
    /// Production discovery order: `RUST_FEM_GMSH` override → `PATH` → macOS
    /// Homebrew locations.
    pub fn from_env() -> Self {
        let override_program = std::env::var_os("RUST_FEM_GMSH")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        Self {
            override_program,
            path_env: std::env::var_os("PATH"),
            fallback_paths: vec![
                PathBuf::from("/opt/homebrew/bin/gmsh"),
                PathBuf::from("/usr/local/bin/gmsh"),
            ],
        }
    }

    /// Use one explicit Gmsh executable (test/fake CLI or user override).
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            override_program: Some(program.into()),
            path_env: None,
            fallback_paths: Vec::new(),
        }
    }

    /// No Gmsh executable available (used by tests that must not depend on a
    /// locally installed Gmsh).
    pub fn without_gmsh() -> Self {
        Self {
            override_program: None,
            path_env: Some(OsString::new()),
            fallback_paths: Vec::new(),
        }
    }

    #[cfg(test)]
    fn with_search(path_env: Option<OsString>, fallback_paths: Vec<PathBuf>) -> Self {
        Self {
            override_program: None,
            path_env,
            fallback_paths,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GmshStage {
    Probe,
    Convert,
    Generate,
}

impl fmt::Display for GmshStage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Probe => formatter.write_str("probe"),
            Self::Convert => formatter.write_str("convert"),
            Self::Generate => formatter.write_str("generate"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryKind {
    Step,
    Brep,
    Geo,
}

impl GeometryKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Step => "STEP/STP",
            Self::Brep => "BREP",
            Self::Geo => ".geo",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedMeshInfo {
    pub geometry_kind: GeometryKind,
    pub dim: usize,
    pub domain_entities: usize,
    pub boundary_entities: usize,
}

#[derive(Debug)]
pub enum GmshError {
    GmshNotFound,
    GmshUnsupportedVersion {
        found: String,
        minimum: String,
    },
    GmshSpawnFailed {
        program: PathBuf,
        message: String,
    },
    GmshNonZeroExit {
        stage: GmshStage,
        exit_code: Option<i32>,
        log_tail: String,
    },
    MeshParse(FemError),
    Cancelled,
    InvalidParameter(String),
    UnsupportedGeometry(String),
    Geometry(String),
    Io(String),
}

impl GmshError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::GmshNotFound => "GMSH_NOT_FOUND",
            Self::GmshUnsupportedVersion { .. } => "GMSH_UNSUPPORTED_VERSION",
            Self::GmshSpawnFailed { .. } => "GMSH_SPAWN_FAILED",
            Self::GmshNonZeroExit { .. } => "GMSH_NONZERO_EXIT",
            Self::MeshParse(_) => "GMSH_MESH_PARSE",
            Self::Cancelled => "GMSH_CANCELLED",
            Self::InvalidParameter(_) => "GMSH_INVALID_PARAMETER",
            Self::UnsupportedGeometry(_) => "GMSH_UNSUPPORTED_GEOMETRY",
            Self::Geometry(_) => "GMSH_GEOMETRY",
            Self::Io(_) => "GMSH_IO",
        }
    }
}

impl fmt::Display for GmshError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GmshNotFound => write!(
                formatter,
                "Gmsh CLI not found. Install Gmsh (>= {MIN_GMSH_VERSION}) with `brew install gmsh` (or from gmsh.info), ensure `gmsh` is on PATH, or set `RUST_FEM_GMSH` to the executable path."
            ),
            Self::GmshUnsupportedVersion { found, minimum } => write!(
                formatter,
                "Gmsh CLI version '{found}' is not supported (required >= {minimum}). Install or upgrade Gmsh with `brew install gmsh`, or set `RUST_FEM_GMSH` to a Gmsh >= {minimum} executable."
            ),
            Self::GmshSpawnFailed { program, message } => write!(
                formatter,
                "failed to start Gmsh executable '{}': {message}",
                program.display()
            ),
            Self::GmshNonZeroExit {
                stage,
                exit_code,
                log_tail,
            } => {
                let exit = exit_code
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "signal".to_string());
                let tail = if log_tail.trim().is_empty() {
                    "<no output>"
                } else {
                    log_tail.trim()
                };
                write!(
                    formatter,
                    "Gmsh failed during {stage} (exit code {exit}):\n{tail}"
                )
            }
            Self::MeshParse(error) => write!(formatter, "failed to parse Mesh: {error}"),
            Self::Cancelled => formatter.write_str("Gmsh operation cancelled"),
            Self::InvalidParameter(message) => {
                write!(formatter, "invalid mesh generation parameter: {message}")
            }
            Self::UnsupportedGeometry(message) => {
                write!(formatter, "unsupported geometry input: {message}")
            }
            Self::Geometry(message) => write!(formatter, "invalid geometry: {message}"),
            Self::Io(message) => write!(formatter, "Gmsh I/O error: {message}"),
        }
    }
}

impl std::error::Error for GmshError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmshInfo {
    pub program: PathBuf,
    pub version: String,
    pub major: u32,
    pub minor: u32,
}

/// Discover the Gmsh executable according to the configured search order.
pub fn discover_gmsh(config: &GmshConfig) -> Result<PathBuf, GmshError> {
    if let Some(override_program) = &config.override_program {
        if is_executable(override_program) {
            return Ok(override_program.clone());
        }
        return Err(GmshError::GmshNotFound);
    }

    if let Some(path_env) = &config.path_env {
        for directory in std::env::split_paths(path_env) {
            let candidate = directory.join(executable_name());
            if is_executable(&candidate) {
                return Ok(candidate);
            }
        }
    }
    for candidate in &config.fallback_paths {
        if is_executable(candidate) {
            return Ok(candidate.clone());
        }
    }
    Err(GmshError::GmshNotFound)
}

/// Probe `gmsh --version` and require Gmsh >= 4.0.
pub fn probe_gmsh(config: &GmshConfig) -> Result<GmshInfo, GmshError> {
    let program = discover_gmsh(config)?;
    let output = run_command(
        &program,
        &[OsString::from("--version")],
        GmshStage::Probe,
        &|| false,
        &mut |_| {},
    )?;
    let combined = if output.stdout.trim().is_empty() {
        output.stderr.trim().to_string()
    } else {
        output.stdout.trim().to_string()
    };
    let Some((version, major, minor)) = parse_gmsh_version(&combined) else {
        return Err(GmshError::GmshUnsupportedVersion {
            found: combined.trim().to_string(),
            minimum: MIN_GMSH_VERSION.to_string(),
        });
    };
    if major < 4 {
        return Err(GmshError::GmshUnsupportedVersion {
            found: version,
            minimum: MIN_GMSH_VERSION.to_string(),
        });
    }
    Ok(GmshInfo {
        program,
        version,
        major,
        minor,
    })
}

/// Convert any supported `.msh` input to Gmsh 2.2 ASCII via the external CLI:
/// `gmsh <input> -format msh22 -o <output> -save`.
pub fn convert_to_msh22(
    config: &GmshConfig,
    input: &Path,
    output: &Path,
    is_cancelled: &dyn Fn() -> bool,
    on_log: &mut dyn FnMut(&str),
) -> Result<(), GmshError> {
    let info = probe_gmsh(config)?;
    on_log(&format!(
        "Using Gmsh {} ({})",
        info.version,
        info.program.display()
    ));
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    let args = vec![
        input.as_os_str().to_os_string(),
        OsString::from("-format"),
        OsString::from("msh22"),
        OsString::from("-o"),
        output.as_os_str().to_os_string(),
        OsString::from("-save"),
    ];
    run_command(
        &info.program,
        &args,
        GmshStage::Convert,
        is_cancelled,
        on_log,
    )?;
    Ok(())
}

/// Classify a supported geometry input by its file extension.
///
/// IGES/IGS is rejected explicitly: Gmsh/OCC imports it as surface-only
/// geometry with no solid volumes, so 3D solid meshing is not possible.
pub fn classify_geometry(path: &Path) -> Result<GeometryKind, GmshError> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    let Some(extension) = extension else {
        return Err(GmshError::UnsupportedGeometry(
            "geometry input has no file extension; supported formats are STEP/STP, BREP, and .geo"
                .into(),
        ));
    };
    match extension.as_str() {
        "step" | "stp" => Ok(GeometryKind::Step),
        "brep" => Ok(GeometryKind::Brep),
        "geo" => Ok(GeometryKind::Geo),
        "iges" | "igs" => Err(GmshError::UnsupportedGeometry(
            "IGES/IGS is not supported: Gmsh/OCC imports IGES as surface-only geometry (no volumes), so 3D solid meshing cannot work. Use STEP/STP, BREP, or .geo instead."
                .into(),
        )),
        other => Err(GmshError::UnsupportedGeometry(format!(
            "unsupported geometry format '.{other}': supported formats are STEP/STP, BREP, and .geo"
        ))),
    }
}

/// Generate a 2D Tri3 or 3D Tet4 mesh in MSH 2.2 ASCII through the Gmsh CLI.
///
/// STEP/STP and BREP use the two-phase flow: `gmsh -0` probe script prints
/// dimension and entity tags via the `PROTO` protocol, then a generated `.geo`
/// with literal physical-group names is meshed with `gmsh -2`/`-3`. `.geo`
/// inputs are meshed directly so their own physical groups pass through.
pub fn generate_mesh(
    config: &GmshConfig,
    input: &Path,
    max_element_size: Option<f64>,
    output_path: &Path,
    is_cancelled: &dyn Fn() -> bool,
    on_log: &mut dyn FnMut(&str),
) -> Result<GeneratedMeshInfo, GmshError> {
    if let Some(size) = max_element_size
        && (!size.is_finite() || size <= 0.0)
    {
        return Err(GmshError::InvalidParameter(format!(
            "max element size must be finite and greater than 0, got {size}"
        )));
    }
    let geometry_kind = classify_geometry(input)?;
    if !input.is_file() {
        return Err(GmshError::Io(format!(
            "geometry file '{}' does not exist or is not a regular file",
            input.display()
        )));
    }
    let info = probe_gmsh(config)?;
    on_log(&format!(
        "Using Gmsh {} ({})",
        info.version,
        info.program.display()
    ));
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }

    let work_dir = temp_dir("gmsh-generate")?;
    let probe_script = work_dir.path().join("probe.geo");
    std::fs::write(&probe_script, build_probe_script(input, geometry_kind)?).map_err(|error| {
        GmshError::Io(format!(
            "failed to write geometry probe script '{}': {error}",
            probe_script.display()
        ))
    })?;
    let probe_args = vec![
        OsString::from("-0"),
        probe_script.as_os_str().to_os_string(),
        OsString::from("-nopopup"),
        OsString::from("-v"),
        OsString::from("3"),
    ];
    let probe_output = run_command(
        &info.program,
        &probe_args,
        GmshStage::Probe,
        is_cancelled,
        &mut |_| {},
    )?;
    let probe = parse_probe_output(&probe_output.stdout, geometry_kind != GeometryKind::Geo)?;
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }

    match geometry_kind {
        GeometryKind::Geo => {
            let mesh_script = work_dir.path().join("mesh.geo");
            let script_text = build_geo_mesh_script(input, max_element_size)?;
            std::fs::write(&mesh_script, script_text).map_err(|error| {
                GmshError::Io(format!(
                    "failed to write mesh generation script '{}': {error}",
                    mesh_script.display()
                ))
            })?;
            if is_cancelled() {
                return Err(GmshError::Cancelled);
            }
            let mut args = vec![
                OsString::from(format!("-{}", probe.dim)),
                mesh_script.as_os_str().to_os_string(),
                OsString::from("-format"),
                OsString::from("msh22"),
                OsString::from("-o"),
                output_path.as_os_str().to_os_string(),
            ];
            if let Some(size) = max_element_size {
                args.push(OsString::from("-clmax"));
                args.push(OsString::from(size.to_string()));
            }
            args.extend([
                OsString::from("-nopopup"),
                OsString::from("-v"),
                OsString::from("2"),
            ]);
            run_command(
                &info.program,
                &args,
                GmshStage::Generate,
                is_cancelled,
                on_log,
            )?;
        }
        GeometryKind::Step | GeometryKind::Brep => {
            let mesh_script = work_dir.path().join("mesh.geo");
            let script_text = build_cad_mesh_script(input, &probe, max_element_size)?;
            std::fs::write(&mesh_script, script_text).map_err(|error| {
                GmshError::Io(format!(
                    "failed to write mesh generation script '{}': {error}",
                    mesh_script.display()
                ))
            })?;
            if is_cancelled() {
                return Err(GmshError::Cancelled);
            }
            let args = vec![
                OsString::from(format!("-{}", probe.dim)),
                mesh_script.as_os_str().to_os_string(),
                OsString::from("-o"),
                output_path.as_os_str().to_os_string(),
                OsString::from("-nopopup"),
                OsString::from("-v"),
                OsString::from("2"),
            ];
            run_command(
                &info.program,
                &args,
                GmshStage::Generate,
                is_cancelled,
                on_log,
            )?;
        }
    }
    if is_cancelled() {
        return Err(GmshError::Cancelled);
    }
    if !output_path.is_file() {
        return Err(GmshError::Geometry(
            "Gmsh finished without writing the output Mesh file".into(),
        ));
    }
    Ok(GeneratedMeshInfo {
        geometry_kind,
        dim: probe.dim,
        domain_entities: probe.domain_entities.len(),
        boundary_entities: probe.boundary_entities.len(),
    })
}

#[derive(Debug)]
struct GeometryProbe {
    dim: usize,
    domain_entities: Vec<u32>,
    boundary_entities: Vec<u32>,
}

fn temp_dir(tag: &str) -> Result<TempDir, GmshError> {
    TempDir::new(tag)
        .map_err(|error| GmshError::Io(format!("failed to create temporary directory: {error}")))
}

fn build_probe_script(input: &Path, geometry_kind: GeometryKind) -> Result<String, GmshError> {
    let quoted = gmsh_quote(input)?;
    Ok(match geometry_kind {
        GeometryKind::Step | GeometryKind::Brep => format!(
            "SetFactory(\"OpenCASCADE\");\n\
             Merge {quoted};\n\
             vols() = Volume{{:}};\n\
             surfs() = Surface{{:}};\n\
             Printf(\"PROTO counts %g %g\", #vols(), #surfs());\n\
             For i In {{0:#vols()-1}}\n\
               Printf(\"PROTO V %.0f\", vols(i));\n\
             EndFor\n\
             For i In {{0:#surfs()-1}}\n\
               Printf(\"PROTO S %.0f\", surfs(i));\n\
             EndFor\n\
             If (#vols() > 0)\n\
               b() = Boundary{{ Volume{{:}}; }};\n\
               Printf(\"PROTO dim 3\");\n\
               For i In {{0:#b()-1}}\n\
                 Printf(\"PROTO B %.0f\", b(i));\n\
               EndFor\n\
             Else\n\
               c() = Boundary{{ Surface{{:}}; }};\n\
               Printf(\"PROTO dim 2\");\n\
               For i In {{0:#c()-1}}\n\
                 Printf(\"PROTO B %.0f\", c(i));\n\
               EndFor\n\
             EndIf\n"
        ),
        GeometryKind::Geo => format!(
            "Include {quoted};\n\
             vols() = Volume{{:}};\n\
             surfs() = Surface{{:}};\n\
             Printf(\"PROTO counts %g %g\", #vols(), #surfs());\n\
             For i In {{0:#vols()-1}}\n\
               Printf(\"PROTO V %.0f\", vols(i));\n\
             EndFor\n\
             For i In {{0:#surfs()-1}}\n\
               Printf(\"PROTO S %.0f\", surfs(i));\n\
             EndFor\n\
             If (#vols() > 0)\n\
               Printf(\"PROTO dim 3\");\n\
             Else\n\
               If (#surfs() > 0)\n\
                 Printf(\"PROTO dim 2\");\n\
               Else\n\
                 Printf(\"PROTO dim 0\");\n\
               EndIf\n\
             EndIf\n"
        ),
    })
}

fn parse_probe_output(stdout: &str, require_boundary: bool) -> Result<GeometryProbe, GmshError> {
    let mut dim = None;
    let mut volumes = BTreeSet::new();
    let mut surfaces = BTreeSet::new();
    let mut boundary = BTreeSet::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("PROTO dim ")
            && let Ok(value) = rest.trim().parse::<usize>()
        {
            dim = Some(value);
        } else if let Some(rest) = trimmed.strip_prefix("PROTO V ")
            && let Ok(value) = rest.trim().parse::<u32>()
        {
            volumes.insert(value);
        } else if let Some(rest) = trimmed.strip_prefix("PROTO S ")
            && let Ok(value) = rest.trim().parse::<u32>()
        {
            surfaces.insert(value);
        } else if let Some(rest) = trimmed.strip_prefix("PROTO B ")
            && let Ok(value) = rest.trim().parse::<u32>()
        {
            boundary.insert(value);
        }
    }
    let Some(dim) = dim else {
        return Err(GmshError::Geometry(format!(
            "no dimension found in geometry probe output: {}",
            tail(stdout.trim(), 512)
        )));
    };
    if dim != 2 && dim != 3 {
        return Err(GmshError::Geometry(format!(
            "unsupported geometry dimension {dim}; expected 2D surfaces or 3D volumes"
        )));
    }
    let domain_entities: Vec<u32> = if dim == 3 {
        volumes.into_iter().collect()
    } else {
        surfaces.into_iter().collect()
    };
    let boundary_entities: Vec<u32> = boundary.into_iter().collect();
    if domain_entities.is_empty() {
        return Err(GmshError::Geometry(format!(
            "geometry contains no {dim}D domain entities"
        )));
    }
    if require_boundary && boundary_entities.is_empty() {
        return Err(GmshError::Geometry(format!(
            "geometry contains no boundary entities for its {dim}D domain"
        )));
    }
    Ok(GeometryProbe {
        dim,
        domain_entities,
        boundary_entities,
    })
}

fn build_geo_mesh_script(input: &Path, max_element_size: Option<f64>) -> Result<String, GmshError> {
    let mut text = format!("Include {};\n", gmsh_quote(input)?);
    // Override any script-level settings after the Include so .geo passthrough
    // always yields 2.2 ASCII with physical tags preserved (SaveAll=0).
    text.push_str("Mesh.MshFileVersion = 2.2;\n");
    text.push_str("Mesh.Binary = 0;\n");
    text.push_str("Mesh.SaveAll = 0;\n");
    if let Some(max_size) = max_element_size {
        text.push_str(&format!("Mesh.MeshSizeMax = {max_size};\n"));
    }
    Ok(text)
}

fn build_cad_mesh_script(
    input: &Path,
    probe: &GeometryProbe,
    max_element_size: Option<f64>,
) -> Result<String, GmshError> {
    let mut text = String::new();
    text.push_str("SetFactory(\"OpenCASCADE\");\n");
    text.push_str(&format!("Merge {};\n", gmsh_quote(input)?));
    text.push_str("Mesh.MshFileVersion = 2.2;\n");
    text.push_str("Mesh.Binary = 0;\n");
    text.push_str("Mesh.SaveAll = 0;\n");
    text.push_str("Mesh.ElementOrder = 1;\n");
    text.push_str("Mesh.RecombineAll = 0;\n");
    if let Some(max_size) = max_element_size {
        text.push_str(&format!("Mesh.MeshSizeMax = {max_size};\n"));
    }
    for &tag in &probe.boundary_entities {
        if probe.dim == 2 {
            text.push_str(&format!("Physical Curve(\"curve_{tag}\") = {{{tag}}};\n"));
        } else {
            text.push_str(&format!(
                "Physical Surface(\"surface_{tag}\") = {{{tag}}};\n"
            ));
        }
    }
    let domain_list = probe
        .domain_entities
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    if probe.dim == 2 {
        text.push_str(&format!(
            "Physical Surface(\"domain\") = {{{domain_list}}};\n"
        ));
    } else {
        text.push_str(&format!(
            "Physical Volume(\"domain\") = {{{domain_list}}};\n"
        ));
    }
    Ok(text)
}

fn gmsh_quote(path: &Path) -> Result<String, GmshError> {
    let Some(path_text) = path.to_str() else {
        return Err(GmshError::InvalidParameter(format!(
            "geometry path '{}' is not valid UTF-8",
            path.display()
        )));
    };
    let escaped = path_text.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!("\"{escaped}\""))
}

/// Parse a version token (e.g. `5.0.0-git` or `4.13.1`) from `gmsh --version`.
pub fn parse_gmsh_version(output: &str) -> Option<(String, u32, u32)> {
    for line in output.lines() {
        for token in line.split_whitespace() {
            if !token.starts_with(|character: char| character.is_ascii_digit()) {
                continue;
            }
            let mut parts = token.split('.');
            let Some(major) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
                continue;
            };
            let minor = parts
                .next()
                .and_then(|part| part.parse::<u32>().ok())
                .unwrap_or(0);
            return Some((token.to_string(), major, minor));
        }
    }
    None
}

fn executable_name() -> &'static str {
    if cfg!(windows) { "gmsh.exe" } else { "gmsh" }
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[derive(Clone, Copy)]
enum StreamKind {
    Stdout,
    Stderr,
}

struct LineEvent {
    stream: StreamKind,
    text: String,
}

struct CommandOutput {
    stdout: String,
    stderr: String,
}

fn run_command(
    program: &Path,
    args: &[OsString],
    stage: GmshStage,
    is_cancelled: &dyn Fn() -> bool,
    on_log: &mut dyn FnMut(&str),
) -> Result<CommandOutput, GmshError> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| GmshError::GmshSpawnFailed {
            program: program.to_path_buf(),
            message: error.to_string(),
        })?;

    let (line_tx, line_rx) = mpsc::channel::<LineEvent>();
    let mut stdout_thread = child
        .stdout
        .take()
        .map(|stdout| spawn_reader(stdout, StreamKind::Stdout, line_tx.clone()));
    let mut stderr_thread = child
        .stderr
        .take()
        .map(|stderr| spawn_reader(stderr, StreamKind::Stderr, line_tx.clone()));
    drop(line_tx);

    let mut stdout_lines = Vec::new();
    let mut stderr_lines = Vec::new();

    loop {
        drain_lines(&line_rx, &mut stdout_lines, &mut stderr_lines, on_log);

        if is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            // Do not block joining readers: a killed wrapper script may leave
            // a descendant holding the pipe open; dropping the handles detaches.
            drop(stdout_thread.take());
            drop(stderr_thread.take());
            return Err(GmshError::Cancelled);
        }

        match child.try_wait() {
            Ok(Some(status)) => {
                if let Some(handle) = stdout_thread.take() {
                    let _ = handle.join();
                }
                if let Some(handle) = stderr_thread.take() {
                    let _ = handle.join();
                }
                drain_lines(&line_rx, &mut stdout_lines, &mut stderr_lines, on_log);
                if status.success() {
                    return Ok(CommandOutput {
                        stdout: stdout_lines.join("\n"),
                        stderr: stderr_lines.join("\n"),
                    });
                }
                let log_source = if stderr_lines.is_empty() {
                    stdout_lines.join("\n")
                } else {
                    stderr_lines.join("\n")
                };
                return Err(GmshError::GmshNonZeroExit {
                    stage,
                    exit_code: status.code(),
                    log_tail: tail(&log_source, 4096),
                });
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(GmshError::GmshSpawnFailed {
                    program: program.to_path_buf(),
                    message: format!("failed while waiting for Gmsh: {error}"),
                });
            }
        }
    }
}

fn drain_lines(
    receiver: &Receiver<LineEvent>,
    stdout_lines: &mut Vec<String>,
    stderr_lines: &mut Vec<String>,
    on_log: &mut dyn FnMut(&str),
) {
    while let Ok(event) = receiver.try_recv() {
        match event.stream {
            StreamKind::Stdout => {
                on_log(&event.text);
                stdout_lines.push(event.text);
            }
            StreamKind::Stderr => {
                on_log(&format!("[stderr] {}", event.text));
                stderr_lines.push(event.text);
            }
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    reader: R,
    stream: StreamKind,
    sender: Sender<LineEvent>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) => break,
                Ok(_) => {
                    let mut text = String::from_utf8_lossy(&buffer).into_owned();
                    while text.ends_with('\n') || text.ends_with('\r') {
                        text.pop();
                    }
                    if sender.send(LineEvent { stream, text }).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    })
}

fn tail(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        text.chars().skip(count - max_chars).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[cfg(unix)]
    fn write_fake_gmsh(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        path
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "rust-fem-gmsh-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_plain_prerelease_and_prefixed_versions() {
        assert_eq!(
            parse_gmsh_version("5.0.0-git"),
            Some(("5.0.0-git".to_string(), 5, 0))
        );
        assert_eq!(
            parse_gmsh_version("4.13.1\n"),
            Some(("4.13.1".to_string(), 4, 13))
        );
        assert_eq!(
            parse_gmsh_version("Gmsh 4.11.0"),
            Some(("4.11.0".to_string(), 4, 11))
        );
        assert_eq!(parse_gmsh_version("unknown"), None);
    }

    #[test]
    fn missing_override_is_not_found_with_install_guidance() {
        let config = GmshConfig::with_program("/definitely/not/a/gmsh");
        let error = discover_gmsh(&config).unwrap_err();
        assert!(matches!(error, GmshError::GmshNotFound));
        let message = error.to_string();
        assert!(message.contains("brew install gmsh"));
        assert!(message.contains("RUST_FEM_GMSH"));
        assert!(matches!(
            probe_gmsh(&GmshConfig::without_gmsh()),
            Err(GmshError::GmshNotFound)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn probe_discovers_path_candidate_and_rejects_low_versions() {
        let dir = temp_dir("probe");
        let fake = write_fake_gmsh(
            &dir,
            "gmsh",
            r#"if [ "$1" = "--version" ]; then echo "5.0.0-fake"; exit 0; fi
exit 1"#,
        );
        let path_env = dir.clone().into_os_string();
        let config = GmshConfig::with_search(Some(path_env.clone()), Vec::new());
        let info = probe_gmsh(&config).expect("fake gmsh on PATH should probe");
        assert_eq!(info.program, fake);
        assert_eq!(info.version, "5.0.0-fake");
        assert_eq!(info.major, 5);
        assert_eq!(info.minor, 0);

        let old = write_fake_gmsh(
            &dir,
            "old-gmsh",
            r#"if [ "$1" = "--version" ]; then echo "3.0.0"; exit 0; fi
exit 1"#,
        );
        let error = probe_gmsh(&GmshConfig::with_program(old)).unwrap_err();
        match error {
            GmshError::GmshUnsupportedVersion { found, minimum } => {
                assert_eq!(found, "3.0.0");
                assert_eq!(minimum, "4.0");
            }
            other => panic!("expected unsupported version, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn fallback_program_is_used_when_path_is_empty() {
        let dir = temp_dir("fallback");
        let fake = write_fake_gmsh(
            &dir,
            "homebrew-gmsh",
            r#"if [ "$1" = "--version" ]; then echo "4.12.0"; exit 0; fi
exit 1"#,
        );
        let config = GmshConfig::with_search(Some(OsString::new()), vec![fake.clone()]);
        let info = probe_gmsh(&config).expect("fallback path should be used");
        assert_eq!(info.program, fake);
        assert_eq!(info.version, "4.12.0");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn conversion_to_msh22_invokes_expected_cli_arguments() {
        let dir = temp_dir("convert-ok");
        let output = dir.join("out.msh");
        let args_log = dir.join("args.log");
        let args_log_display = args_log.display();
        let fake = write_fake_gmsh(
            &dir,
            "fake-gmsh",
            &format!(
                r#"if [ "$1" = "--version" ]; then echo "5.0.0"; exit 0; fi
printf '%s\n' "$@" > '{args_log_display}'
echo "converting input"
# find -o argument
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then printf 'converted\n' > "$arg"; fi
  prev="$arg"
done
exit 0"#
            ),
        );
        let input = dir.join("in.msh");
        std::fs::write(&input, "4.2 0 8\n").unwrap();
        let mut logs = Vec::new();
        convert_to_msh22(
            &GmshConfig::with_program(fake),
            &input,
            &output,
            &|| false,
            &mut |line| logs.push(line.to_string()),
        )
        .expect("conversion should succeed");
        assert!(output.exists());
        let logged_args = std::fs::read_to_string(&args_log).unwrap();
        let args: Vec<&str> = logged_args.lines().collect();
        assert_eq!(
            args,
            vec![
                input.to_str().unwrap(),
                "-format",
                "msh22",
                "-o",
                output.to_str().unwrap(),
                "-save",
            ]
        );
        assert!(logs.iter().any(|line| line.contains("Using Gmsh 5.0.0")));
        assert!(logs.iter().any(|line| line.contains("converting input")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn conversion_non_zero_exit_reports_stage_exit_code_and_stderr_tail() {
        let dir = temp_dir("convert-fail");
        let fake = write_fake_gmsh(
            &dir,
            "fake-gmsh",
            r#"if [ "$1" = "--version" ]; then echo "5.0.0"; exit 0; fi
echo "stdout noise"
echo "wrote stderr boom" >&2
exit 7"#,
        );
        let error = convert_to_msh22(
            &GmshConfig::with_program(fake),
            &dir.join("in.msh"),
            &dir.join("out.msh"),
            &|| false,
            &mut |_| {},
        )
        .unwrap_err();
        match error {
            GmshError::GmshNonZeroExit {
                stage,
                exit_code,
                log_tail,
            } => {
                assert_eq!(stage, GmshStage::Convert);
                assert_eq!(exit_code, Some(7));
                assert!(log_tail.contains("wrote stderr boom"));
            }
            other => panic!("expected non-zero exit error, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn conversion_cancellation_kills_the_child_process() {
        let dir = temp_dir("convert-cancel");
        let fake = write_fake_gmsh(
            &dir,
            "fake-gmsh",
            r#"if [ "$1" = "--version" ]; then echo "5.0.0"; exit 0; fi
echo "conversion started"
exec sleep 60"#,
        );
        let input = dir.join("in.msh");
        let output = dir.join("out.msh");
        let (log_tx, log_rx) = mpsc::channel::<String>();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker = thread::spawn({
            let program = fake;
            let cancelled = std::sync::Arc::clone(&cancelled);
            move || {
                convert_to_msh22(
                    &GmshConfig::with_program(program),
                    &input,
                    &output,
                    &move || cancelled.load(std::sync::atomic::Ordering::Acquire),
                    &mut |line| {
                        let _ = log_tx.send(line.to_string());
                    },
                )
            }
        });
        loop {
            let line = log_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("worker should log conversion start");
            if line.contains("conversion started") {
                break;
            }
        }
        cancelled.store(true, std::sync::atomic::Ordering::Release);
        let result = worker.join().expect("worker should join cleanly");
        assert!(matches!(result, Err(GmshError::Cancelled)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classifies_geometry_extensions_and_rejects_iges() {
        assert_eq!(
            classify_geometry(Path::new("plate.step")).unwrap(),
            GeometryKind::Step
        );
        assert_eq!(
            classify_geometry(Path::new("plate.STP")).unwrap(),
            GeometryKind::Step
        );
        assert_eq!(
            classify_geometry(Path::new("box.BREP")).unwrap(),
            GeometryKind::Brep
        );
        assert_eq!(
            classify_geometry(Path::new("lame.geo")).unwrap(),
            GeometryKind::Geo
        );

        let iges = classify_geometry(Path::new("box.iges")).unwrap_err();
        assert!(matches!(iges, GmshError::UnsupportedGeometry(_)));
        let message = iges.to_string();
        assert!(message.contains("IGES"), "got: {message}");
        assert!(message.contains("surface-only"), "got: {message}");
        assert!(matches!(
            classify_geometry(Path::new("box.igs")),
            Err(GmshError::UnsupportedGeometry(_))
        ));
        assert!(matches!(
            classify_geometry(Path::new("model.stl")),
            Err(GmshError::UnsupportedGeometry(_))
        ));
        assert!(matches!(
            classify_geometry(Path::new("no_extension")),
            Err(GmshError::UnsupportedGeometry(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn gmsh_quote_rejects_non_utf8_paths() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let path = PathBuf::from(OsString::from_vec(vec![b'/', b'x', 0xff]));
        let error = gmsh_quote(&path).unwrap_err();
        assert!(matches!(error, GmshError::InvalidParameter(_)));
        assert!(error.to_string().contains("not valid UTF-8"));
    }

    #[test]
    fn generate_mesh_rejects_invalid_max_size_before_spawning() {
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let error = generate_mesh(
                &GmshConfig::without_gmsh(),
                Path::new("/tmp/plate.step"),
                Some(bad),
                Path::new("/tmp/out.msh"),
                &|| false,
                &mut |_| {},
            )
            .unwrap_err();
            assert!(
                matches!(error, GmshError::InvalidParameter(_)),
                "max size {bad} should be invalid, got {error:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn cad_generation_3d_uses_two_phase_protocol_and_literal_physical_groups() {
        let dir = temp_dir("generate-3d");
        let fixture = dir.join("fixture.msh");
        std::fs::write(&fixture, "2.2 mesh fixture\n").unwrap();
        let input = dir.join("box.step");
        std::fs::write(&input, "ISO-10303-21;").unwrap();
        let output = dir.join("out.msh");
        let probe_capture = dir.join("probe.geo");
        let script_capture = dir.join("mesh.geo");
        let args_log = dir.join("args.log");
        let body = format!(
            r#"if [ "$1" = "--version" ]; then echo "5.0.0-fake"; exit 0; fi
if [ "$1" = "-0" ]; then
  cp "$2" '{probe_capture}'
  printf '%s\n' "$@" > '{probe_args_log}'
  printf 'PROTO counts 1 6\nPROTO V 10\nPROTO S 1\nPROTO S 2\nPROTO S 3\nPROTO S 4\nPROTO S 5\nPROTO S 6\nPROTO dim 3\nPROTO B 1\nPROTO B 2\nPROTO B 3\nPROTO B 4\nPROTO B 5\nPROTO B 6\n'
  exit 0
fi
cp "$2" '{script_capture}'
printf '%s\n' "$@" > '{args_log}'
echo "meshing 3d"
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then cp '{fixture}' "$arg"; fi
  prev="$arg"
done
exit 0"#,
            probe_capture = probe_capture.display(),
            probe_args_log = dir.join("probe_args.log").display(),
            script_capture = script_capture.display(),
            args_log = args_log.display(),
            fixture = fixture.display(),
        );
        let fake = write_fake_gmsh(&dir, "fake-gmsh", &body);
        let mut logs = Vec::new();
        let info = generate_mesh(
            &GmshConfig::with_program(fake),
            &input,
            Some(0.25),
            &output,
            &|| false,
            &mut |line| logs.push(line.to_string()),
        )
        .expect("3D CAD generation should succeed");
        assert_eq!(
            info,
            GeneratedMeshInfo {
                geometry_kind: GeometryKind::Step,
                dim: 3,
                domain_entities: 1,
                boundary_entities: 6,
            }
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("Using Gmsh 5.0.0-fake"))
        );
        assert!(logs.iter().any(|line| line.contains("meshing 3d")));

        let probe_text = std::fs::read_to_string(&probe_capture).unwrap();
        assert!(probe_text.contains("SetFactory(\"OpenCASCADE\");"));
        assert!(probe_text.contains(&format!("Merge \"{}\";", input.display())));
        assert!(probe_text.contains("Printf(\"PROTO V %.0f\", vols(i));"));
        assert!(probe_text.contains("Printf(\"PROTO B %.0f\", b(i));"));
        let probe_args = std::fs::read_to_string(dir.join("probe_args.log")).unwrap();
        let probe_args: Vec<&str> = probe_args.lines().collect();
        assert_eq!(probe_args[0], "-0");
        assert_eq!(probe_args[2..], ["-nopopup", "-v", "3"]);

        let script = std::fs::read_to_string(&script_capture).unwrap();
        for required in [
            "Mesh.MshFileVersion = 2.2;",
            "Mesh.Binary = 0;",
            "Mesh.SaveAll = 0;",
            "Mesh.ElementOrder = 1;",
            "Mesh.RecombineAll = 0;",
            "Mesh.MeshSizeMax = 0.25;",
            "Physical Surface(\"surface_1\") = {1};",
            "Physical Surface(\"surface_2\") = {2};",
            "Physical Surface(\"surface_3\") = {3};",
            "Physical Surface(\"surface_4\") = {4};",
            "Physical Surface(\"surface_5\") = {5};",
            "Physical Surface(\"surface_6\") = {6};",
            "Physical Volume(\"domain\") = {10};",
        ] {
            assert!(
                script.contains(required),
                "missing '{required}' in:\n{script}"
            );
        }
        assert!(!script.contains("Mesh.SaveAll = 1"));
        assert!(!script.contains("Physical Curve"));
        assert!(!script.contains("Physical Point"));
        assert!(!script.contains("Sprintf"));

        let mesh_args = std::fs::read_to_string(&args_log).unwrap();
        let mesh_args: Vec<&str> = mesh_args.lines().collect();
        assert_eq!(mesh_args[0], "-3");
        assert!(mesh_args[1].ends_with("mesh.geo"));
        assert_eq!(
            mesh_args[2..],
            ["-o", output.to_str().unwrap(), "-nopopup", "-v", "2"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn cad_generation_2d_creates_curve_groups_and_auto_size_omits_mesh_size_max() {
        let dir = temp_dir("generate-2d");
        let fixture = dir.join("fixture.msh");
        std::fs::write(&fixture, "2.2 mesh fixture\n").unwrap();
        let input = dir.join("plate.brep");
        std::fs::write(&input, "DBRep_DrawableShape").unwrap();
        let output = dir.join("out.msh");
        let script_capture = dir.join("mesh.geo");
        let args_log = dir.join("args.log");
        let body = format!(
            r#"if [ "$1" = "--version" ]; then echo "5.0.0-fake"; exit 0; fi
if [ "$1" = "-0" ]; then
  printf 'PROTO counts 0 1\nPROTO S 5\nPROTO dim 2\nPROTO B 1\nPROTO B 2\nPROTO B 3\nPROTO B 4\n'
  exit 0
fi
cp "$2" '{script_capture}'
printf '%s\n' "$@" > '{args_log}'
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then cp '{fixture}' "$arg"; fi
  prev="$arg"
done
exit 0"#,
            script_capture = script_capture.display(),
            args_log = args_log.display(),
            fixture = fixture.display(),
        );
        let fake = write_fake_gmsh(&dir, "fake-gmsh", &body);
        let info = generate_mesh(
            &GmshConfig::with_program(fake),
            &input,
            None,
            &output,
            &|| false,
            &mut |_| {},
        )
        .expect("2D CAD generation should succeed");
        assert_eq!(
            info,
            GeneratedMeshInfo {
                geometry_kind: GeometryKind::Brep,
                dim: 2,
                domain_entities: 1,
                boundary_entities: 4,
            }
        );
        let script = std::fs::read_to_string(&script_capture).unwrap();
        assert!(script.contains("Physical Curve(\"curve_1\") = {1};"));
        assert!(script.contains("Physical Curve(\"curve_4\") = {4};"));
        assert!(script.contains("Physical Surface(\"domain\") = {5};"));
        assert!(!script.contains("Mesh.MeshSizeMax"));
        assert!(!script.contains("Physical Surface(\"surface_"));
        let mesh_args = std::fs::read_to_string(&args_log).unwrap();
        assert_eq!(mesh_args.lines().next(), Some("-2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn geo_generation_wraps_script_and_enforces_msh22_options() {
        let dir = temp_dir("generate-geo");
        let fixture = dir.join("fixture.msh");
        std::fs::write(&fixture, "2.2 mesh fixture\n").unwrap();
        let input = dir.join("lame.geo");
        std::fs::write(&input, "// native geo script\n").unwrap();
        let output = dir.join("out.msh");
        let probe_capture = dir.join("probe.geo");
        let script_capture = dir.join("mesh.geo");
        let args_log = dir.join("args.log");
        let body = format!(
            r#"if [ "$1" = "--version" ]; then echo "5.0.0-fake"; exit 0; fi
if [ "$1" = "-0" ]; then
  cp "$2" '{probe_capture}'
  printf 'PROTO counts 0 1\nPROTO S 10\nPROTO dim 2\n'
  exit 0
fi
cp "$2" '{script_capture}'
printf '%s\n' "$@" > '{args_log}'
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then cp '{fixture}' "$arg"; fi
  prev="$arg"
done
exit 0"#,
            probe_capture = probe_capture.display(),
            script_capture = script_capture.display(),
            args_log = args_log.display(),
            fixture = fixture.display(),
        );
        let fake = write_fake_gmsh(&dir, "fake-gmsh", &body);
        let info = generate_mesh(
            &GmshConfig::with_program(fake),
            &input,
            Some(0.5),
            &output,
            &|| false,
            &mut |_| {},
        )
        .expect(".geo passthrough should succeed");
        assert_eq!(info.geometry_kind, GeometryKind::Geo);
        assert_eq!(info.dim, 2);
        let probe_text = std::fs::read_to_string(&probe_capture).unwrap();
        assert!(probe_text.contains(&format!("Include \"{}\";", input.display())));
        let script = std::fs::read_to_string(&script_capture).unwrap();
        assert!(script.contains(&format!("Include \"{}\";", input.display())));
        for required in [
            "Mesh.MshFileVersion = 2.2;",
            "Mesh.Binary = 0;",
            "Mesh.SaveAll = 0;",
            "Mesh.MeshSizeMax = 0.5;",
        ] {
            assert!(
                script.contains(required),
                "missing '{required}' in:\n{script}"
            );
        }
        assert!(!script.contains("Physical Surface(\"domain\")"));
        let args = std::fs::read_to_string(&args_log).unwrap();
        let args: Vec<&str> = args.lines().collect();
        assert_eq!(args[0], "-2");
        assert!(args[1].ends_with("mesh.geo"));
        assert_eq!(
            args[2..],
            [
                "-format",
                "msh22",
                "-o",
                output.to_str().unwrap(),
                "-clmax",
                "0.5",
                "-nopopup",
                "-v",
                "2",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn generation_probe_errors_are_structured() {
        let dir = temp_dir("generate-probe-error");
        let input = dir.join("box.step");
        std::fs::write(&input, "ISO-10303-21;").unwrap();
        let output = dir.join("out.msh");
        let fake = write_fake_gmsh(
            &dir,
            "fake-gmsh",
            r#"if [ "$1" = "--version" ]; then echo "5.0.0"; exit 0; fi
if [ "$1" = "-0" ]; then echo "PROTO counts 0 0"; exit 0; fi
exit 1"#,
        );
        let error = generate_mesh(
            &GmshConfig::with_program(fake),
            &input,
            None,
            &output,
            &|| false,
            &mut |_| {},
        )
        .unwrap_err();
        assert!(matches!(error, GmshError::Geometry(_)));
        assert!(error.to_string().contains("no dimension found"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn generation_nonzero_exit_reports_generate_stage() {
        let dir = temp_dir("generate-fail");
        let input = dir.join("box.step");
        std::fs::write(&input, "ISO-10303-21;").unwrap();
        let output = dir.join("out.msh");
        let fake = write_fake_gmsh(
            &dir,
            "fake-gmsh",
            r#"if [ "$1" = "--version" ]; then echo "5.0.0"; exit 0; fi
if [ "$1" = "-0" ]; then printf 'PROTO dim 3\nPROTO V 1\nPROTO B 1\n'; exit 0; fi
echo "stderr generation boom" >&2
exit 7"#,
        );
        let error = generate_mesh(
            &GmshConfig::with_program(fake),
            &input,
            None,
            &output,
            &|| false,
            &mut |_| {},
        )
        .unwrap_err();
        match error {
            GmshError::GmshNonZeroExit {
                stage,
                exit_code,
                log_tail,
            } => {
                assert_eq!(stage, GmshStage::Generate);
                assert_eq!(exit_code, Some(7));
                assert!(log_tail.contains("stderr generation boom"));
            }
            other => panic!("expected generate non-zero exit, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn generation_cancellation_kills_child_process() {
        let dir = temp_dir("generate-cancel");
        let input = dir.join("box.step");
        std::fs::write(&input, "ISO-10303-21;").unwrap();
        let output = dir.join("out.msh");
        let fake = write_fake_gmsh(
            &dir,
            "fake-gmsh",
            r#"if [ "$1" = "--version" ]; then echo "5.0.0"; exit 0; fi
if [ "$1" = "-0" ]; then printf 'PROTO dim 3\nPROTO V 1\nPROTO B 1\n'; exit 0; fi
echo "generation started"
exec sleep 60"#,
        );
        let (log_tx, log_rx) = mpsc::channel::<String>();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker = thread::spawn({
            let cancelled = std::sync::Arc::clone(&cancelled);
            move || {
                generate_mesh(
                    &GmshConfig::with_program(fake),
                    &input,
                    None,
                    &output,
                    &move || cancelled.load(std::sync::atomic::Ordering::Acquire),
                    &mut |line| {
                        let _ = log_tx.send(line.to_string());
                    },
                )
            }
        });
        loop {
            let line = log_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("worker should log generation start");
            if line.contains("generation started") {
                break;
            }
        }
        cancelled.store(true, std::sync::atomic::Ordering::Release);
        let result = worker.join().expect("worker should join cleanly");
        assert!(matches!(result, Err(GmshError::Cancelled)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
