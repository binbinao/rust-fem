use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rust_fem_gui::app::{AppState, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::InlineJobRunner;
use rust_fem_gui::preferences::PreferencesStore;
use rust_fem_gui::ui;
use rust_fem_gui::workflow::WorkflowStep;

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
        "rust-fem-outline-{tag}-{}-{nanos}",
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

fn group_index(state: &AppState, name: &str) -> usize {
    state
        .project()
        .unwrap()
        .mesh()
        .unwrap()
        .physical_groups
        .iter()
        .position(|group| group.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing physical group {name}"))
}

#[test]
fn model_outline_groups_stages_physical_groups_and_collapses() {
    let mut state = inline_state();
    let dir = open_valid_case(&mut state, "outline");
    let mut harness = ui_harness(state);
    harness.run();

    for stage in ["Mesh stage", "Setup stage", "Solve stage", "Results stage"] {
        assert!(
            harness.query_by_label(stage).is_some(),
            "expected stage section '{stage}'"
        );
    }
    // Physical Groups are grouped by dimension and show raw name + Geometry
    // Descriptor + dim/tag.
    assert!(harness.query_by_label("Curves (dim 1)").is_some());
    assert!(harness.query_by_label("Surfaces (dim 2)").is_some());
    assert!(
        harness
            .query_by_label("left · 左侧边 (x≈0) (dim 1, tag 1)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("domain · 域区域 (centroid x≈0.500, y≈0.500) (dim 2, tag 10)")
            .is_some()
    );
    for label in [
        "Material",
        "Boundary Conditions",
        "+ Dirichlet",
        "Loads",
        "+ Surface Traction",
        "+ Nodal Force",
        "Body Force",
        "Validation Summary",
        "Results",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "expected outline item '{label}'"
        );
    }

    // Selecting an outline item updates the Inspector and the active stage.
    let left_index = group_index(harness.state(), "left");
    harness
        .get_by_label("left · 左侧边 (x≈0) (dim 1, tag 1)")
        .click();
    harness.run();
    assert_eq!(
        harness.state().selection(),
        TreeSelection::PhysicalGroup(left_index)
    );
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);

    harness.get_by_label("Material").click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Material);
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);

    // Step navigation selects the Solve status item and shows its Inspector.
    harness.get_by_label("Workflow step Solve").click();
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Solve);
    assert_eq!(harness.state().selection(), TreeSelection::Solve);
    assert!(harness.query_by_label("Solve Status Inspector").is_some());
    assert!(
        harness
            .query_all_by_label("Check Model: not run")
            .next()
            .is_some()
    );

    // Collapsing a stage hides its items and expanding restores them.
    harness.get_by_label("Solve stage").click_accesskit();
    harness.run();
    assert!(harness.query_by_label("Validation Summary").is_none());
    harness.get_by_label("Solve stage").click_accesskit();
    harness.run();
    assert!(harness.query_by_label("Validation Summary").is_some());

    harness.get_by_label("Setup stage").click_accesskit();
    harness.run();
    assert!(harness.query_by_label("Material").is_none());
    assert!(harness.query_by_label("+ Dirichlet").is_none());
    // Programmatic/step selection reveals the collapsed stage again.
    harness.get_by_label("Workflow step Setup").click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Material);
    assert!(harness.query_by_label("Material").is_some());
    assert!(harness.query_by_label("+ Dirichlet").is_some());
    harness.get_by_label("Setup stage").click_accesskit();
    harness.run();
    assert!(harness.query_by_label("Material").is_none());
    harness.get_by_label("Setup stage").click_accesskit();
    harness.run();
    assert!(harness.query_by_label("Material").is_some());

    harness.get_by_label("Mesh stage").click_accesskit();
    harness.run();
    assert!(harness.query_by_label("Curves (dim 1)").is_none());
    harness
        .state_mut()
        .select(TreeSelection::PhysicalGroup(left_index));
    harness.run();
    assert!(harness.query_by_label("Curves (dim 1)").is_some());
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Mesh);

    // The Results item may be below the visible fold of the scrollable
    // outline; activate it through its accessible button action.
    harness.get_by_label("Results").click_accesskit();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Results);
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Results);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inspector_forms_use_sections_units_errors_and_delete_confirmation() {
    let mut state = inline_state();
    let dir = open_valid_case(&mut state, "inspector");
    let mut harness = ui_harness(state);
    harness.run();

    // Material uses sectioned fields with a unit suffix and inline errors.
    assert!(
        harness
            .query_by_label("Material properties section")
            .is_some()
    );
    assert!(harness.query_by_label("Elasticity section").is_some());
    let e_field = harness.get_by_label("Young's modulus (Pa)");
    e_field.click();
    e_field.set_text_value_accesskit("0");
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("finite and positive")
            .next()
            .is_some()
    );
    let e_field = harness.get_by_label("Young's modulus (Pa)");
    e_field.click();
    e_field.set_text_value_accesskit("210000000000");
    harness.run();
    assert!(harness.state().material_errors().is_empty());

    // Body Force uses the shared labeled field with units and section.
    harness.get_by_label("Body Force").click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::BodyForce);
    assert!(harness.query_by_label("Body Force section").is_some());
    assert!(harness.query_by_label("Body force X (N/m³)").is_some());
    assert!(harness.query_by_label("Body force Z (N/m³)").is_none());
    harness.state_mut().select(TreeSelection::Material);
    harness.run();

    // Boundary Condition form is sectioned and deletes only after confirmation.
    harness.get_by_label("+ Dirichlet").click();
    harness.run();
    let dirichlet_count = harness.state().project().unwrap().config().dirichlet.len();
    assert_eq!(dirichlet_count, 2);
    assert!(harness.query_by_label("Target section").is_some());
    assert!(harness.query_by_label("Components section").is_some());
    assert!(harness.query_by_label("Value section").is_some());
    assert!(harness.query_by_label("Value (m)").is_some());

    harness.get_by_label("Delete Boundary Condition").click();
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().config().dirichlet.len(),
        dirichlet_count
    );
    assert!(harness.query_by_label("Confirm Delete").is_some());
    harness.get_by_label("Cancel").click();
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().config().dirichlet.len(),
        dirichlet_count
    );
    assert!(harness.query_by_label("Confirm Delete").is_none());

    harness.get_by_label("Delete Boundary Condition").click();
    harness.run();
    harness.get_by_label("Confirm Delete").click();
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().config().dirichlet.len(),
        dirichlet_count - 1
    );
    assert_eq!(harness.state().selection(), TreeSelection::Mesh);

    // Surface Traction requires confirmation as well.
    harness.get_by_label("+ Surface Traction").click_accesskit();
    harness.run();
    let traction_count = harness
        .state()
        .project()
        .unwrap()
        .config()
        .surface_tractions
        .len();
    assert_eq!(traction_count, 2);
    assert!(harness.query_by_label("Traction section").is_some());
    harness
        .get_by_label("Delete Surface Traction")
        .click_accesskit();
    harness.run();
    assert_eq!(
        harness
            .state()
            .project()
            .unwrap()
            .config()
            .surface_tractions
            .len(),
        traction_count
    );
    harness.get_by_label("Confirm Delete").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .project()
            .unwrap()
            .config()
            .surface_tractions
            .len(),
        traction_count - 1
    );

    // Nodal Force requires confirmation as well.
    harness.get_by_label("+ Nodal Force").click_accesskit();
    harness.run();
    let nodal_count = harness
        .state()
        .project()
        .unwrap()
        .config()
        .nodal_forces
        .len();
    assert_eq!(nodal_count, 1);
    assert!(harness.query_by_label("Force section").is_some());
    harness.get_by_label("Delete Nodal Force").click_accesskit();
    harness.run();
    assert_eq!(
        harness
            .state()
            .project()
            .unwrap()
            .config()
            .nodal_forces
            .len(),
        nodal_count
    );
    harness.get_by_label("Confirm Delete").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .project()
            .unwrap()
            .config()
            .nodal_forces
            .len(),
        nodal_count - 1
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn side_panel_collapse_state_is_resizable_and_persisted() {
    assert_eq!(ui::DEFAULT_WINDOW_SIZE, [1280.0, 800.0]);
    assert_eq!(ui::MIN_WINDOW_SIZE, [1024.0, 700.0]);

    let dir = temp_dir("panel-prefs");
    let prefs_file = dir.join("preferences.json");
    let make_state = || {
        AppState::with_job_runner_and_gmsh_and_preferences_path(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
            &prefs_file,
        )
    };

    let mut harness = ui_harness(make_state());
    harness.run();
    assert!(harness.query_by_label("Model Outline").is_some());
    assert!(harness.query_by_label("Inspector").is_some());
    assert!(harness.query_by_label("Collapse Model Outline").is_some());
    assert!(harness.query_by_label("Collapse Inspector").is_some());

    harness.get_by_label("Collapse Model Outline").click();
    harness.run();
    assert!(harness.query_by_label("Expand Model Outline").is_some());
    assert!(harness.query_by_label("Model Outline").is_none());
    assert!(harness.query_by_label("Inspector").is_some());
    let preferences = PreferencesStore::new(&prefs_file).load();
    assert!(preferences.outline_collapsed);
    assert!(!preferences.inspector_collapsed);

    harness.get_by_label("Collapse Inspector").click();
    harness.run();
    assert!(harness.query_by_label("Expand Inspector").is_some());
    assert!(harness.query_by_label("Inspector").is_none());
    let preferences = PreferencesStore::new(&prefs_file).load();
    assert!(preferences.outline_collapsed);
    assert!(preferences.inspector_collapsed);

    // A fresh AppState restores the persisted collapse state.
    drop(harness);
    let mut reloaded = ui_harness(make_state());
    reloaded.run();
    assert!(reloaded.query_by_label("Expand Model Outline").is_some());
    assert!(reloaded.query_by_label("Expand Inspector").is_some());
    assert!(reloaded.query_by_label("Model Outline").is_none());
    assert!(reloaded.query_by_label("Inspector").is_none());

    reloaded.get_by_label("Expand Model Outline").click();
    reloaded.run();
    assert!(reloaded.query_by_label("Model Outline").is_some());
    assert!(reloaded.query_by_label("Expand Inspector").is_some());
    let preferences = PreferencesStore::new(&prefs_file).load();
    assert!(!preferences.outline_collapsed);
    assert!(preferences.inspector_collapsed);

    reloaded.get_by_label("Expand Inspector").click();
    reloaded.run();
    assert!(reloaded.query_by_label("Inspector").is_some());
    let preferences = PreferencesStore::new(&prefs_file).load();
    assert!(!preferences.inspector_collapsed);

    let _ = std::fs::remove_dir_all(&dir);
}
