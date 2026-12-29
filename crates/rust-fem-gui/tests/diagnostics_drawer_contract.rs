use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rust_fem_gui::app::{AppState, DiagnosticFilter, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::{CustomJob, InlineJobRunner, JobEvent, JobRunner};
use rust_fem_gui::preferences::PreferencesStore;
use rust_fem_gui::ui;
use rust_fem_gui::workflow::{StepBlockerKind, WorkflowStep};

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
        "rust-fem-drawer-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn inline_state() -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh())
}

fn write_case(dir: &Path, json: serde_json::Value) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("mesh.msh"), MESH_2D).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(&case_path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
    case_path
}

/// Valid Material/Mesh with one Dirichlet validation error, one Warning from
/// the 2D body-force normalization, and Info diagnostics from opening and
/// checking the case.
fn mixed_case_json() -> serde_json::Value {
    serde_json::json!({
        "mesh_path": "mesh.msh",
        "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
        "dirichlet": [{ "group": "left", "components": [] }],
        "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
        "nodal_forces": [],
        "body_force": [0.0, 0.0, 1.0]
    })
}

fn mixed_state(tag: &str) -> (AppState, PathBuf) {
    let dir = temp_dir(tag);
    let case_path = write_case(&dir, mixed_case_json());
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert!(!state.check_model());
    (state, dir)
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

struct HeldJob {
    id: u64,
    job: CustomJob,
    events: Sender<JobEvent>,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone)]
struct HoldRunner {
    hold: Arc<AtomicBool>,
    pending: Arc<Mutex<Vec<HeldJob>>>,
}

struct HoldHandle {
    hold: Arc<AtomicBool>,
    pending: Arc<Mutex<Vec<HeldJob>>>,
}

impl HoldHandle {
    fn hold(&self, held: bool) {
        self.hold.store(held, Ordering::SeqCst);
    }

    fn release(&self) {
        self.hold.store(false, Ordering::SeqCst);
        let jobs: Vec<HeldJob> = self.pending.lock().unwrap().drain(..).collect();
        for job in jobs {
            InlineJobRunner.submit(job.id, job.job, job.events, job.cancel);
        }
    }
}

impl JobRunner for HoldRunner {
    fn submit(
        &mut self,
        id: u64,
        job: CustomJob,
        events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    ) {
        if self.hold.load(Ordering::SeqCst) {
            self.pending.lock().unwrap().push(HeldJob {
                id,
                job,
                events,
                cancel,
            });
        } else {
            InlineJobRunner.submit(id, job, events, cancel);
        }
    }
}

fn holding_state() -> (AppState, HoldHandle) {
    let hold = Arc::new(AtomicBool::new(false));
    let pending = Arc::new(Mutex::new(Vec::new()));
    let state = AppState::with_job_runner_and_gmsh(
        Box::new(HoldRunner {
            hold: Arc::clone(&hold),
            pending: Arc::clone(&pending),
        }),
        GmshConfig::without_gmsh(),
    );
    (state, HoldHandle { hold, pending })
}

fn expand_drawer_if_needed(harness: &mut Harness<'static, AppState>) {
    if !harness.state().diagnostics_expanded() {
        harness.get_by_label("Diagnostics Drawer").click();
        harness.run();
    }
    assert!(harness.state().diagnostics_expanded());
}

