use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem_gui::app::{AppState, DiagnosticPhase, DiagnosticSeverity, TreeSelection};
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
        "rust-fem-check-solve-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn inline_state() -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh())
}

fn deferred_state() -> (AppState, Arc<AtomicBool>, Arc<AtomicUsize>) {
    let defer = Arc::new(AtomicBool::new(false));
    let submitted = Arc::new(AtomicUsize::new(0));
    let state = AppState::with_job_runner_and_gmsh(
        Box::new(DeferredRunner {
            defer: Arc::clone(&defer),
            submitted: Arc::clone(&submitted),
        }),
        GmshConfig::without_gmsh(),
    );
    (state, defer, submitted)
}

struct DeferredRunner {
    defer: Arc<AtomicBool>,
    submitted: Arc<AtomicUsize>,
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
            self.submitted.fetch_add(1, Ordering::SeqCst);
            drop(job);
        } else {
            InlineJobRunner.submit(id, job, events, cancel);
        }
    }
}

fn write_case(dir: &Path, json: serde_json::Value) -> PathBuf {
    std::fs::write(dir.join("mesh.msh"), MESH_2D).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(&case_path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
    case_path
}

fn valid_case_json(output_files: bool) -> serde_json::Value {
    let mut json = serde_json::json!({
        "mesh_path": "mesh.msh",
        "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
        "dirichlet": [{ "group": "left", "components": [0, 1] }],
        "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
        "nodal_forces": [],
        "body_force": [0.0, 0.0, 0.0]
    });
    if output_files {
        json["output_vtu"] = serde_json::json!("should_not_exist.vtu");
        json["output_json"] = serde_json::json!("should_not_exist.json");
    }
    json
}

fn invalid_case_json() -> serde_json::Value {
    serde_json::json!({
        "mesh_path": "mesh.msh",
        "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
        "dirichlet": [{ "group": "left", "components": [] }],
        "surface_tractions": [{ "group": "domain", "traction": [0.0, -1000000.0, 0.0] }],
        "nodal_forces": [],
        "body_force": [0.0, 0.0, 0.0]
    })
}

fn underconstrained_case_json() -> serde_json::Value {
    serde_json::json!({
        "mesh_path": "mesh.msh",
        "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
        "dirichlet": [],
        "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
        "nodal_forces": [],
        "body_force": [0.0, 0.0, 0.0]
    })
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn open_case(tag: &str, state: &mut AppState, json: serde_json::Value) -> PathBuf {
    let dir = temp_dir(tag);
    let case_path = write_case(&dir, json);
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert!(state.project().is_some());
    dir
}

#[test]
fn check_model_reports_all_validation_issues_and_clicking_jumps_to_target() {
    let mut state = inline_state();
    let dir = open_case("check-invalid", &mut state, invalid_case_json());
    let mut harness = ui_harness(state);
    harness.run();

    let check = harness.get_by_label("Check Model");
    assert!(!check.accesskit_node().is_disabled());
    check.click();
    harness.run();
    // The Diagnostics Drawer stays collapsed until the user expands it.
    assert!(!harness.state().diagnostics_expanded());
    harness.get_by_label("Diagnostics Drawer").click();
    harness.run();

    assert!(harness.state().can_check_model());
    assert!(!harness.state().validation_issues().is_empty());
    assert_eq!(
        harness
            .state()
            .validation_issue_count(TreeSelection::Dirichlet(0)),
        1
    );
    assert_eq!(
        harness
            .state()
            .validation_issue_count(TreeSelection::SurfaceTraction(0)),
        1
    );
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_none()
    );

    let validate_diagnostics: Vec<_> = harness
        .state()
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.phase == DiagnosticPhase::Validate)
        .collect();
    assert!(validate_diagnostics.iter().any(|diagnostic| {
        diagnostic.code.as_deref() == Some("DIRICHLET_COMPONENTS_EMPTY")
            && diagnostic.severity == DiagnosticSeverity::Error
            && diagnostic.target.is_some()
    }));
    assert!(validate_diagnostics.iter().any(|diagnostic| {
        diagnostic.code.as_deref() == Some("SURFACE_TRACTION_GROUP_INVALID_DIMENSION")
    }));
    assert!(
        harness
            .query_all_by_label_contains("DIRICHLET_COMPONENTS_EMPTY")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("validation issue(s)")
            .count()
            >= 2
    );
    assert!(
        harness
            .query_all_by_label_contains("Validation: 2 issue(s)")
            .next()
            .is_some()
    );

    // First issue is focused automatically; clicking another diagnostic jumps to it.
    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(0));
    let diagnostics = harness.state().diagnostics().to_vec();
    let traction_diag_index = diagnostics
        .iter()
        .position(|diagnostic| {
            diagnostic.code.as_deref() == Some("SURFACE_TRACTION_GROUP_INVALID_DIMENSION")
        })
        .unwrap();
    assert!(harness.state_mut().focus_diagnostic(traction_diag_index));
    harness.run();
    let domain_index = harness
        .state()
        .project()
        .unwrap()
        .mesh()
        .unwrap()
        .physical_groups
        .iter()
        .position(|group| group.name.as_deref() == Some("domain"))
        .unwrap();
    assert_eq!(
        harness.state().selection(),
        TreeSelection::PhysicalGroup(domain_index)
    );
    let dirichlet_diag_index = diagnostics
        .iter()
        .position(|diagnostic| diagnostic.code.as_deref() == Some("DIRICHLET_COMPONENTS_EMPTY"))
        .unwrap();
    assert!(harness.state_mut().focus_diagnostic(dirichlet_diag_index));
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(0));
    harness
        .query_all_by_label_contains("DIRICHLET_COMPONENTS_EMPTY")
        .next()
        .unwrap()
        .click();
    harness.run();
    // Clicking a diagnostic row jumps to its associated tree entity.
    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn check_model_valid_and_solve_success_store_result_without_writing_files() {
    let mut state = inline_state();
    let dir = open_case("solve-valid", &mut state, valid_case_json(true));
    assert!(!dir.join("should_not_exist.vtu").exists());
    assert!(!dir.join("should_not_exist.json").exists());

    let mut harness = ui_harness(state);
    harness.run();
    let check = harness.get_by_label("Check Model");
    check.click();
    harness.run();
    assert_eq!(harness.state().validation_report(), Some(&[][..]));
    assert!(harness.state().can_solve());
    assert!(
        harness
            .query_all_by_label_contains("Check passed")
            .next()
            .is_some()
    );
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_none()
    );

    harness.get_by_label("Workflow step Solve").click();
    harness.run();
    let solve = harness.get_by_label("Solve");
    assert!(!solve.accesskit_node().is_disabled());
    solve.click();
    harness.run();
    harness.run();

    assert!(!harness.state().is_solving());
    let result = harness
        .state()
        .project()
        .unwrap()
        .analysis_result()
        .expect("inline Solve should store an in-memory result");
    assert_eq!(result.report.n_nodes, 4);
    assert_eq!(result.report.n_elements, 1);
    assert!(result.report.max_displacement_norm > 0.0);
    assert!(
        harness
            .query_all_by_label_contains("Analysis Result ready")
            .next()
            .is_some()
    );
    assert!(!dir.join("should_not_exist.vtu").exists());
    assert!(!dir.join("should_not_exist.json").exists());
    assert!(!harness.state().is_dirty());
    let validation = harness.state().validation_report().unwrap();
    assert!(validation.is_empty());

    // Reopening the case must not restore an Analysis Result.
    let case_path = dir.join("case.json");
    harness.state_mut().open_case_at(&case_path);
    harness.state_mut().poll_jobs();
    harness.run();
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_none()
    );
    assert!(!harness.state().project().unwrap().result_stale());
    assert!(
        harness
            .query_all_by_label_contains("No Analysis Result")
            .next()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn solve_blocks_on_validation_errors_without_submitting_a_job() {
    let (mut state, defer, submitted) = deferred_state();
    let dir = open_case("solve-invalid", &mut state, invalid_case_json());
    defer.store(true, Ordering::SeqCst);
    let mut harness = ui_harness(state);
    harness.run();

    harness.get_by_label("Workflow step Solve").click();
    harness.run();
    harness.get_by_label("Solve").click();
    harness.run();

    assert_eq!(submitted.load(Ordering::SeqCst), 0);
    assert!(!harness.state().is_solving());
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_none()
    );
    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(0));
    assert!(
        harness
            .state()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.phase == DiagnosticPhase::Validate)
    );
    assert!(
        !harness
            .state()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.phase == DiagnosticPhase::Solve)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn solve_failure_preserves_inputs_clears_result_and_emits_solve_diagnostic() {
    let mut state = inline_state();
    let dir = open_case(
        "solve-underconstrained",
        &mut state,
        underconstrained_case_json(),
    );
    let mut harness = ui_harness(state);
    harness.run();

    // Static validation passes; the solver fails on missing constraints.
    harness.get_by_label("Workflow step Solve").click();
    harness.run();
    harness.get_by_label("Solve").click();
    harness.run();
    harness.run();

    assert!(!harness.state().is_solving());
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_none()
    );
    assert!(!harness.state().project().unwrap().result_stale());
    let input = &harness.state().project().unwrap().config();
    assert_eq!(input.mesh_path, dir.join("mesh.msh"));
    assert!(input.dirichlet.is_empty());
    assert_eq!(input.surface_tractions.len(), 1);
    assert!(harness.state().diagnostics().iter().any(|diagnostic| {
        diagnostic.phase == DiagnosticPhase::Solve
            && diagnostic.severity == DiagnosticSeverity::Error
            && diagnostic.code.as_deref() == Some("SOLVE_MISSING_CONSTRAINT")
            && diagnostic.message.contains("—")
    }));
    harness.get_by_label("Diagnostics Drawer").click();
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("SOLVE_MISSING_CONSTRAINT")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("No Analysis Result")
            .next()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn model_change_after_solve_clears_result_and_shows_stale_status() {
    let mut state = inline_state();
    let dir = open_case("stale", &mut state, valid_case_json(false));
    let mut harness = ui_harness(state);
    harness.run();

    harness.get_by_label("Workflow step Solve").click();
    harness.run();
    harness.get_by_label("Solve").click();
    harness.run();
    harness.run();
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_some()
    );

    // Material edit is a model change: clear result, mark stale, keep inputs.
    harness.state_mut().set_youngs_modulus_text("210000000000");
    harness.run();
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_none()
    );
    assert!(harness.state().project().unwrap().result_stale());
    assert!(harness.state().is_dirty());
    assert!(harness.state().validation_report().is_none());
    assert!(
        harness
            .query_all_by_label_contains("Model changed — re-run Solve")
            .next()
            .is_some()
    );

    // Solve again, then edit a load and verify stale is set again.
    harness.get_by_label("Workflow step Solve").click();
    harness.run();
    harness.get_by_label("Solve").click();
    harness.run();
    harness.run();
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_some()
    );
    assert!(!harness.state().project().unwrap().result_stale());
    harness.state_mut().set_dirichlet_value_text(0, "0.001");
    harness.run();
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_none()
    );
    assert!(harness.state().project().unwrap().result_stale());
    assert!(
        harness
            .query_all_by_label_contains("Model changed — re-run Solve")
            .next()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn solving_ui_shows_progress_and_disables_model_editing() {
    let (mut state, defer, submitted) = deferred_state();
    let dir = open_case("solve-pending", &mut state, valid_case_json(false));
    defer.store(true, Ordering::SeqCst);
    let mut harness = ui_harness(state);
    harness.run();

    harness.get_by_label("Workflow step Solve").click();
    harness.run();
    harness.get_by_label("Solve").click();
    harness.step();
    harness.step();
    assert_eq!(submitted.load(Ordering::SeqCst), 1);
    assert!(harness.state().is_solving());
    assert_eq!(
        harness.state().solve_stage(),
        Some("Solving linear system…")
    );
    assert!(harness.query_all_by_label("Solving…").next().is_some());
    assert!(
        harness
            .query_all_by_label_contains("Solving linear system…")
            .next()
            .is_some()
    );
    for label in ["Check Model", "Solve", "Save"] {
        let node = harness.get_by_label(label);
        assert!(
            node.accesskit_node().is_disabled(),
            "{label} should be disabled while Solving"
        );
    }
    // Step navigation stays free while Solving and mesh actions remain disabled.
    harness.get_by_label("Workflow step Mesh").click();
    harness.step();
    assert_eq!(
        harness.state().workflow_step(),
        rust_fem_gui::workflow::WorkflowStep::Mesh
    );
    for label in ["Import Mesh", "Generate Mesh"] {
        let node = harness.get_by_label(label);
        assert!(
            node.accesskit_node().is_disabled(),
            "{label} should be disabled while Solving"
        );
    }
    harness.get_by_label("Workflow step Solve").click();
    harness.step();
    assert!(harness.query_by_label("Cancel Solve").is_none());
    assert!(
        harness
            .query_by_label("+ Dirichlet")
            .unwrap()
            .accesskit_node()
            .is_disabled()
    );

    // Direct AppState commands are guarded as well.
    let mesh_path = harness
        .state()
        .project()
        .unwrap()
        .config()
        .mesh_path
        .clone();
    assert!(harness.state_mut().add_dirichlet().is_none());
    harness.state_mut().set_youngs_modulus_text("1");
    assert_ne!(
        harness
            .state()
            .project()
            .unwrap()
            .config()
            .material
            .youngs_modulus,
        1.0
    );
    assert_eq!(
        harness.state().project().unwrap().config().mesh_path,
        mesh_path
    );

    // Inspector fields are disabled while solving.
    harness.state_mut().select(TreeSelection::Material);
    harness.step();
    let e_field = harness.get_by_label("Young's modulus (Pa)");
    assert!(e_field.accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gmsh_failure_diagnostic_is_tagged_with_gmsh_phase_and_code() {
    let dir = temp_dir("gmsh-phase");
    let source = dir.join("version4.msh");
    std::fs::write(&source, "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n").unwrap();
    let mut state =
        AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh());
    let case_path = write_case(&dir, valid_case_json(false));
    state.open_case_at(&case_path);
    state.poll_jobs();
    state.request_import_mesh(&source);
    state.poll_jobs();
    assert!(state.diagnostics().iter().any(|diagnostic| {
        diagnostic.phase == DiagnosticPhase::Gmsh
            && diagnostic.code.as_deref() == Some("GMSH_NOT_FOUND")
            && diagnostic.severity == DiagnosticSeverity::Error
            && diagnostic.message.contains("brew install gmsh")
    }));
    let _ = std::fs::remove_dir_all(&dir);
}
