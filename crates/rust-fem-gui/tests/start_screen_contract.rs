use std::path::{Path, PathBuf};

use rust_fem_gui::recent::{
    MAX_RECENT_CASES, RecentStore, normalize_recent_paths, recent_path_for_home, record_recent_path,
};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-start-screen-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_case_file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, "{}").unwrap();
    path
}

#[test]
fn recent_store_persists_dedupes_caps_prunes_and_clears() {
    assert_eq!(
        recent_path_for_home(Path::new("/Users/example")),
        PathBuf::from("/Users/example/Library/Application Support/rust-fem Pre-Post/recent.json")
    );
    assert_eq!(MAX_RECENT_CASES, 8);

    let dir = temp_dir("store");
    let cases_dir = dir.join("cases");
    std::fs::create_dir_all(&cases_dir).unwrap();
    let cases: Vec<PathBuf> = (0..10)
        .map(|index| write_case_file(&cases_dir, &format!("case_{index}.json")))
        .collect();

    let store = RecentStore::new(dir.join("recent.json"));
    let mut recent = Vec::new();
    for case in &cases {
        store.record(&mut recent, case).unwrap();
    }
    assert_eq!(recent.len(), MAX_RECENT_CASES);
    assert_eq!(recent, cases[2..].iter().rev().cloned().collect::<Vec<_>>());

    // Re-recording moves an existing path to the front without duplicating it.
    store.record(&mut recent, &cases[5]).unwrap();
    assert_eq!(recent.len(), MAX_RECENT_CASES);
    assert_eq!(recent[0], cases[5]);
    assert_eq!(recent.iter().filter(|path| *path == &cases[5]).count(), 1);

    // Persisted order survives reload.
    assert_eq!(store.load(), recent);

    // Missing paths are pruned on load and written back.
    std::fs::remove_file(&cases[6]).unwrap();
    std::fs::remove_file(&cases[9]).unwrap();
    let pruned = store.load_and_prune();
    assert!(!pruned.contains(&cases[6]));
    assert!(!pruned.contains(&cases[9]));
    assert_eq!(pruned.len(), MAX_RECENT_CASES - 2);
    let persisted = store.load();
    assert_eq!(persisted, pruned);
    let raw = std::fs::read_to_string(store.path()).unwrap();
    assert!(!raw.contains("case_6.json"));
    assert!(!raw.contains("case_9.json"));

    // Normalization dedupes and truncates arbitrary input.
    let normalized =
        normalize_recent_paths(vec![cases[0].clone(), cases[1].clone(), cases[0].clone()]);
    assert_eq!(normalized, vec![cases[0].clone(), cases[1].clone()]);
    let mut recorded = Vec::new();
    record_recent_path(&mut recorded, &cases[2]);
    record_recent_path(&mut recorded, &cases[2]);
    assert_eq!(recorded, vec![cases[2].clone()]);

    // Clear persists an empty list.
    store.clear().unwrap();
    assert!(store.load().is_empty());
    assert_eq!(std::fs::read_to_string(store.path()).unwrap().trim(), "[]");

    // Malformed files fall back to empty.
    std::fs::write(store.path(), "{ not json").unwrap();
    assert!(store.load().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

use rust_fem_gui::examples::{
    BUNDLED_EXAMPLES, BundledExamples, copy_example_tree, default_examples_root,
    examples_destination_root_for_home, packaged_examples_root_for_exe,
};

#[test]
fn bundled_examples_resolve_packaged_resources_and_dev_fallback() {
    let names: Vec<&str> = BUNDLED_EXAMPLES
        .iter()
        .map(|example| example.name)
        .collect();
    assert_eq!(names, vec!["cantilever_q4", "stp_plate_2d", "stp_box_3d"]);

    // Dev fallback resolves the repository examples directory.
    let dev_root = default_examples_root();
    let examples = BundledExamples::new(&dev_root);
    for name in &names {
        let dir = examples
            .dir(name)
            .unwrap_or_else(|| panic!("expected bundled example '{name}' under {dev_root:?}"));
        assert!(dir.join("case.json").is_file());
    }
    assert!(examples.dir("not_an_example").is_none());

    // Packaged macOS layout: <App>.app/Contents/MacOS/<exe> -> Contents/Resources/examples.
    let dir = temp_dir("packaged");
    let app = dir.join("rust-fem Pre-Post.app");
    let macos = app.join("Contents/MacOS");
    let resources_examples = app.join("Contents/Resources/examples");
    std::fs::create_dir_all(&macos).unwrap();
    for name in &names {
        std::fs::create_dir_all(resources_examples.join(name)).unwrap();
        std::fs::write(resources_examples.join(name).join("case.json"), "{}").unwrap();
    }
    let exe = macos.join("rust-fem-gui");
    assert_eq!(
        packaged_examples_root_for_exe(&exe),
        Some(resources_examples.clone())
    );
    let packaged = BundledExamples::new(packaged_examples_root_for_exe(&exe).unwrap());
    assert!(packaged.dir("cantilever_q4").is_some());
    assert_eq!(
        packaged_examples_root_for_exe(Path::new("/tmp/no-resources/MacOS/app")),
        None
    );

    assert_eq!(
        examples_destination_root_for_home(Path::new("/Users/example")),
        PathBuf::from("/Users/example/Documents/rust-fem/examples")
    );

    // Copying an example tree copies every file recursively and overwrites a
    // stale destination without touching the source tree.
    let source = dir.join("source_example");
    std::fs::create_dir_all(source.join("nested")).unwrap();
    std::fs::write(source.join("case.json"), "source-case").unwrap();
    std::fs::write(source.join("nested/data.msh"), "source-mesh").unwrap();
    let destination = dir.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    std::fs::write(destination.join("stale.txt"), "stale").unwrap();
    copy_example_tree(&source, &destination).unwrap();
    assert!(!destination.join("stale.txt").exists());
    assert_eq!(
        std::fs::read_to_string(destination.join("case.json")).unwrap(),
        "source-case"
    );
    assert_eq!(
        std::fs::read_to_string(destination.join("nested/data.msh")).unwrap(),
        "source-mesh"
    );
    assert_eq!(
        std::fs::read_to_string(source.join("case.json")).unwrap(),
        "source-case"
    );
    assert!(source.join("nested/data.msh").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

use rust_fem_gui::app::{
    AppState, DiagnosticPhase, DiagnosticSeverity, ExampleConflictDecision, StartInputKind,
    TreeSelection,
};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::InlineJobRunner;
use rust_fem_gui::workflow::WorkflowStep;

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

fn write_valid_case(dir: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("mesh.msh"), SIMPLE_2D_MSH).unwrap();
    let case_path = dir.join(name);
    std::fs::write(
        &case_path,
        r#"{
  "mesh_path": "mesh.msh",
  "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
  "dirichlet": [{ "group": "bottom", "components": [0, 1] }],
  "surface_tractions": [],
  "nodal_forces": [],
  "body_force": [0.0, 0.0, 0.0]
}"#,
    )
    .unwrap();
    case_path
}

fn example_source_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("examples")
}

fn state_with_seams(
    dir: &Path,
    gmsh_config: GmshConfig,
    source_root: &Path,
    destination_root: &Path,
) -> AppState {
    AppState::with_job_runner_and_gmsh_and_preferences_path(
        Box::new(InlineJobRunner),
        gmsh_config,
        dir.join("preferences.json"),
    )
    .with_recent_store_path(dir.join("recent.json"))
    .with_examples_paths(source_root, destination_root)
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

#[test]
fn app_state_prunes_persists_and_opens_recent_cases() {
    let dir = temp_dir("app-recent");
    let cases_dir = dir.join("cases");
    let first = write_valid_case(&cases_dir.join("first"), "case.json");
    let second = write_valid_case(&cases_dir.join("second"), "case.json");
    let missing = cases_dir.join("missing/case.json");
    let recent_path = dir.join("recent.json");
    let raw = serde_json::to_vec_pretty(&vec![
        second.to_string_lossy().into_owned(),
        missing.to_string_lossy().into_owned(),
        first.to_string_lossy().into_owned(),
        second.to_string_lossy().into_owned(),
    ])
    .unwrap();
    std::fs::write(&recent_path, raw).unwrap();

    let mut state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &example_source_root(),
        &dir.join("dest"),
    );
    assert_eq!(state.recent_cases(), &[second.clone(), first.clone()]);
    let persisted: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(&recent_path).unwrap()).unwrap();
    assert_eq!(
        persisted,
        vec![
            second.to_string_lossy().into_owned(),
            first.to_string_lossy().into_owned()
        ]
    );

    // Opening a recent case loads it and moves it to the front of the list.
    assert!(state.open_recent_case_at(1));
    state.poll_jobs();
    assert_eq!(state.project().unwrap().case_path(), first.as_path());
    assert_eq!(state.recent_cases()[0], first);
    assert_eq!(state.recent_cases().len(), 2);

    // Clearing persists an empty list.
    state.clear_recent_cases();
    assert!(state.recent_cases().is_empty());
    assert!(
        rust_fem_gui::recent::RecentStore::new(&recent_path)
            .load()
            .is_empty()
    );

    // A case that disappears after startup is pruned when clicked.
    let third = write_valid_case(&cases_dir.join("third"), "case.json");
    state.record_recent_case(&third);
    std::fs::remove_file(&third).unwrap();
    assert!(!state.open_recent_case_at(0));
    assert!(state.recent_cases().is_empty());
    assert!(state.project().is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_example_copies_to_user_directory_and_handles_conflicts() {
    let dir = temp_dir("app-example");
    let source_root = example_source_root();
    let destination_root = dir.join("examples");
    let source_case = source_root.join("cantilever_q4/case.json");
    let source_bytes = std::fs::read(&source_case).unwrap();

    let mut state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &source_root,
        &destination_root,
    );
    assert!(state.request_open_example("cantilever_q4"));
    state.poll_jobs();
    let destination = destination_root.join("cantilever_q4");
    let case_path = destination.join("case.json");
    assert_eq!(state.project().unwrap().case_path(), case_path);
    assert!(state.project().unwrap().mesh().is_some());
    assert!(destination.join("mesh.msh").is_file());
    assert_eq!(std::fs::read(&source_case).unwrap(), source_bytes);
    assert_eq!(state.recent_cases()[0], case_path);

    // Missing bundled example reports an error and opens nothing new.
    let mut missing_state = state_with_seams(
        &dir.join("missing"),
        GmshConfig::without_gmsh(),
        &dir.join("empty-source"),
        &destination_root,
    );
    assert!(!missing_state.request_open_example("not_an_example"));
    assert!(missing_state.project().is_none());

    // Modify the copied destination to distinguish Open existing from Copy fresh.
    let mut modified: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&case_path).unwrap()).unwrap();
    modified["material"]["youngs_modulus"] = serde_json::json!(123.0);
    std::fs::write(&case_path, serde_json::to_string_pretty(&modified).unwrap()).unwrap();
    std::fs::write(destination.join("stale.txt"), "stale").unwrap();

    let mut conflict_state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &source_root,
        &destination_root,
    );
    assert!(conflict_state.request_open_example("cantilever_q4"));
    let conflict = conflict_state
        .example_conflict()
        .expect("existing destination should raise a conflict");
    assert_eq!(conflict.name, "cantilever_q4");
    assert_eq!(conflict.destination, destination);

    // Cancel opens nothing and leaves the destination untouched.
    conflict_state.resolve_example_conflict(ExampleConflictDecision::Cancel);
    assert!(conflict_state.example_conflict().is_none());
    assert!(conflict_state.project().is_none());
    assert_eq!(
        std::fs::read(&case_path).unwrap(),
        serde_json::to_vec_pretty(&modified).unwrap()
    );

    // Open existing loads the user-modified copy.
    let mut open_existing = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &source_root,
        &destination_root,
    );
    assert!(open_existing.request_open_example("cantilever_q4"));
    open_existing.resolve_example_conflict(ExampleConflictDecision::OpenExisting);
    open_existing.poll_jobs();
    assert_eq!(open_existing.project().unwrap().case_path(), case_path);
    assert_eq!(open_existing.material_editor().youngs_modulus_text(), "123");
    assert!(destination.join("stale.txt").is_file());

    // Copy fresh replaces the destination with the bundled example.
    let mut copy_fresh = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &source_root,
        &destination_root,
    );
    assert!(copy_fresh.request_open_example("cantilever_q4"));
    copy_fresh.resolve_example_conflict(ExampleConflictDecision::CopyFresh);
    copy_fresh.poll_jobs();
    assert_eq!(copy_fresh.project().unwrap().case_path(), case_path);
    assert_eq!(
        copy_fresh.material_editor().youngs_modulus_text(),
        "200000000000"
    );
    assert!(!destination.join("stale.txt").exists());
    assert_eq!(std::fs::read(&source_case).unwrap(), source_bytes);

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn start_from_cad_mesh_validates_inputs_before_closing_modal_or_creating_case() {
    let dir = temp_dir("start-input-validation");
    let step = dir.join("plate.stp");
    std::fs::write(&step, "ISO-10303-21;").unwrap();
    let invalid_input = dir.join("shape.igs");
    std::fs::write(&invalid_input, "iges").unwrap();
    let missing = dir.join("missing.step");
    let case_path = dir.join("bad/case.json");

    let mut state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &example_source_root(),
        &dir.join("dest"),
    );
    state.open_start_cad_mesh_dialog();
    state.set_start_cad_mesh_case_path_text(case_path.to_string_lossy());
    state.set_start_cad_mesh_input_path_text(step.to_string_lossy());
    state.set_start_cad_mesh_size_text("not-a-number");
    assert!(!state.confirm_start_cad_mesh());
    assert!(state.start_cad_mesh_dialog_open());
    assert!(state.project().is_none());
    assert!(state.start_cad_mesh_error().is_some());
    assert!(state.diagnostics().iter().any(|diagnostic| {
        diagnostic.severity == DiagnosticSeverity::Error
            && diagnostic.phase == DiagnosticPhase::Gmsh
            && diagnostic.code.as_deref() == Some("GMSH_INVALID_PARAMETER")
    }));

    state.set_start_cad_mesh_size_text("0");
    assert!(!state.confirm_start_cad_mesh());
    assert!(state.start_cad_mesh_dialog_open());
    assert!(state.project().is_none());
    let error = state.start_cad_mesh_error().expect("inline error");
    assert!(error.contains("最大单元尺寸"), "got: {error}");

    state.set_start_cad_mesh_size_text("");
    state.set_start_cad_mesh_input_path_text(missing.to_string_lossy());
    assert!(!state.confirm_start_cad_mesh());
    assert!(state.start_cad_mesh_dialog_open());
    assert!(state.project().is_none());
    let error = state.start_cad_mesh_error().expect("inline error");
    assert!(error.contains("不存在"), "got: {error}");
    assert!(state.diagnostics().iter().any(|diagnostic| {
        diagnostic.severity == DiagnosticSeverity::Error
            && diagnostic.phase == DiagnosticPhase::Gmsh
            && diagnostic.code.as_deref() == Some("GMSH_IO")
    }));

    state.set_start_cad_mesh_input_path_text(invalid_input.to_string_lossy());
    assert!(!state.confirm_start_cad_mesh());
    assert!(state.start_cad_mesh_dialog_open());
    assert!(state.project().is_none());
    assert!(state.start_cad_mesh_error().is_some());
    assert!(state.diagnostics().iter().any(|diagnostic| {
        diagnostic.severity == DiagnosticSeverity::Error
            && diagnostic.phase == DiagnosticPhase::Gmsh
            && diagnostic.code.as_deref() == Some("GMSH_UNSUPPORTED_GEOMETRY")
    }));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn start_from_cad_and_mesh_guide_case_input_and_step_selection() {
    // CAD input generates a Mesh and lands in Setup with Material selected.
    let dir = temp_dir("start-cad");
    let tools = dir.join("tools");
    let source = dir.join("source");
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::create_dir_all(&source).unwrap();
    let fixture = source.join("fixture.msh");
    std::fs::write(&fixture, SIMPLE_2D_MSH).unwrap();
    let fake = fake_gmsh_generating(&tools, &fixture);
    let step = source.join("plate.step");
    std::fs::write(&step, "ISO-10303-21;").unwrap();

    let mut state = state_with_seams(
        &dir,
        GmshConfig::with_program(fake),
        &example_source_root(),
        &dir.join("dest"),
    );
    state.open_start_cad_mesh_dialog();
    assert!(state.start_cad_mesh_dialog_open());
    let case_path = dir.join("cad_project/case.json");
    state.set_start_cad_mesh_case_path_text(case_path.to_string_lossy());
    state.set_start_cad_mesh_input_path_text(step.to_string_lossy());
    state.set_start_cad_mesh_size_text("0.25");
    assert_eq!(state.start_cad_mesh_input_kind(), Some(StartInputKind::Cad));
    assert!(state.confirm_start_cad_mesh());
    assert!(!state.start_cad_mesh_dialog_open());
    assert!(state.is_generating_mesh());
    state.poll_jobs();
    assert!(!state.is_generating_mesh());
    let project = state.project().unwrap();
    assert_eq!(project.case_path(), case_path);
    assert_eq!(project.mesh().unwrap().nodes.len(), 4);
    assert_eq!(state.workflow_step(), WorkflowStep::Setup);
    assert_eq!(state.selection(), TreeSelection::Material);
    assert!(
        state
            .diagnostics()
            .iter()
            .any(|d| d.message.contains("fake meshing"))
    );

    // .msh input imports the Mesh and stays on the Mesh step.
    let dir = temp_dir("start-msh");
    let msh_source = dir.join("source.msh");
    std::fs::write(&msh_source, SIMPLE_2D_MSH).unwrap();
    let mut state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &example_source_root(),
        &dir.join("dest"),
    );
    state.open_start_cad_mesh_dialog();
    let case_path = dir.join("mesh_project/case.json");
    state.set_start_cad_mesh_case_path_text(case_path.to_string_lossy());
    state.set_start_cad_mesh_input_path_text(msh_source.to_string_lossy());
    assert_eq!(
        state.start_cad_mesh_input_kind(),
        Some(StartInputKind::Mesh)
    );
    assert!(state.confirm_start_cad_mesh());
    assert!(state.is_importing_mesh());
    state.poll_jobs();
    assert!(!state.is_importing_mesh());
    let project = state.project().unwrap();
    assert_eq!(project.mesh().unwrap().nodes.len(), 4);
    assert_eq!(state.workflow_step(), WorkflowStep::Mesh);
    assert_eq!(state.selection(), TreeSelection::Mesh);

    // Missing required paths keep the modal open with an inline error.
    let dir = temp_dir("start-validation");
    let mut state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &example_source_root(),
        &dir.join("dest"),
    );
    state.open_start_cad_mesh_dialog();
    assert!(!state.confirm_start_cad_mesh());
    assert!(state.start_cad_mesh_dialog_open());
    assert!(state.start_cad_mesh_error().is_some());
    assert!(state.project().is_none());

    // Unsupported geometry keeps the modal open with an inline error and no
    // dirty empty project.
    let invalid_input = dir.join("shape.igs");
    std::fs::write(&invalid_input, "iges").unwrap();
    let case_path = dir.join("bad/case.json");
    state.set_start_cad_mesh_case_path_text(case_path.to_string_lossy());
    state.set_start_cad_mesh_input_path_text(invalid_input.to_string_lossy());
    assert!(!state.confirm_start_cad_mesh());
    assert!(state.start_cad_mesh_dialog_open());
    assert!(state.project().is_none());
    assert!(state.start_cad_mesh_error().is_some());
    let diagnostic = state
        .diagnostics()
        .iter()
        .rev()
        .find(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .expect("structured diagnostic");
    assert_eq!(diagnostic.phase, DiagnosticPhase::Gmsh);
    assert_eq!(
        diagnostic.code.as_deref(),
        Some("GMSH_UNSUPPORTED_GEOMETRY")
    );
    let _ = std::fs::remove_dir_all(&dir);

    // A Gmsh job failure also leaves the new empty project and structured diagnostic.
    let dir = temp_dir("start-failure");
    let step = dir.join("plate.stp");
    std::fs::write(&step, "ISO-10303-21;").unwrap();
    let mut state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &example_source_root(),
        &dir.join("dest"),
    );
    state.open_start_cad_mesh_dialog();
    let case_path = dir.join("fail/case.json");
    state.set_start_cad_mesh_case_path_text(case_path.to_string_lossy());
    state.set_start_cad_mesh_input_path_text(step.to_string_lossy());
    assert!(state.confirm_start_cad_mesh());
    state.poll_jobs();
    let project = state.project().expect("draft project remains open");
    assert!(project.mesh().is_none());
    assert_eq!(project.case_path(), case_path);
    assert_eq!(state.workflow_step(), WorkflowStep::Mesh);
    assert!(
        state
            .diagnostics()
            .iter()
            .any(
                |diagnostic| diagnostic.severity == DiagnosticSeverity::Error
                    && diagnostic.phase == DiagnosticPhase::Gmsh
                    && diagnostic.code.as_deref() == Some("GMSH_NOT_FOUND")
            )
    );
    let _ = std::fs::remove_dir_all(&dir);
}

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem_gui::ui;

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

