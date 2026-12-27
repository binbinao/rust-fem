use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem_gui::app::{AppState, DiagnosticSeverity, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::{CustomJob, InlineJobRunner, JobEvent, JobRunner};
use rust_fem_gui::ui;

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
2 2 2 10 1 2 3 4
3 1 2 1 1 1 2
$EndElements
"#;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-import-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn project_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("examples/cantilever_q4")
}

fn copy_example_case(dir: &Path) -> PathBuf {
    let source = project_dir();
    std::fs::copy(source.join("mesh.msh"), dir.join("mesh.msh")).unwrap();
    let case_path = dir.join("case.json");
    std::fs::copy(source.join("case.json"), &case_path).unwrap();
    case_path
}

fn inline_state(gmsh_config: GmshConfig) -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), gmsh_config)
}

fn open_example(state: &mut AppState, dir: &Path) -> PathBuf {
    let case_path = copy_example_case(dir);
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert!(state.project().is_some());
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    case_path
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn write_file(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    path
}

fn last_error(state: &AppState) -> String {
    state
        .diagnostics()
        .iter()
        .rev()
        .find(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .map(|diagnostic| diagnostic.message.clone())
        .unwrap_or_default()
}

fn diagnostics_contain(state: &AppState, needle: &str) -> bool {
    state
        .diagnostics()
        .iter()
        .any(|diagnostic| diagnostic.message.contains(needle))
}

#[cfg(unix)]
fn write_executable(path: &Path, content: &str) {
    use std::os::unix::fs::PermissionsExt;

    std::fs::write(path, content).unwrap();
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).unwrap();
}

#[cfg(unix)]
fn fake_gmsh(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    write_executable(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

#[cfg(unix)]
fn fake_gmsh_copying_fixture(dir: &Path, fixture: &Path) -> PathBuf {
    fake_gmsh(
        dir,
        "fake-gmsh-copy",
        &format!(
            r#"if [ "$1" = "--version" ]; then echo "5.0.0-fake"; exit 0; fi
echo "fake conversion starting"
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then cp '{}' "$arg"; fi
  prev="$arg"
done
exit 0"#,
            fixture.display()
        ),
    )
}

struct HoldingRunner {
    cancels: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
}

impl HoldingRunner {
    fn new() -> (Self, Arc<Mutex<Vec<Arc<AtomicBool>>>>) {
        let cancels = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                cancels: Arc::clone(&cancels),
            },
            cancels,
        )
    }
}

impl JobRunner for HoldingRunner {
    fn submit(
        &mut self,
        _id: u64,
        _job: CustomJob,
        _events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    ) {
        self.cancels.lock().unwrap().push(cancel);
    }
}

#[test]
fn import_2_2_ascii_without_gmsh_updates_project_persistence_and_ui() {
    let dir = temp_dir("direct");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    open_example(&mut state, &project);
    let input = write_file(&source_dir, "grid.msh", SIMPLE_2D_MSH);

    state.request_import_mesh(&input);
    assert!(state.is_importing_mesh());
    assert_eq!(
        state.import_state().map(|import| import.stage()),
        Some("Starting Mesh import…")
    );
    state.poll_jobs();
    assert!(!state.is_importing_mesh());
    assert!(state.import_state().is_none());

    let project_state = state.project().unwrap();
    let mesh = project_state.mesh().unwrap();
    assert_eq!(mesh.nodes.len(), 4);
    assert_eq!(mesh.domain_cells().len(), 2);
    assert_eq!(mesh.physical_groups.len(), 2);
    assert_eq!(project_state.config().mesh_path, project.join("grid.msh"));
    assert!(project_state.is_dirty());
    assert_eq!(state.selection(), TreeSelection::Mesh);
    assert!(state.viewport().has_scene());
    let target = project.join("grid.msh");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), SIMPLE_2D_MSH);
    assert!(
        diagnostics_contain(
            &state,
            "Mesh loaded: 4 nodes / 2 elements — run Check Model"
        ),
        "import log should mention counts and Check Model"
    );
    assert!(
        state
            .diagnostics()
            .iter()
            .any(|d| d.message.contains("Reading Gmsh 2.2 ASCII Mesh"))
    );

    state.save().unwrap();
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(project.join("case.json")).unwrap()).unwrap();
    assert_eq!(saved["mesh_path"], "grid.msh");

    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.query_all_by_label("Nodes: 4").next().is_some());
    assert!(
        harness
            .query_all_by_label_contains("Bounding box diagonal:")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Max element size:")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Assumes consistent SI units")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("dim 1 tag 1 bottom")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("dim 2 tag 10 domain")
            .next()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn import_4_x_converts_via_fake_gmsh_and_persists_2_2_mesh() {
    let dir = temp_dir("convert-ok");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::create_dir_all(&tools).unwrap();

    let fixture = write_file(&tools, "converted_fixture.msh", SIMPLE_2D_MSH);
    let fake = fake_gmsh_copying_fixture(&tools, &fixture);
    let mut state = inline_state(GmshConfig::with_program(fake));
    open_example(&mut state, &project);
    let input = write_file(
        &source_dir,
        "converted.msh",
        "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n",
    );

    state.request_import_mesh(&input);
    assert!(state.is_importing_mesh());
    state.poll_jobs();
    assert!(!state.is_importing_mesh());

    let project_state = state.project().unwrap();
    assert_eq!(
        project_state.mesh().unwrap().nodes.len(),
        4,
        "import diagnostics: {:?}",
        state.diagnostics()
    );
    assert_eq!(project_state.mesh().unwrap().domain_cells().len(), 2);
    assert!(
        project_state
            .mesh()
            .unwrap()
            .physical_groups
            .iter()
            .any(|group| group.name.as_deref() == Some("bottom"))
    );
    assert!(
        project_state
            .mesh()
            .unwrap()
            .physical_groups
            .iter()
            .any(|group| group.name.as_deref() == Some("domain"))
    );
    assert_eq!(
        project_state.config().mesh_path,
        project.join("converted.msh")
    );
    let target = project.join("converted.msh");
    let saved_mesh = std::fs::read_to_string(&target).unwrap();
    assert!(saved_mesh.contains("2.2 0 8"));
    assert!(saved_mesh.contains("$PhysicalNames"));
    assert!(diagnostics_contain(&state, "fake conversion starting"));
    assert!(diagnostics_contain(&state, "Using Gmsh 5.0.0-fake"));
    assert!(diagnostics_contain(&state, "Converted Mesh"));
    assert!(diagnostics_contain(
        &state,
        "Mesh loaded: 4 nodes / 2 elements — run Check Model"
    ));
    assert!(
        std::fs::read_dir(&project)
            .unwrap()
            .filter_map(Result::ok)
            .all(|entry| !entry.file_name().to_string_lossy().ends_with(".tmp"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn open_case_with_4_2_mesh_converts_without_overwriting_source() {
    let dir = temp_dir("open-42");
    let project = dir.join("project");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let fixture = write_file(&tools, "converted_fixture.msh", SIMPLE_2D_MSH);
    let fake = fake_gmsh_copying_fixture(&tools, &fixture);
    let source = project.join("mesh42.msh");
    std::fs::write(&source, "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n").unwrap();
    let case_path = project.join("case_42.json");
    std::fs::write(
        &case_path,
        r#"{
            "mesh_path": "mesh42.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
            "dirichlet": [],
            "surface_tractions": [],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0]
        }"#,
    )
    .unwrap();

    let mut state = inline_state(GmshConfig::with_program(fake));
    state.open_case_at(&case_path);
    assert!(state.is_loading_mesh());
    state.poll_jobs();
    assert!(!state.is_loading_mesh());
    let project_state = state.project().unwrap();
    assert_eq!(project_state.mesh().unwrap().nodes.len(), 4);
    assert_eq!(project_state.config().mesh_path, source);
    assert!(
        std::fs::read_to_string(&source)
            .unwrap()
            .contains("4.2 0 8"),
        "opening a case must not overwrite the original 4.2 mesh"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn import_binary_2_2_requires_gmsh_conversion() {
    let dir = temp_dir("binary-22");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let fixture = write_file(&tools, "converted_fixture.msh", SIMPLE_2D_MSH);
    let fake = fake_gmsh_copying_fixture(&tools, &fixture);
    let mut state = inline_state(GmshConfig::with_program(fake));
    open_example(&mut state, &project);
    let input = source_dir.join("binary.msh");
    std::fs::write(&input, b"$MeshFormat\n2.2 1 8\n\x00\x01\x02\x03").unwrap();

    state.request_import_mesh(&input);
    state.poll_jobs();
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 4);
    let target = project.join("binary.msh");
    let target_text = std::fs::read_to_string(target).unwrap();
    assert!(target_text.contains("2.2 0 8"));
    assert!(diagnostics_contain(&state, "fake conversion starting"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn overwrite_prompt_cancel_preserves_old_mesh_and_target_file() {
    let dir = temp_dir("overwrite-cancel");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    open_example(&mut state, &project);
    let old_target = std::fs::read_to_string(project.join("mesh.msh")).unwrap();
    let input = write_file(&source_dir, "mesh.msh", SIMPLE_2D_MSH);

    state.request_import_mesh(&input);
    assert!(!state.is_importing_mesh());
    let prompt = state
        .mesh_overwrite_prompt()
        .expect("existing target should ask for overwrite");
    assert_eq!(prompt.target, project.join("mesh.msh"));

    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.query_by_label("Mesh file already exists").is_some());
    assert!(harness.query_by_label("Overwrite").is_some());
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(harness.state().mesh_overwrite_prompt().is_none());
    assert_eq!(
        harness
            .state()
            .project()
            .unwrap()
            .mesh()
            .unwrap()
            .nodes
            .len(),
        85
    );
    assert!(!harness.state().is_dirty());
    assert_eq!(
        std::fs::read_to_string(project.join("mesh.msh")).unwrap(),
        old_target
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn overwrite_confirmed_replaces_target_file_and_current_mesh() {
    let dir = temp_dir("overwrite-confirm");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    open_example(&mut state, &project);
    let input = write_file(&source_dir, "mesh.msh", SIMPLE_2D_MSH);

    state.request_import_mesh(&input);
    assert!(state.mesh_overwrite_prompt().is_some());
    state.resolve_mesh_overwrite(true);
    assert!(state.mesh_overwrite_prompt().is_none());
    assert!(state.is_importing_mesh());
    state.poll_jobs();
    assert!(!state.is_importing_mesh());
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 4);
    assert_eq!(
        std::fs::read_to_string(project.join("mesh.msh")).unwrap(),
        SIMPLE_2D_MSH
    );
    assert!(state.is_dirty());
    assert_eq!(state.selection(), TreeSelection::Mesh);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn overwrite_failure_preserves_existing_target_and_current_mesh() {
    let dir = temp_dir("overwrite-fail");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    open_example(&mut state, &project);
    let old_target = std::fs::read_to_string(project.join("mesh.msh")).unwrap();
    let input = write_file(
        &source_dir,
        "mesh.msh",
        "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\nbad\n",
    );

    state.request_import_mesh(&input);
    state.resolve_mesh_overwrite(true);
    state.poll_jobs();
    assert!(!state.is_importing_mesh());
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    assert!(!state.is_dirty());
    assert_eq!(
        std::fs::read_to_string(project.join("mesh.msh")).unwrap(),
        old_target
    );
    let error = last_error(&state);
    assert!(error.contains("Mesh import failed"), "got: {error}");
    assert!(error.contains("failed to parse Mesh"), "got: {error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_parse_errors_preserve_old_mesh_and_log_error() {
    let dir = temp_dir("parse-fail");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    open_example(&mut state, &project);
    let input = write_file(
        &source_dir,
        "broken.msh",
        "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\n1\n1 NaN 0 0\n$EndNodes\n$Elements\n0\n$EndElements\n",
    );

    state.request_import_mesh(&input);
    state.poll_jobs();
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    assert!(!state.is_dirty());
    assert!(!project.join("broken.msh").exists());
    let error = last_error(&state);
    assert!(error.contains("failed to parse Mesh"), "got: {error}");
    assert!(error.contains("finite"), "got: {error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_gmsh_import_gives_install_guidance_and_preserves_mesh() {
    let dir = temp_dir("missing-gmsh");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    open_example(&mut state, &project);
    let input = write_file(
        &source_dir,
        "v42.msh",
        "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n",
    );

    state.request_import_mesh(&input);
    state.poll_jobs();
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    assert!(!state.is_dirty());
    assert!(!project.join("v42.msh").exists());
    let error = last_error(&state);
    assert!(error.contains("Gmsh CLI not found"), "got: {error}");
    assert!(error.contains("brew install gmsh"), "got: {error}");
    assert!(error.contains("RUST_FEM_GMSH"), "got: {error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn low_gmsh_version_reports_guidance_and_preserves_mesh() {
    let dir = temp_dir("low-version");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let fake = fake_gmsh(
        &tools,
        "fake-gmsh-old",
        r#"if [ "$1" = "--version" ]; then echo "3.0.0"; exit 0; fi
exit 1"#,
    );
    let mut state = inline_state(GmshConfig::with_program(fake));
    open_example(&mut state, &project);
    let input = write_file(
        &source_dir,
        "v42.msh",
        "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n",
    );

    state.request_import_mesh(&input);
    state.poll_jobs();
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    assert!(!state.is_dirty());
    let error = last_error(&state);
    assert!(error.contains("3.0.0"), "got: {error}");
    assert!(error.contains("4.0"), "got: {error}");
    assert!(error.contains("brew install gmsh"), "got: {error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn gmsh_nonzero_exit_reports_stage_exit_code_and_stderr_tail() {
    let dir = temp_dir("nonzero");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let fake = fake_gmsh(
        &tools,
        "fake-gmsh-fail",
        r#"if [ "$1" = "--version" ]; then echo "5.0.0"; exit 0; fi
echo "stderr boom" >&2
exit 7"#,
    );
    let mut state = inline_state(GmshConfig::with_program(fake));
    open_example(&mut state, &project);
    let input = write_file(
        &source_dir,
        "v42.msh",
        "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n",
    );

    state.request_import_mesh(&input);
    state.poll_jobs();
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    assert!(!state.is_dirty());
    assert!(!project.join("v42.msh").exists());
    let error = last_error(&state);
    assert!(error.contains("convert"), "got: {error}");
    assert!(error.contains("exit code 7"), "got: {error}");
    assert!(error.contains("stderr boom"), "got: {error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn gmsh_spawn_failure_reports_structured_error() {
    let dir = temp_dir("spawn-fail");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let bad_interpreter = tools.join("fake-gmsh-bad-interpreter");
    write_executable(&bad_interpreter, "#!/no/such/interpreter\n");
    let mut state = inline_state(GmshConfig::with_program(bad_interpreter));
    open_example(&mut state, &project);
    let input = write_file(
        &source_dir,
        "v42.msh",
        "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n",
    );

    state.request_import_mesh(&input);
    state.poll_jobs();
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    let error = last_error(&state);
    assert!(error.contains("failed to start Gmsh"), "got: {error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_requires_open_case_and_button_is_disabled_without_project() {
    let mut state = inline_state(GmshConfig::without_gmsh());
    let source_dir = temp_dir("needs-project");
    let input = write_file(&source_dir, "grid.msh", SIMPLE_2D_MSH);
    state.request_import_mesh(&input);
    assert!(state.project().is_none());
    assert!(last_error(&state).contains("open or create an Analysis Case"));
    let _ = std::fs::remove_dir_all(&source_dir);

    let mut harness = ui_harness(state);
    harness.run();
    let import = harness.get_by_label("Import Mesh");
    assert!(import.accesskit_node().is_disabled());
}

#[test]
fn open_case_progress_ui_exposes_cancel_load() {
    let dir = temp_dir("open-progress-ui");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mesh = write_file(&project, "mesh.msh", SIMPLE_2D_MSH);
    let case_path = project.join("case.json");
    std::fs::write(
        &case_path,
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
            "dirichlet": [],
            "surface_tractions": [],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0]
        }"#,
    )
    .unwrap();
    assert!(mesh.exists());
    let (runner, cancels) = HoldingRunner::new();
    let mut state =
        AppState::with_job_runner_and_gmsh(Box::new(runner), GmshConfig::without_gmsh());
    state.open_case_at(&case_path);
    assert!(state.is_loading_mesh());
    assert!(!state.is_cancelling_mesh_load());
    assert_eq!(cancels.lock().unwrap().len(), 1);

    let mut harness = ui_harness(state);
    harness.step();
    assert!(harness.query_by_label("Loading Mesh…").is_some());
    assert!(harness.query_by_label("Cancel Load").is_some());
    harness.get_by_label("Cancel Load").click();
    harness.step();
    assert!(harness.state().is_cancelling_mesh_load());
    harness.step();
    assert!(harness.query_by_label("Cancelling Mesh load…").is_some());
    assert!(cancels.lock().unwrap()[0].load(Ordering::Acquire));
    let cancel = harness.get_by_label("Cancel Load");
    assert!(cancel.accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_into_draft_preselects_material_kind_for_3d_mesh() {
    const SIMPLE_3D_MSH: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
1
3 10 "domain"
$EndPhysicalNames
$Nodes
4
1 0 0 0
2 1 0 0
3 0 1 0
4 0 0 1
$EndNodes
$Elements
1
1 4 2 10 1 1 2 3 4
$EndElements
"#;
    let dir = temp_dir("draft-kind");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    state.new_case_at(project.join("case.json"));
    assert!(!state.material_editor().defined());
    let input = write_file(&source_dir, "tet.msh", SIMPLE_3D_MSH);
    state.request_import_mesh(&input);
    state.poll_jobs();
    assert_eq!(state.mesh_dim(), Some(3));
    assert!(!state.material_editor().defined());
    assert_eq!(
        state.material_editor().kind(),
        rust_fem::material::ElasticityKind::ThreeDimensional
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_progress_ui_shows_stage_and_cancel_sets_cancel_flag() {
    let dir = temp_dir("progress-ui");
    let project = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let (runner, cancels) = HoldingRunner::new();
    let mut state =
        AppState::with_job_runner_and_gmsh(Box::new(runner), GmshConfig::without_gmsh());
    state.new_case_at(project.join("case.json"));
    let input = write_file(&source_dir, "grid.msh", SIMPLE_2D_MSH);
    state.request_import_mesh(&input);
    assert!(state.is_importing_mesh());
    assert_eq!(
        state.import_state().map(|import| import.stage()),
        Some("Starting Mesh import…")
    );
    assert_eq!(cancels.lock().unwrap().len(), 1);

    let mut harness = ui_harness(state);
    harness.step();
    assert!(harness.query_by_label("Importing Mesh…").is_some());
    assert!(harness.query_by_label("Starting Mesh import…").is_some());
    assert!(harness.query_by_label("Cancel Import").is_some());
    harness.get_by_label("Cancel Import").click();
    harness.step();
    assert!(harness.state().import_state().unwrap().is_cancelling());
    assert_eq!(
        harness.state().import_state().unwrap().stage(),
        "Cancelling Mesh import…"
    );
    assert!(cancels.lock().unwrap()[0].load(Ordering::Acquire));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
#[ignore = "requires a locally installed Gmsh CLI (>= 4.0); run explicitly"]
fn real_gmsh_converts_4_2_msh_and_imports() {
    use std::process::Command;

    let info = rust_fem_gui::gmsh::probe_gmsh(&GmshConfig::from_env())
        .expect("real Gmsh CLI should be available for opt-in E2E");
    let dir = temp_dir("real-gmsh");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures/lame_cylinder.msh");
    let v42 = dir.join("lame_4_2.msh");
    let status = Command::new(&info.program)
        .arg(&fixture)
        .args(["-format", "msh42", "-o"])
        .arg(&v42)
        .arg("-save")
        .status()
        .expect("spawn real Gmsh");
    assert!(status.success(), "Gmsh should write an MSH 4.2 fixture");
    assert!(std::fs::read_to_string(&v42).unwrap().contains("4.2 0 8"));

    let mut state = inline_state(GmshConfig::from_env());
    state.new_case_at(project.join("case.json"));
    state.request_import_mesh(&v42);
    assert!(state.is_importing_mesh());
    state.poll_jobs();
    assert!(!state.is_importing_mesh());
    let mesh = state.project().unwrap().mesh().unwrap();
    assert_eq!(mesh.nodes.len(), 9801);
    assert_eq!(mesh.domain_cells().len(), 9600);
    assert!(
        mesh.physical_groups
            .iter()
            .any(|group| group.name.as_deref() == Some("outer"))
    );
    assert!(project.join("lame_4_2.msh").exists());
    assert!(diagnostics_contain(
        &state,
        "Mesh loaded: 9801 nodes / 9600 elements — run Check Model"
    ));
    let _ = std::fs::remove_dir_all(&dir);
}