#[test]
fn diagnostics_drawer_defaults_collapsed_and_persists_expanded_state() {
    assert_eq!(ui::DIAGNOSTICS_DRAWER_COLLAPSED_HEIGHT, 32.0);
    let dir = temp_dir("prefs");
    let file = dir.join("preferences.json");
    let make_state = || {
        AppState::with_job_runner_and_gmsh_and_preferences_path(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
            &file,
        )
    };

    let mut harness = ui_harness(make_state());
    harness.run();
    assert!(!harness.state().diagnostics_expanded());
    assert!(harness.query_by_label("Diagnostics Drawer").is_some());
    for label in ["All", "Errors", "Warnings", "Info", "Clear"] {
        assert!(
            harness.query_by_label(label).is_none(),
            "'{label}' should not be visible while the drawer is collapsed"
        );
    }
    assert!(!PreferencesStore::new(&file).load().diagnostics_expanded);

    harness.get_by_label("Diagnostics Drawer").click();
    harness.run();
    assert!(harness.state().diagnostics_expanded());
    for label in ["All", "Errors", "Warnings", "Info", "Clear"] {
        assert!(
            harness.query_by_label(label).is_some(),
            "'{label}' should be visible while the drawer is expanded"
        );
    }
    assert!(PreferencesStore::new(&file).load().diagnostics_expanded);

    drop(harness);
    let mut reloaded = ui_harness(make_state());
    reloaded.run();
    assert!(reloaded.state().diagnostics_expanded());
    assert!(reloaded.query_by_label("All").is_some());

    reloaded.get_by_label("Diagnostics Drawer").click();
    reloaded.run();
    assert!(!reloaded.state().diagnostics_expanded());
    assert!(!PreferencesStore::new(&file).load().diagnostics_expanded);
    assert!(reloaded.query_by_label("All").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_drawer_filters_details_and_clear_preserve_blockers() {
    let (state, dir) = mixed_state("filter-clear");
    let validation_before = state.validation_issues().to_vec();
    assert!(!validation_before.is_empty());
    let blocker_before = state.context_blocker().expect("validation blocker");
    assert_eq!(blocker_before.kind, StepBlockerKind::ValidationFailed);

    let mut harness = ui_harness(state);
    harness.run();
    expand_drawer_if_needed(&mut harness);

    // Default filter shows all severities.
    assert!(
        harness
            .state()
            .diagnostics()
            .iter()
            .any(|d| { d.severity == rust_fem_gui::app::DiagnosticSeverity::Warning })
    );
    assert!(
        harness
            .query_by_label_contains("body force z component hidden")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("DIRICHLET_COMPONENTS_EMPTY")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("Opened Analysis Case")
            .is_some()
    );

    // Details are expandable and expose structured fields not on the main row.
    assert!(harness.query_by_label_contains("Phase:").is_none());
    harness
        .query_all_by_label("Details")
        .next()
        .expect("a Details disclosure per diagnostic")
        .click();
    harness.run();
    assert!(harness.query_by_label_contains("Phase:").is_some());

    harness.get_by_label("Errors").click();
    harness.run();
    assert_eq!(
        harness.state().diagnostic_filter(),
        DiagnosticFilter::Errors
    );
    assert!(
        harness
            .query_by_label_contains("DIRICHLET_COMPONENTS_EMPTY")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("body force z component hidden")
            .is_none()
    );
    assert!(
        harness
            .query_by_label_contains("Opened Analysis Case")
            .is_none()
    );

    harness.get_by_label("Warnings").click();
    harness.run();
    assert_eq!(
        harness.state().diagnostic_filter(),
        DiagnosticFilter::Warnings
    );
    assert!(
        harness
            .query_by_label_contains("body force z component hidden")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("DIRICHLET_COMPONENTS_EMPTY")
            .is_none()
    );
    assert!(
        harness
            .query_by_label_contains("Opened Analysis Case")
            .is_none()
    );

    harness.get_by_label("Info").click();
    harness.run();
    assert_eq!(harness.state().diagnostic_filter(), DiagnosticFilter::Info);
    assert!(
        harness
            .query_by_label_contains("Opened Analysis Case")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("DIRICHLET_COMPONENTS_EMPTY")
            .is_none()
    );
    assert!(
        harness
            .query_by_label_contains("body force z component hidden")
            .is_none()
    );

    harness.get_by_label("All").click();
    harness.run();
    assert_eq!(harness.state().diagnostic_filter(), DiagnosticFilter::All);
    assert!(
        harness
            .query_by_label_contains("body force z component hidden")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("DIRICHLET_COMPONENTS_EMPTY")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("Opened Analysis Case")
            .is_some()
    );

    // Clearing the visible diagnostics keeps validation and Step Blocker state.
    harness.get_by_label("Clear").click();
    harness.run();
    assert!(harness.state().diagnostics().is_empty());
    assert_eq!(
        harness.state().validation_issues(),
        validation_before.as_slice()
    );
    assert_eq!(harness.state().context_blocker(), Some(blocker_before));
    assert!(
        harness
            .query_by_label_contains("Check Model failed")
            .is_some()
    );
    assert!(harness.query_by_label("Fix Validation Issue").is_some());
    assert!(
        harness
            .query_by_label_contains("No diagnostics yet.")
            .is_some()
    );

    // The context banner still links to the active validation target.
    harness.state_mut().select(TreeSelection::Mesh);
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);
    harness.get_by_label("Fix Validation Issue").click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(0));
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_drawer_target_jump_focuses_outline_inspector_and_workflow_step() {
    let (state, dir) = mixed_state("target-jump");
    let mut harness = ui_harness(state);
    harness.run();
    expand_drawer_if_needed(&mut harness);

    // Move away so the jump must update the Workflow Step, selection and Inspector.
    harness.state_mut().select(TreeSelection::Mesh);
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);
    assert!(
        !harness
            .query_by_label("Boundary Condition (Dirichlet)")
            .is_some()
    );

    let jump = harness
        .query_all_by_label("Go to Target")
        .next()
        .expect("validation diagnostic exposes a target jump");
    jump.click();
    harness.run();

    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(0));
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    assert!(
        harness
            .query_by_label("Boundary Condition (Dirichlet)")
            .is_some(),
        "target jump should focus the Inspector item"
    );

    // The diagnostic summary row itself remains a target jump too.
    harness.state_mut().select(TreeSelection::Mesh);
    harness.run();
    harness
        .query_all_by_label_contains("DIRICHLET_COMPONENTS_EMPTY")
        .next()
        .expect("validation diagnostic row")
        .click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(0));
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn job_progress_and_cancel_controls_surface_near_actions_and_app_bar() {
    // Mesh generation progress + cancel near the Mesh action and in the App Bar.
    let dir = temp_dir("job-progress");
    let geometry = dir.join("plate.geo");
    std::fs::write(&geometry, "// fake geometry\n").unwrap();
    let (mut state, hold) = holding_state();
    state.new_case_at(dir.join("project").join("case.json"));
    hold.hold(true);
    state.request_generate_mesh(&geometry);
    assert!(state.is_generating_mesh());

    let mut harness = ui_harness(state);
    harness.step();
    harness.step();
    assert!(harness.query_by_label("Generating Mesh…").is_some());
    assert!(
        harness
            .query_by_label("Starting Mesh generation…")
            .is_some()
    );
    assert!(harness.query_by_label("Cancel Generate").is_some());
    assert!(
        harness
            .query_by_label("Mesh Generate: Starting Mesh generation…")
            .is_some(),
        "App Bar shows the running Mesh job stage"
    );
    // Primary chrome remains present while progress is shown.
    for label in ["Save", "Theme: Dark", "Workflow step Solve"] {
        assert!(
            harness.query_by_label(label).is_some(),
            "primary chrome label '{label}' should remain visible"
        );
    }
    harness.get_by_label("Cancel Generate").click();
    harness.step();
    harness.step();
    assert!(harness.state().mesh_task_state().unwrap().is_cancelling());
    hold.release();
    harness.run();
    assert!(!harness.state().is_generating_mesh());

    // Solve progress appears near the Solve action and in the App Bar.
    let solve_dir = temp_dir("job-progress-solve");
    let case_path = write_case(&solve_dir, valid_case_json());
    let (mut state, hold) = holding_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    state.select_workflow_step(WorkflowStep::Solve);
    hold.hold(true);
    assert!(state.solve());
    let mut harness = ui_harness(state);
    harness.step();
    harness.step();
    assert!(harness.query_all_by_label("Solving…").next().is_some());
    assert!(
        harness
            .query_all_by_label_contains("Solving linear system…")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_by_label("Solve: Solving linear system…")
            .is_some(),
        "App Bar shows the running Solve stage"
    );
    for label in ["Save", "Theme: Dark", "Workflow step Results"] {
        assert!(
            harness.query_by_label(label).is_some(),
            "primary chrome label '{label}' should remain visible"
        );
    }
    hold.release();
    harness.run();
    assert!(!harness.state().is_solving());
    assert!(harness.state().has_displayable_result());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&solve_dir);
}