#[test]
fn start_screen_exposes_actions_recent_cases_and_gmsh_status() {
    let dir = temp_dir("ui-start");
    let cases_dir = dir.join("cases");
    std::fs::create_dir_all(&cases_dir).unwrap();
    let cases: Vec<PathBuf> = (0..10)
        .map(|index| write_valid_case(&cases_dir.join(format!("case_{index}")), "case.json"))
        .collect();
    let missing = cases_dir.join("missing/case.json");
    let recent_path = dir.join("recent.json");
    let mut raw_paths: Vec<PathBuf> = cases.iter().rev().cloned().collect();
    raw_paths.push(missing.clone());
    std::fs::write(
        &recent_path,
        serde_json::to_vec_pretty(
            &raw_paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
        )
        .unwrap(),
    )
    .unwrap();

    let state = AppState::with_job_runner_and_gmsh_and_preferences_path(
        Box::new(InlineJobRunner),
        GmshConfig::without_gmsh(),
        dir.join("preferences.json"),
    )
    .with_recent_store_path(&recent_path)
    .with_examples_paths(example_source_root(), dir.join("dest"));
    let mut harness = ui_harness(state);
    harness.run();

    for label in [
        "Start Screen",
        "新建 Analysis Case",
        "打开 Analysis Case",
        "打开示例",
        "从 CAD / Mesh 开始…",
        "清除最近案例",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "expected Start Screen label '{label}'"
        );
    }
    assert!(
        harness
            .query_by_label_contains("Gmsh 外部前提: 未找到")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("brew install gmsh")
            .is_some()
    );
    assert!(harness.state().recent_cases().len() <= 8);
    assert_eq!(harness.state().recent_cases().len(), 8);
    for case in &cases[2..] {
        let label = case.to_string_lossy().into_owned();
        assert!(
            harness.query_by_label(&label).is_some(),
            "expected recent case label '{label}'"
        );
    }
    // Oldest two and the missing path are not shown.
    for case in &cases[..2] {
        assert!(
            harness
                .query_by_label(case.to_string_lossy().as_ref())
                .is_none()
        );
    }
    assert!(
        harness
            .query_by_label(missing.to_string_lossy().as_ref())
            .is_none()
    );

    harness.get_by_label("清除最近案例").click();
    harness.run();
    assert!(harness.state().recent_cases().is_empty());
    assert!(
        rust_fem_gui::recent::RecentStore::new(&recent_path)
            .load()
            .is_empty()
    );
    assert!(harness.query_by_label("暂无最近案例").is_some());
    let clear = harness.get_by_label("清除最近案例");
    assert!(clear.accesskit_node().is_disabled());

    // With a usable Gmsh executable the status is read-only ready.
    let tools = dir.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    let fake = tools.join("fake-gmsh");
    write_executable(&fake, "#!/bin/sh\necho 5.0.0-fake\n");
    let state = state_with_seams(
        &dir.join("ready"),
        GmshConfig::with_program(fake),
        &example_source_root(),
        &dir.join("dest-ready"),
    );
    let mut harness = ui_harness(state);
    harness.run();
    assert!(
        harness
            .query_by_label_contains("Gmsh 外部前提: 已就绪")
            .is_some()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_example_modal_copies_and_handles_conflict_in_ui() {
    let dir = temp_dir("ui-example");
    let source_root = example_source_root();
    let destination_root = dir.join("examples");
    let source_case = source_root.join("cantilever_q4/case.json");
    let source_bytes = std::fs::read(&source_case).unwrap();

    let state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &source_root,
        &destination_root,
    );
    let mut harness = ui_harness(state);
    harness.run();
    harness.get_by_label("打开示例").click();
    harness.run();
    for name in ["cantilever_q4", "stp_plate_2d", "stp_box_3d"] {
        assert!(
            harness.query_by_label(name).is_some(),
            "expected bundled example '{name}' in picker"
        );
    }
    harness.get_by_label("cantilever_q4").click();
    harness.run();
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().case_path(),
        destination_root.join("cantilever_q4/case.json")
    );
    assert!(harness.state().project().unwrap().mesh().is_some());
    assert_eq!(std::fs::read(&source_case).unwrap(), source_bytes);

    // Modify the copied case so Open existing and Copy fresh are distinguishable.
    let copied_case = destination_root.join("cantilever_q4/case.json");
    let mut modified: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&copied_case).unwrap()).unwrap();
    modified["material"]["youngs_modulus"] = serde_json::json!(123.0);
    std::fs::write(
        &copied_case,
        serde_json::to_string_pretty(&modified).unwrap(),
    )
    .unwrap();
    std::fs::write(destination_root.join("cantilever_q4/stale.txt"), "stale").unwrap();

    // Cancel leaves the Start Screen with no project.
    let state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &source_root,
        &destination_root,
    );
    let mut harness = ui_harness(state);
    harness.run();
    harness.get_by_label("打开示例").click();
    harness.run();
    harness.get_by_label("cantilever_q4").click();
    harness.run();
    for label in ["打开已有副本", "重新复制", "取消"] {
        assert!(
            harness.query_by_label(label).is_some(),
            "expected conflict action '{label}'"
        );
    }
    harness.get_by_label("取消").click();
    harness.run();
    assert!(harness.state().project().is_none());
    assert!(harness.state().example_conflict().is_none());

    // Open existing loads the user-modified copy and keeps its files.
    harness.get_by_label("打开示例").click();
    harness.run();
    harness.get_by_label("cantilever_q4").click();
    harness.run();
    harness.get_by_label("打开已有副本").click();
    harness.run();
    harness.run();
    assert_eq!(harness.state().project().unwrap().case_path(), copied_case);
    assert_eq!(
        harness.state().material_editor().youngs_modulus_text(),
        "123"
    );
    assert!(destination_root.join("cantilever_q4/stale.txt").is_file());

    // Copy fresh replaces the destination with the bundled example.
    let state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &source_root,
        &destination_root,
    );
    let mut harness = ui_harness(state);
    harness.run();
    harness.get_by_label("打开示例").click();
    harness.run();
    harness.get_by_label("cantilever_q4").click();
    harness.run();
    harness.get_by_label("重新复制").click();
    harness.run();
    harness.run();
    assert_eq!(harness.state().project().unwrap().case_path(), copied_case);
    assert_eq!(
        harness.state().material_editor().youngs_modulus_text(),
        "200000000000"
    );
    assert!(!destination_root.join("cantilever_q4/stale.txt").exists());
    assert_eq!(std::fs::read(&source_case).unwrap(), source_bytes);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn start_from_cad_mesh_modal_guides_inputs_and_lands_on_step() {
    let dir = temp_dir("ui-start-flow");
    let msh_input = dir.join("source.msh");
    std::fs::write(&msh_input, SIMPLE_2D_MSH).unwrap();
    let step_input = dir.join("plate.step");
    std::fs::write(&step_input, "ISO-10303-21;").unwrap();

    let state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &example_source_root(),
        &dir.join("dest"),
    );
    let mut harness = ui_harness(state);
    harness.run();
    harness.get_by_label("从 CAD / Mesh 开始…").click();
    harness.run();
    assert!(
        harness
            .query_by_label("新 Analysis Case 路径 (case.json)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("输入文件 (.stp/.step/.brep/.geo/.msh)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("MeshSizeMax (可选，留空自动)")
            .is_some()
    );

    // .msh input skips the MeshSizeMax field.
    harness
        .state_mut()
        .set_start_cad_mesh_case_path_text(dir.join("mesh_project/case.json").to_string_lossy());
    harness
        .state_mut()
        .set_start_cad_mesh_input_path_text(msh_input.to_string_lossy());
    harness.run();
    assert!(
        harness
            .query_by_label("MeshSizeMax (可选，留空自动)")
            .is_none()
    );
    assert!(
        harness
            .query_by_label("导入 .msh 时跳过 MeshSizeMax")
            .is_some()
    );
    harness.get_by_label("开始").click();
    harness.run();
    harness.run();
    assert!(harness.state().project().is_some());
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);
    assert_eq!(harness.state().selection(), TreeSelection::Mesh);
    assert_eq!(
        harness.state().project().unwrap().case_path(),
        dir.join("mesh_project/case.json")
    );

    // Reopen the modal from the File menu path: Start Screen is hidden while a
    // project is open, but the command still exposes the guided modal.
    harness.state_mut().open_start_cad_mesh_dialog();
    harness.run();
    harness
        .state_mut()
        .set_start_cad_mesh_input_path_text(step_input.to_string_lossy());
    harness.run();
    assert!(
        harness
            .query_by_label("MeshSizeMax (可选，留空自动)")
            .is_some()
    );
    harness.get_by_label("取消").click();
    harness.run();
    assert!(!harness.state().start_cad_mesh_dialog_open());

    // Missing Gmsh fails into a clean empty project with a structured diagnostic.
    let dir = temp_dir("ui-start-failure");
    let step = dir.join("plate.stp");
    std::fs::write(&step, "ISO-10303-21;").unwrap();
    let state = state_with_seams(
        &dir,
        GmshConfig::without_gmsh(),
        &example_source_root(),
        &dir.join("dest"),
    );
    let mut harness = ui_harness(state);
    harness.run();
    harness.get_by_label("从 CAD / Mesh 开始…").click();
    harness.run();
    harness
        .state_mut()
        .set_start_cad_mesh_case_path_text(dir.join("fail/case.json").to_string_lossy());
    harness
        .state_mut()
        .set_start_cad_mesh_input_path_text(step.to_string_lossy());
    harness.run();
    harness.get_by_label("开始").click();
    harness.run();
    harness.run();
    let project = harness.state().project().expect("clean empty project");
    assert!(project.mesh().is_none());
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);
    assert!(harness.state().diagnostics().iter().any(|diagnostic| {
        diagnostic.severity == DiagnosticSeverity::Error
            && diagnostic.phase == DiagnosticPhase::Gmsh
            && diagnostic.code.as_deref() == Some("GMSH_NOT_FOUND")
    }));
    let _ = std::fs::remove_dir_all(&dir);
}
