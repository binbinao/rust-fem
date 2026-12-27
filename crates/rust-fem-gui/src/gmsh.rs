//! Gmsh CLI adapter: discovery, version probing, and 2.2 ASCII conversion.
//!
//! Only this module invokes the external `gmsh` executable. It never links
//! libgmsh or uses FFI; all exchanges happen through files, command-line
//! arguments, and captured stdout/stderr text.

use std::ffi::OsString;
use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use rust_fem::error::FemError;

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
}

impl fmt::Display for GmshStage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Probe => formatter.write_str("probe"),
            Self::Convert => formatter.write_str("convert"),
        }
    }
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
    Io(String),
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
}
