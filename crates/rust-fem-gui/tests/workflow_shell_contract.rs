use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem_gui::app::{AppState, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::{CustomJob, InlineJobRunner, JobEvent, JobRunner};
use rust_fem_gui::theme::ThemePreference;
use rust_fem_gui::ui;
use rust_fem_gui::workflow::{BlockerAction, StepBlockerKind, StepStatus, WorkflowStep};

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
        "rust-fem-workflow-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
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

fn open_valid_case(state: &mut AppState, tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    let case_path = write_case(&dir, valid_case_json());
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert!(state.project().is_some());
    dir
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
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

#[test]
fn workflow_steps_derive_status_and_blockers_from_existing_state() {
    let mut state = inline_state();
    assert_eq!(state.workflow_step(), WorkflowStep::Mesh);
    assert_eq!(state.step_status(WorkflowStep::Mesh), StepStatus::Pending);
    let blocker = state.context_blocker().expect("no-project blocker");
    assert_eq!(blocker.kind, StepBlockerKind::NoProject);
    assert_eq!(blocker.action, BlockerAction::OpenAnalysisCase);
    assert!(blocker.message.contains("Open or create an Analysis Case"));

    let draft_dir = temp_dir("draft");
    let draft_case = draft_dir.join("case.json");
    state.new_case_at(&draft_case);
    assert_eq!(state.workflow_step(), WorkflowStep::Mesh);
    assert_eq!(state.step_status(WorkflowStep::Mesh), StepStatus::Blocked);
    let blocker = state.step_blocker(WorkflowStep::Mesh).unwrap();
    assert_eq!(blocker.kind, StepBlockerKind::MeshMissing);
    assert_eq!(blocker.action, BlockerAction::GoToStep(WorkflowStep::Mesh));
    assert_eq!(state.step_status(WorkflowStep::Setup), StepStatus::Blocked);

    // Importing a Mesh into a draft auto-advances to Setup and leaves Material undefined.
    let source_dir = temp_dir("draft-source");
    let source = source_dir.join("grid.msh");
    std::fs::write(&source, MESH_2D).unwrap();
    state.request_import_mesh(&source);
    state.poll_jobs();
    assert!(state.project().unwrap().mesh().is_some());
    assert_eq!(state.workflow_step(), WorkflowStep::Setup);
    assert_eq!(state.selection(), TreeSelection::Mesh);
    assert_eq!(state.step_status(WorkflowStep::Mesh), StepStatus::Complete);
    let blocker = state.step_blocker(WorkflowStep::Setup).unwrap();
    assert_eq!(blocker.kind, StepBlockerKind::MaterialUndefined);
    assert_eq!(
        blocker.action,
        BlockerAction::FocusSelection(TreeSelection::Material)
    );
    assert_eq!(state.step_status(WorkflowStep::Solve), StepStatus::Blocked);

    // Opening a complete case lands in Setup with a valid Material.
    let dir = temp_dir("valid");
    let case_path = write_case(&dir, valid_case_json());
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert_eq!(state.workflow_step(), WorkflowStep::Setup);
    assert_eq!(state.selection(), TreeSelection::Material);
    assert_eq!(state.step_status(WorkflowStep::Mesh), StepStatus::Complete);
    assert_eq!(state.step_status(WorkflowStep::Setup), StepStatus::Complete);
    assert_eq!(state.step_status(WorkflowStep::Solve), StepStatus::Ready);
    let blocker = state.context_blocker().expect("missing result blocker");
    assert_eq!(blocker.kind, StepBlockerKind::ResultMissing);
    assert_eq!(blocker.action, BlockerAction::GoToStep(WorkflowStep::Solve));

    // Invalid Material input blocks Setup and outranks the missing Result.
    state.set_poisson_ratio_text("abc");
    assert_eq!(state.step_status(WorkflowStep::Setup), StepStatus::Blocked);
    let blocker = state.context_blocker().expect("material blocker");
    assert_eq!(blocker.kind, StepBlockerKind::MaterialInvalid);
    assert_eq!(
        blocker.action,
        BlockerAction::FocusSelection(TreeSelection::Material)
    );
    assert!(state.activate_blocker(&blocker));
    assert_eq!(state.workflow_step(), WorkflowStep::Setup);
    assert_eq!(state.selection(), TreeSelection::Material);
    state.set_poisson_ratio_text("0.3");
    assert_eq!(state.step_status(WorkflowStep::Setup), StepStatus::Complete);

    // Check Model failures block Solve and point at the first validation target.
    let invalid_dir = temp_dir("invalid");
    let invalid_case = write_case(&invalid_dir, invalid_case_json());
    let mut invalid = inline_state();
    invalid.open_case_at(&invalid_case);
    invalid.poll_jobs();
    assert!(!invalid.check_model());
    assert_eq!(
        invalid.step_status(WorkflowStep::Solve),
        StepStatus::Blocked
    );
    let blocker = invalid.step_blocker(WorkflowStep::Solve).unwrap();
    assert_eq!(blocker.kind, StepBlockerKind::ValidationFailed);
    assert_eq!(
        blocker.action,
        BlockerAction::FocusSelection(TreeSelection::Dirichlet(0))
    );
    assert!(blocker.message.contains("Check Model failed"));
    invalid.select_workflow_step(WorkflowStep::Mesh);
    assert!(invalid.activate_blocker(&blocker));
    assert_eq!(invalid.selection(), TreeSelection::Dirichlet(0));

    // Successful Solve auto-advances to Results; a later model edit makes Results stale.
    let mut solved = inline_state();
    let _solved_dir = open_valid_case(&mut solved, "solved");
    assert!(solved.solve());
    solved.poll_jobs();
    assert!(solved.has_displayable_result());
    assert_eq!(solved.workflow_step(), WorkflowStep::Results);
    assert_eq!(solved.selection(), TreeSelection::Results);
    assert_eq!(
        solved.step_status(WorkflowStep::Solve),
        StepStatus::Complete
    );
    assert_eq!(
        solved.step_status(WorkflowStep::Results),
        StepStatus::Complete
    );
    assert!(solved.context_blocker().is_none());
    solved.set_youngs_modulus_text("205000000000");
    assert_eq!(solved.step_status(WorkflowStep::Results), StepStatus::Stale);
    let blocker = solved.context_blocker().expect("stale blocker");
    assert_eq!(blocker.kind, StepBlockerKind::ResultStale);
    assert_eq!(blocker.action, BlockerAction::GoToStep(WorkflowStep::Solve));
    assert!(solved.activate_blocker(&blocker));
    assert_eq!(solved.workflow_step(), WorkflowStep::Solve);

    // Manual navigation is always allowed, even to blocked or non-ready steps.
    solved.select_workflow_step(WorkflowStep::Mesh);
    assert_eq!(solved.workflow_step(), WorkflowStep::Mesh);
    assert_eq!(solved.selection(), TreeSelection::Mesh);
    let _ = std::fs::remove_dir_all(&draft_dir);
    let _ = std::fs::remove_dir_all(&source_dir);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&invalid_dir);
    let _ = std::fs::remove_dir_all(&_solved_dir);
}

#[test]
fn app_bar_and_step_action_bar_expose_step_specific_actions() {
    let mut harness = ui_harness(inline_state());
    harness.run();

    for label in ["File", "Analysis", "Help"] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "expected menu label '{label}'"
        );
    }
    for label in ["Save", "Theme: Dark"] {
        assert!(
            harness.query_by_label(label).is_some(),
            "expected app bar label '{label}'"
        );
    }
    for step in WorkflowStep::ALL {
        assert!(
            harness
                .query_by_label(&format!("Workflow step {}", step.label()))
                .is_some(),
            "expected stepper button for {step:?}"
        );
    }
    // Secondary file actions live in File, not the top chrome.
    assert!(harness.query_by_label("New Analysis Case").is_none());
    assert!(harness.query_by_label("Save As").is_none());
    // Context banner exposes the disabled reason and action.
    assert!(
        harness
            .query_by_label_contains("Open or create an Analysis Case first")
            .is_some()
    );
    assert!(harness.query_by_label("Open Analysis Case").is_some());
    let generate = harness.get_by_label("Generate Mesh");
    assert!(generate.accesskit_node().is_disabled());
    let import = harness.get_by_label("Import Mesh");
    assert!(import.accesskit_node().is_disabled());
    assert!(harness.query_by_label("Check Model").is_none());
    assert!(harness.query_by_label("Solve").is_none());

    // Theme toggle cycles and persists through AppState.
    harness.get_by_label("Theme: Dark").click();
    harness.run();
    assert_eq!(harness.state().theme_preference(), ThemePreference::Light);
    assert!(harness.query_by_label("Theme: Light").is_some());

    let mut state = inline_state();
    let dir = open_valid_case(&mut state, "actions");
    let mut harness = ui_harness(state);
    harness.run();
    // Opening a case with a Mesh lands on Setup: only Check Model is in the action bar.
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    assert!(harness.query_by_label("Check Model").is_some());
    assert!(harness.query_by_label("Solve").is_none());
    assert!(harness.query_by_label("Generate Mesh").is_none());
    assert!(harness.query_by_label("Import Mesh").is_none());

    // Navigating to Solve exposes Solve primary + Check Model secondary.
    harness.get_by_label("Workflow step Solve").click();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Solve);
    let solve = harness.get_by_label("Solve");
    assert!(!solve.accesskit_node().is_disabled());
    assert!(harness.query_by_label("Check Model").is_some());
    assert!(harness.query_by_label("Generate Mesh").is_none());
    solve.click();
    harness.run();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Results);
    assert_eq!(harness.state().selection(), TreeSelection::Results);
    assert!(!harness.state().is_solving());
    // Results has no relocated primary action.
    for label in ["Solve", "Check Model", "Generate Mesh", "Import Mesh"] {
        assert!(
            harness.query_by_label(label).is_none(),
            "Results step should not expose '{label}'"
        );
    }

    // Manual navigation still works after auto-advance and unlocks Mesh actions.
    harness.get_by_label("Workflow step Mesh").click();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);
    assert_eq!(harness.state().selection(), TreeSelection::Mesh);
    assert!(harness.query_by_label("Generate Mesh").is_some());
    assert!(harness.query_by_label("Import Mesh").is_some());
    assert!(harness.query_by_label("Check Model").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn context_banner_action_resolves_missing_material_and_validation_errors() {
    // Draft project with an imported Mesh but undefined Material.
    let dir = temp_dir("banner-material");
    let project_dir = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let source = source_dir.join("grid.msh");
    std::fs::write(&source, MESH_2D).unwrap();
    let mut state = inline_state();
    state.new_case_at(project_dir.join("case.json"));
    state.request_import_mesh(&source);
    state.poll_jobs();
    assert_eq!(state.workflow_step(), WorkflowStep::Setup);
    let mut harness = ui_harness(state);
    harness.run();
    assert!(
        harness
            .query_by_label_contains("Define Material before Check Model / Solve")
            .is_some()
    );
    let check = harness.get_by_label("Check Model");
    assert!(check.accesskit_node().is_disabled());
    let edit_material = harness.get_by_label("Edit Material");
    edit_material.click();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    assert_eq!(harness.state().selection(), TreeSelection::Material);

    // Validation failure banner offers a direct action to the first issue.
    let invalid_dir = temp_dir("banner-invalid");
    let invalid_case = write_case(&invalid_dir, invalid_case_json());
    let mut invalid = inline_state();
    invalid.open_case_at(&invalid_case);
    invalid.poll_jobs();
    let mut harness = ui_harness(invalid);
    harness.run();
    harness.get_by_label("Check Model").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .step_blocker(WorkflowStep::Solve)
            .unwrap()
            .kind,
        StepBlockerKind::ValidationFailed
    );
    assert!(
        harness
            .query_by_label_contains("Check Model failed")
            .is_some()
    );
    harness.state_mut().select_workflow_step(WorkflowStep::Mesh);
    harness.run();
    harness.get_by_label("Fix Validation Issue").click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(0));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&invalid_dir);
}

