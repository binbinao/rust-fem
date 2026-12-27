use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rust_fem_gui::app::AppState;
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::{CustomJob, InlineJobRunner, JobEvent, JobRunner};
use rust_fem_gui::ui;

const MESH_2D: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
5
1 1 "left"
1 2 "right"
1 3 "bottom"
1 4 "top"
2 10 "domain"
$EndPhysicalNames
$Nodes
4
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 1.0 1.0 0.0
4 0.0 1.0 0.0
$EndNodes
$Elements
5
1 1 2 1 1 4 1
2 1 2 2 2 2 3
3 1 2 3 3 1 2
4 1 2 4 4 4 3
5 3 2 10 1 1 2 3 4
$EndElements
"#;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-perf-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn valid_case_json() -> serde_json::Value {
    serde_json::json!({
        "mesh_path": "mesh.msh",
        "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
        "dirichlet": [{ "group": "left", "components": [0, 1] }],
        "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
        "nodal_forces": [],
        "body_force": [0.0, 0.0, 0.0]
    })
}

fn write_case(dir: &Path, json: serde_json::Value) -> PathBuf {
    std::fs::write(dir.join("mesh.msh"), MESH_2D).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(&case_path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
    case_path
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

struct DeferredRunner {
    defer: Arc<AtomicBool>,
}

impl JobRunner for DeferredRunner {
    fn submit(
        &mut self,
        id: u64,
        job: CustomJob,
        events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    ) {
        if self.defer.load(Ordering::SeqCst) {
            drop(job);
        } else {
            InlineJobRunner.submit(id, job, events, cancel);
        }
    }
}

#[test]
fn open_case_displays_background_stage_text_and_prepares_before_apply() {
    let dir = temp_dir("open-stage");
    let case_path = write_case(&dir, valid_case_json());
    let defer = Arc::new(AtomicBool::new(true));
    let mut state = AppState::with_job_runner_and_gmsh(
        Box::new(DeferredRunner {
            defer: Arc::clone(&defer),
        }),
        GmshConfig::without_gmsh(),
    );
    state.open_case_at(&case_path);
    assert!(state.is_loading_mesh());
    assert_eq!(state.open_mesh_stage(), Some("Loading mesh…"));
    assert!(state.project().is_none());

    let mut harness = ui_harness(state);
    harness.step();
    harness.step();
    assert!(harness.state().is_loading_mesh());
    assert!(
        harness
            .query_all_by_label_contains("Loading Mesh…")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Loading mesh…")
            .next()
            .is_some()
    );

    // Finish the open job inline and verify the preparation stages were
    // emitted from the worker and that the prepared scene was installed.
    defer.store(false, Ordering::SeqCst);
    harness.state_mut().open_case_at(&case_path);
    assert!(harness.state().open_mesh_stage().is_some());
    harness.state_mut().poll_jobs();
    assert!(!harness.state().is_loading_mesh());
    assert_eq!(harness.state().open_mesh_stage(), None);
    assert_eq!(harness.state().mesh_dim(), Some(2));
    assert!(harness.state().viewport().has_scene());
    assert!(harness.state().diagnostics().iter().any(|diagnostic| {
        diagnostic
            .message
            .contains("Mesh load stage: Building picking index…")
    }));
    assert!(harness.state().diagnostics().iter().any(|diagnostic| {
        diagnostic
            .message
            .contains("Mesh load stage: Computing mesh metrics…")
    }));
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Domain elements: 1")
            .next()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_job_prepares_view_in_background_and_emits_stages() {
    let input_dir = temp_dir("import-input");
    std::fs::write(input_dir.join("mesh.msh"), MESH_2D).unwrap();
    let input = input_dir.join("mesh.msh");
    let project_dir = temp_dir("import-project");
    let case_path = project_dir.join("case.json");
    let mut state =
        AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh());
    state.new_case_at(&case_path);
    state.request_import_mesh(&input);
    state.poll_jobs();
    assert!(state.project().unwrap().mesh().is_some());
    assert!(!state.is_importing_mesh());
    assert!(state.viewport().has_scene());
    assert!(state.diagnostics().iter().any(|diagnostic| {
        diagnostic
            .message
            .contains("Mesh import stage: Building picking index…")
    }));
    assert!(state.diagnostics().iter().any(|diagnostic| {
        diagnostic
            .message
            .contains("Mesh import stage: Computing mesh metrics…")
    }));
    let _ = std::fs::remove_dir_all(&input_dir);
    let _ = std::fs::remove_dir_all(&project_dir);
}

#[test]
fn solve_emits_background_result_cache_stage_and_results_remain_cached() {
    let dir = temp_dir("solve-cache");
    let case_path = write_case(&dir, valid_case_json());
    let mut state =
        AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh());
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert!(state.solve());
    state.poll_jobs();
    assert!(!state.is_solving());
    assert!(state.has_displayable_result());
    assert!(state.diagnostics().iter().any(|diagnostic| {
        diagnostic
            .message
            .contains("Solve stage: Preparing result cache…")
    }));
    for field in [
        rust_fem_gui::results::ResultField::DisplacementMagnitude,
        rust_fem_gui::results::ResultField::Ux,
        rust_fem_gui::results::ResultField::Uy,
        rust_fem_gui::results::ResultField::NodalVonMises,
    ] {
        assert!(state.set_result_field(field));
        assert!(state.active_color_range().is_some());
        assert!(state.result_extrema().is_some());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
