use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem::mesh::CellType;
use rust_fem_gui::app::{AppState, DiagnosticSeverity, MeshJobKind, TreeSelection};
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
        "rust-fem-generate-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn example_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("examples/cantilever_q4")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn open_example(state: &mut AppState, dir: &Path) {
    std::fs::copy(example_dir().join("mesh.msh"), dir.join("mesh.msh")).unwrap();
    let case_path = dir.join("case.json");
    std::fs::copy(example_dir().join("case.json"), &case_path).unwrap();
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
}

fn inline_state(gmsh_config: GmshConfig) -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), gmsh_config)
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn write_file(path: &Path, content: &str) -> PathBuf {
    std::fs::write(path, content).unwrap();
    path.to_path_buf()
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
fn fake_gmsh_generating(tools: &Path, fixture: &Path) -> PathBuf {
    let script = tools.join("fake-gmsh-generate");
    write_executable(
        &script,
        &format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--version\" ]; then echo \"5.0.0-fake\"; exit 0; fi\n\
             if [ \"$1\" = \"-0\" ]; then\n\
               printf 'PROTO counts 0 1\\nPROTO S 10\\nPROTO dim 2\\nPROTO B 1\\nPROTO B 2\\nPROTO B 3\\nPROTO B 4\\n'\n\
               exit 0\n\
             fi\n\
             echo \"fake meshing\"\n\
             prev=\"\"\n\
             for arg in \"$@\"; do\n\
               if [ \"$prev\" = \"-o\" ]; then cp '{}' \"$arg\"; fi\n\
               prev=\"$arg\"\n\
             done\n\
             exit 0\n",
            fixture.display()
        ),
    );
    script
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

#[cfg(unix)]
#[test]
fn generate_mesh_from_step_updates_project_viewport_and_ui() {
    let dir = temp_dir("step-ui");
    let project = dir.join("project");
    let source = dir.join("source");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let fixture = write_file(&tools.join("fixture.msh"), SIMPLE_2D_MSH);
    let fake = fake_gmsh_generating(&tools, &fixture);
    let step = write_file(&source.join("plate.step"), "ISO-10303-21;");
    let mut state = inline_state(GmshConfig::with_program(fake));
    open_example(&mut state, &project);
    state.set_generate_max_size_text("0.25");

    state.request_generate_mesh(&step);
    assert!(state.is_generating_mesh());
    assert_eq!(
        state.mesh_task_state().map(|task| task.kind()),
        Some(MeshJobKind::Generate)
    );
    assert_eq!(
        state.generate_state().map(|task| task.stage()),
        Some("Starting Mesh generation…")
    );
    state.poll_jobs();
    assert!(!state.is_generating_mesh());
    assert!(state.mesh_task_state().is_none());

    let project_state = state.project().unwrap();
    assert_eq!(project_state.mesh().unwrap().nodes.len(), 4);
    assert_eq!(project_state.mesh().unwrap().domain_cells().len(), 2);
    assert_eq!(project_state.config().mesh_path, project.join("plate.msh"));
    assert!(project_state.is_dirty());
    assert_eq!(state.selection(), TreeSelection::Mesh);
    assert!(state.viewport().has_scene());
    let target = project.join("plate.msh");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), SIMPLE_2D_MSH);
    assert!(diagnostics_contain(&state, "fake meshing"));
    assert!(diagnostics_contain(&state, "Generated Mesh from"));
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

    state.save().unwrap();
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(project.join("case.json")).unwrap()).unwrap();
    assert_eq!(saved["mesh_path"], "plate.msh");

    let mut harness = ui_harness(state);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Bounding box diagonal:")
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
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generate_dialog_validates_mesh_size_max_and_shows_errors() {
    let dir = temp_dir("dialog");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    open_example(&mut state, &project);
    let mut harness = ui_harness(state);
    harness.run();

    harness.get_by_label("Generate Mesh").click();
    harness.run();
    assert!(harness.state().generate_dialog_open());
    assert!(
        harness
            .query_all_by_label_contains("IGES/IGS is not supported")
            .next()
            .is_some()
    );

    let field = harness.get_by_label("Max element size (MeshSizeMax)");
    field.set_text_value_accesskit("0");
    harness.run();
    assert_eq!(harness.state().generate_max_size_text(), "0");
    assert!(
        harness
            .query_all_by_label_contains("finite and greater than 0")
            .next()
            .is_some()
    );
    assert!(
        harness
            .get_by_label("Choose Geometry and Generate")
            .accesskit_node()
            .is_disabled()
    );

    let field = harness.get_by_label("Max element size (MeshSizeMax)");
    field.set_text_value_accesskit("0.5");
    harness.run();
    assert_eq!(harness.state().generate_max_size_text(), "0.5");
    assert!(harness.state().generate_max_size_error().is_none());
    assert!(
        !harness
            .get_by_label("Choose Geometry and Generate")
            .accesskit_node()
            .is_disabled()
    );

    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(!harness.state().generate_dialog_open());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generate_rejects_iges_and_invalid_max_size_without_touching_mesh() {
    let dir = temp_dir("reject");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut state = inline_state(GmshConfig::without_gmsh());
    open_example(&mut state, &project);
    let iges = write_file(&dir.join("box.iges"), "IGES surface-only");
    state.request_generate_mesh(&iges);
    assert!(!state.is_generating_mesh());
    let error = last_error(&state);
    assert!(error.contains("IGES"), "got: {error}");
    assert!(error.contains("surface-only"), "got: {error}");
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);

    let step = write_file(&dir.join("plate.step"), "ISO-10303-21;");
    state.set_generate_max_size_text("0");
    state.request_generate_mesh(&step);
    assert!(!state.is_generating_mesh());
    let error = last_error(&state);
    assert!(error.contains("finite and greater than 0"), "got: {error}");
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    assert!(!project.join("plate.msh").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn generate_overwrite_prompt_cancel_and_confirm_are_atomic() {
    let dir = temp_dir("overwrite");
    let project = dir.join("project");
    let source = dir.join("source");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let fixture = write_file(&tools.join("fixture.msh"), SIMPLE_2D_MSH);
    let fake = fake_gmsh_generating(&tools, &fixture);
    let step = write_file(&source.join("plate.step"), "ISO-10303-21;");
    let target = write_file(&project.join("plate.msh"), "old plate mesh");
    let mut state = inline_state(GmshConfig::with_program(fake));
    open_example(&mut state, &project);

    state.request_generate_mesh(&step);
    assert!(!state.is_generating_mesh());
    let prompt = state
        .mesh_overwrite_prompt()
        .expect("existing generated target should prompt");
    assert_eq!(prompt.target, target);
    state.resolve_mesh_overwrite(false);
    assert!(state.mesh_overwrite_prompt().is_none());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "old plate mesh");
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    assert!(!state.is_dirty());

    state.request_generate_mesh(&step);
    assert!(state.mesh_overwrite_prompt().is_some());
    state.resolve_mesh_overwrite(true);
    assert!(state.is_generating_mesh());
    state.poll_jobs();
    assert!(!state.is_generating_mesh());
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 4);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), SIMPLE_2D_MSH);
    assert!(state.is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn generate_failure_preserves_old_mesh_and_logs_structured_error() {
    let dir = temp_dir("fail");
    let project = dir.join("project");
    let source = dir.join("source");
    let tools = dir.join("tools");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let fake = tools.join("fake-gmsh-fail");
    write_executable(
        &fake,
        "#!/bin/sh\n\
         if [ \"$1\" = \"--version\" ]; then echo \"5.0.0\"; exit 0; fi\n\
         if [ \"$1\" = \"-0\" ]; then printf 'PROTO dim 2\\nPROTO S 10\\nPROTO B 1\\n'; exit 0; fi\n\
         echo \"stderr generate boom\" >&2\n\
         exit 7\n",
    );
    let step = write_file(&source.join("plate.step"), "ISO-10303-21;");
    let mut state = inline_state(GmshConfig::with_program(fake));
    open_example(&mut state, &project);

    state.request_generate_mesh(&step);
    state.poll_jobs();
    assert!(!state.is_generating_mesh());
    assert_eq!(state.project().unwrap().mesh().unwrap().nodes.len(), 85);
    assert!(!state.is_dirty());
    assert!(!project.join("plate.msh").exists());
    let error = last_error(&state);
    assert!(error.contains("Mesh generation failed"), "got: {error}");
    assert!(error.contains("generate"), "got: {error}");
    assert!(error.contains("exit code 7"), "got: {error}");
    assert!(error.contains("stderr generate boom"), "got: {error}");

    let project_no_gmsh = dir.join("project-no-gmsh");
    std::fs::create_dir_all(&project_no_gmsh).unwrap();
    let mut no_gmsh = inline_state(GmshConfig::without_gmsh());
    open_example(&mut no_gmsh, &project_no_gmsh);
    no_gmsh.request_generate_mesh(&step);
    no_gmsh.poll_jobs();
    let error = last_error(&no_gmsh);
    assert!(error.contains("Gmsh CLI not found"), "got: {error}");
    assert!(error.contains("brew install gmsh"), "got: {error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generate_progress_ui_shows_stage_and_cancel_flag() {
    let dir = temp_dir("progress-ui");
    let project = dir.join("project");
    let source = dir.join("source");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&source).unwrap();
    let step = write_file(&source.join("plate.step"), "ISO-10303-21;");
    let (runner, cancels) = HoldingRunner::new();
    let mut state =
        AppState::with_job_runner_and_gmsh(Box::new(runner), GmshConfig::without_gmsh());
    state.new_case_at(project.join("case.json"));
    state.request_generate_mesh(&step);
    assert!(state.is_generating_mesh());
    assert_eq!(
        state.generate_state().map(|task| task.stage()),
        Some("Starting Mesh generation…")
    );
    assert_eq!(cancels.lock().unwrap().len(), 1);

    let mut harness = ui_harness(state);
    harness.step();
    assert!(harness.query_by_label("Generating Mesh…").is_some());
    assert!(
        harness
            .query_by_label("Starting Mesh generation…")
            .is_some()
    );
    assert!(harness.query_by_label("Cancel Generate").is_some());
    harness.get_by_label("Cancel Generate").click();
    harness.step();
    assert!(harness.state().generate_state().unwrap().is_cancelling());
    harness.step();
    assert!(
        harness
            .query_all_by_label("Cancelling Mesh generation…")
            .next()
            .is_some()
    );
    assert_eq!(
        harness.state().generate_state().unwrap().stage(),
        "Cancelling Mesh generation…"
    );
    assert!(cancels.lock().unwrap()[0].load(Ordering::Acquire));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generate_button_is_disabled_without_project() {
    let mut state = inline_state(GmshConfig::without_gmsh());
    state.open_generate_dialog();
    assert!(last_error(&state).contains("open or create an Analysis Case"));
    let mut harness = ui_harness(state);
    harness.run();
    let generate = harness.get_by_label("Generate Mesh");
    assert!(generate.accesskit_node().is_disabled());
}

#[cfg(unix)]
#[test]
#[ignore = "requires a locally installed Gmsh CLI (>= 4.0); run explicitly"]
fn real_gmsh_generates_2d_3d_and_geo_meshes_with_physical_groups() {
    use rust_fem_gui::gmsh::probe_gmsh;

    probe_gmsh(&GmshConfig::from_env()).expect("real Gmsh CLI should be available for opt-in E2E");
    let root = repo_root();
    let dir = temp_dir("real-generate");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut state = inline_state(GmshConfig::from_env());
    state.new_case_at(project.join("case.json"));

    // 2D STEP with explicit global MeshSizeMax.
    state.set_generate_max_size_text("0.5");
    state.request_generate_mesh(root.join("prototype/gmsh_pipeline/fixtures/plate.step"));
    assert!(state.is_generating_mesh());
    state.poll_jobs();
    assert!(
        !state.is_generating_mesh(),
        "diagnostics: {:?}",
        state.diagnostics()
    );
    {
        let project_state = state.project().unwrap();
        let mesh = project_state.mesh().unwrap();
        assert_eq!(mesh.dim, 2);
        assert!(
            mesh.domain_cells()
                .iter()
                .all(|cell| cell.cell_type == CellType::Tri3),
            "CAD 2D generation should produce first-order Tri3 elements"
        );
        assert!(
            mesh.physical_groups
                .iter()
                .any(|group| group.name.as_deref() == Some("domain"))
        );
        assert!(mesh.physical_groups.iter().any(|group| {
            group
                .name
                .as_deref()
                .is_some_and(|name| name.starts_with("curve_"))
        }));
        assert_eq!(project_state.config().mesh_path, project.join("plate.msh"));
        assert!(project.join("plate.msh").is_file());
    }

    // 3D STEP with Gmsh auto size.
    state.set_generate_max_size_text("");
    state.request_generate_mesh(root.join("prototype/gmsh_pipeline/fixtures/box.step"));
    state.poll_jobs();
    assert!(
        !state.is_generating_mesh(),
        "diagnostics: {:?}",
        state.diagnostics()
    );
    {
        let project_state = state.project().unwrap();
        let mesh = project_state.mesh().unwrap();
        assert_eq!(mesh.dim, 3);
        assert!(
            mesh.domain_cells()
                .iter()
                .all(|cell| cell.cell_type == CellType::Tet4),
            "CAD 3D generation should produce first-order Tet4 elements"
        );
        assert!(
            mesh.physical_groups
                .iter()
                .any(|group| group.name.as_deref() == Some("domain"))
        );
        assert!(mesh.physical_groups.iter().any(|group| {
            group
                .name
                .as_deref()
                .is_some_and(|name| name.starts_with("surface_"))
        }));
        assert_eq!(project_state.config().mesh_path, project.join("box.msh"));
        assert!(project.join("box.msh").is_file());
    }

    // Native .geo passthrough preserves its own physical groups even when the
    // script sets MSH 4.1/binary/SaveAll=1; the adapter must override them.
    let mut geo_text =
        std::fs::read_to_string(root.join("tests/fixtures/lame_cylinder.geo")).unwrap();
    geo_text.push_str("\nMesh.SaveAll = 1;\nMesh.Binary = 1;\nMesh.MshFileVersion = 4.1;\n");
    let geo_input = dir.join("override_lame.geo");
    std::fs::write(&geo_input, geo_text).unwrap();
    state.request_generate_mesh(&geo_input);
    state.poll_jobs();
    assert!(
        !state.is_generating_mesh(),
        "diagnostics: {:?}",
        state.diagnostics()
    );
    assert_eq!(
        last_error(&state),
        "",
        "diagnostics: {:?}",
        state.diagnostics()
    );
    {
        let project_state = state.project().unwrap();
        let mesh = project_state.mesh().unwrap();
        assert_eq!(mesh.dim, 2);
        assert_eq!(mesh.nodes.len(), 9801);
        assert_eq!(mesh.domain_cells().len(), 9600);
        for name in ["inner", "outer", "y_axis", "x_axis", "domain"] {
            assert!(
                mesh.physical_groups
                    .iter()
                    .any(|group| group.name.as_deref() == Some(name)),
                "missing physical group '{name}'"
            );
        }
        assert_eq!(
            project_state.config().mesh_path,
            project.join("override_lame.msh")
        );
        assert!(project.join("override_lame.msh").is_file());
        let header = std::fs::read_to_string(project.join("override_lame.msh")).unwrap();
        assert!(
            header.starts_with("$MeshFormat\n2.2 0 8\n"),
            "not 2.2 ASCII"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