#[test]
fn background_mesh_and_solve_progress_surfaces_near_step_actions_and_app_bar() {
    // Import progress is shown in the Mesh action bar and remains cancellable
    // after non-blocking navigation away from Mesh.
    let dir = temp_dir("progress");
    let project_dir = dir.join("project");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::create_dir_all(&source_dir).unwrap();
    let source = source_dir.join("grid.msh");
    std::fs::write(&source, MESH_2D).unwrap();
    let (mut state, hold) = holding_state();
    state.new_case_at(project_dir.join("case.json"));
    hold.hold(true);
    state.request_import_mesh(&source);
    assert!(state.is_importing_mesh());
    assert_eq!(state.step_status(WorkflowStep::Mesh), StepStatus::Running);
    assert_eq!(
        state.context_blocker().unwrap().kind,
        StepBlockerKind::MeshJobRunning
    );

    let mut harness = ui_harness(state);
    harness.step();
    harness.step();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);
    assert!(harness.query_by_label("Importing Mesh…").is_some());
    assert!(harness.query_by_label("Starting Mesh import…").is_some());
    assert!(harness.query_by_label("Cancel Import").is_some());
    assert!(harness.query_by_label("Mesh: Running").is_some());

    harness.get_by_label("Workflow step Setup").click();
    harness.step();
    harness.step();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    assert!(harness.query_by_label("Cancel Import").is_some());
    assert!(harness.query_by_label("Importing Mesh…").is_none());
    harness.get_by_label("Cancel Import").click();
    harness.step();
    harness.step();
    assert!(harness.state().import_state().unwrap().is_cancelling());
    hold.release();
    harness.run();
    assert!(!harness.state().is_importing_mesh());

    // Deferred Solve shows progress near Solve and in the App Bar, while manual
    // navigation during the job overrides auto-advance.
    let solve_dir = temp_dir("progress-solve");
    let case_path = write_case(&solve_dir, valid_case_json());
    let (mut state, hold) = holding_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    state.select_workflow_step(WorkflowStep::Solve);
    hold.hold(true);
    assert!(state.solve());
    assert!(state.is_solving());
    assert_eq!(state.step_status(WorkflowStep::Solve), StepStatus::Running);
    assert_eq!(
        state.context_blocker().unwrap().kind,
        StepBlockerKind::SolveRunning
    );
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
            .is_some()
    );

    harness.get_by_label("Workflow step Setup").click();
    harness.step();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    hold.release();
    harness.run();
    assert!(!harness.state().is_solving());
    assert!(harness.state().has_displayable_result());
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);
    assert_eq!(harness.state().selection(), TreeSelection::Material);
    // Manual navigation to Results still works.
    harness
        .state_mut()
        .select_workflow_step(WorkflowStep::Results);
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Results);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&solve_dir);
}

#[test]
fn app_bar_reports_project_saved_and_unsaved_state() {
    let mut state = inline_state();
    let dir = open_valid_case(&mut state, "saved-status");
    let mut harness = ui_harness(state);
    harness.run();
    assert!(
        harness
            .query_by_label_contains("Analysis Case: case.json")
            .is_some()
    );
    assert!(harness.query_by_label("Saved").is_some());
    assert!(harness.query_by_label("Unsaved").is_none());
    let save = harness.get_by_label("Save");
    assert!(!save.accesskit_node().is_disabled());
    save.click();
    harness.run();
    harness.state_mut().set_youngs_modulus_text("210000000000");
    harness.run();
    assert!(harness.query_by_label("Unsaved").is_some());
    assert!(harness.query_by_label("Saved").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
