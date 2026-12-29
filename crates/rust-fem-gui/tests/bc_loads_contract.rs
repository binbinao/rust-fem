use std::path::{Path, PathBuf};

use approx::assert_abs_diff_eq;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rust_fem::mesh::CellType;
use rust_fem::validation::{ValidationCode, validate_bc_loads};
use rust_fem_gui::app::{AppState, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::InlineJobRunner;
use rust_fem_gui::ui;
use rust_fem_gui::viewport::{Highlight, ViewportEvent};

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

const MESH_3D: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
3
2 1 "face_left"
2 2 "face_right"
3 10 "domain"
$EndPhysicalNames
$Nodes
4
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 0.0 1.0 0.0
4 0.0 0.0 1.0
$EndNodes
$Elements
5
1 2 2 1 1 1 2 3
2 2 2 2 2 1 2 4
3 2 2 1 3 2 3 4
4 2 2 2 4 1 3 4
5 4 2 10 1 1 2 3 4
$EndElements
"#;

const MESH_2D_RENAMED: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
2
1 1 "left"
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
2
1 1 2 1 1 4 1
2 3 2 10 1 1 2 3 4
$EndElements
"#;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("rust-fem-bc-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn inline_state() -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh())
}

fn write_case(dir: &Path, mesh: &str, case_json: &str) -> PathBuf {
    std::fs::write(dir.join("mesh.msh"), mesh).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(&case_path, case_json).unwrap();
    case_path
}

fn open_2d_case(tag: &str) -> (PathBuf, AppState) {
    let dir = temp_dir(tag);
    let case_path = write_case(
        &dir,
        MESH_2D,
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
            "dirichlet": [{ "group": "left", "components": [0, 1] }],
            "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
            "body_force": [0.0, 0.0, 0.0]
        }"#,
    );
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert_eq!(state.mesh_dim(), Some(2));
    (dir, state)
}

fn open_3d_case(tag: &str) -> (PathBuf, AppState) {
    let dir = temp_dir(tag);
    let case_path = write_case(
        &dir,
        MESH_3D,
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "ThreeDimensional" },
            "dirichlet": [],
            "surface_tractions": [],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0]
        }"#,
    );
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert_eq!(state.mesh_dim(), Some(3));
    (dir, state)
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

fn boundary_edge_midpoint(state: &AppState, group_name: &str) -> ([f64; 2], usize) {
    let mesh = state.project().unwrap().mesh().unwrap();
    let index = group_index(state, group_name);
    let tag = mesh.physical_groups[index].tag;
    let edge = mesh
        .cells
        .iter()
        .find(|cell| cell.cell_type == CellType::Line2 && cell.physical_tag == Some(tag))
        .expect("boundary group should own a Line2 edge");
    let a = state
        .viewport()
        .project_node(edge.nodes[0], [800.0, 600.0])
        .unwrap();
    let b = state
        .viewport()
        .project_node(edge.nodes[1], [800.0, 600.0])
        .unwrap();
    ([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5], index)
}

#[test]
fn dirichlet_add_edit_delete_ui_and_dimension_features() {
    let (dir, state) = open_2d_case("dirichlet-ui");
    let mut harness = ui_harness(state);
    harness.run();

    assert!(harness.query_by_label("Boundary Conditions").is_some());
    let dirichlet_choices = harness.state().dirichlet_group_choices();
    assert_eq!(dirichlet_choices.len(), 4);
    assert!(dirichlet_choices.iter().all(|choice| choice.dimension < 2));
    assert!(
        dirichlet_choices
            .iter()
            .all(|choice| choice.key != "domain")
    );
    assert!(
        dirichlet_choices
            .iter()
            .all(|choice| choice.label.contains("dim 1") && choice.label.contains("tag"))
    );

    let added = harness.state().project().unwrap().config().dirichlet.len();
    harness.get_by_label("+ Dirichlet").click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Dirichlet(added));
    let spec = harness.state().project().unwrap().config().dirichlet[added].clone();
    assert_eq!(spec.components, vec![0]);
    assert!(spec.group.is_some());
    assert!(spec.node.is_none());
    assert!(spec.value.is_none());
    assert!(harness.state().is_dirty());

    // 2D hides z; default value is 0; x/y checkboxes are visible.
    assert!(
        harness
            .query_by_label("Boundary Condition (Dirichlet)")
            .is_some()
    );
    assert!(harness.query_by_label("Group").is_some());
    assert!(harness.query_by_label("Value (m)").is_some());
    assert!(harness.query_by_label("x").is_some());
    assert!(harness.query_by_label("y").is_some());
    assert!(harness.query_by_label("z").is_none());
    assert_eq!(harness.state().dirichlet_value_text(added), "0");

    // Unparseable value is a form error and blocks Save.
    let value_field = harness.get_by_label("Value (m)");
    value_field.click();
    value_field.set_text_value_accesskit("abc");
    harness.run();
    assert!(
        harness
            .state()
            .dirichlet_errors(added)
            .value
            .as_deref()
            .unwrap()
            .contains("must be a number")
    );
    assert!(
        harness
            .query_all_by_label_contains("Value must be a number")
            .next()
            .is_some()
    );
    assert!(!harness.state().can_save());

    let value_field = harness.get_by_label("Value (m)");
    value_field.click();
    value_field.set_text_value_accesskit("0.5");
    harness.run();
    assert_abs_diff_eq!(
        harness.state().project().unwrap().config().dirichlet[added]
            .value
            .unwrap(),
        0.5,
        epsilon = 1e-12
    );
    assert!(!harness.state().has_bc_parse_errors());
    assert!(harness.state().can_save());

    // Empty components are reported inline through the shared core rules.
    harness.get_by_label("x").click();
    harness.run();
    assert!(
        harness.state().project().unwrap().config().dirichlet[added]
            .components
            .is_empty()
    );
    assert!(
        harness
            .state()
            .dirichlet_errors(added)
            .components
            .as_deref()
            .unwrap()
            .contains("non-empty")
    );
    assert!(
        harness
            .query_all_by_label_contains("non-empty")
            .next()
            .is_some()
    );
    harness.get_by_label("y").click();
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().config().dirichlet[added].components,
        vec![1]
    );

    // Switching to Node mode clears group and fills a 0-based node.
    harness.get_by_label("Node").click();
    harness.run();
    assert!(harness.state().dirichlet_use_node(added));
    let spec = &harness.state().project().unwrap().config().dirichlet[added];
    assert!(spec.group.is_none());
    assert_eq!(spec.node, Some(0));
    assert_eq!(harness.state().viewport_highlight(), Highlight::Node(0));

    let node_field = harness.get_by_label("Node (0-based)");
    node_field.click();
    node_field.set_text_value_accesskit("3");
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().config().dirichlet[added].node,
        Some(3)
    );
    assert_eq!(harness.state().viewport_highlight(), Highlight::Node(3));
    assert!(
        harness
            .query_all_by_label_contains("node 3")
            .next()
            .is_some()
    );

    let node_field = harness.get_by_label("Node (0-based)");
    node_field.click();
    node_field.set_text_value_accesskit("999");
    harness.run();
    assert!(
        harness
            .state()
            .dirichlet_errors(added)
            .node
            .as_deref()
            .unwrap()
            .contains("out of bounds")
    );
    assert!(
        harness
            .query_all_by_label_contains("out of bounds")
            .next()
            .is_some()
    );

    harness.get_by_label("Delete Boundary Condition").click();
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().config().dirichlet.len(),
        added + 1
    );
    assert!(harness.query_by_label("Confirm Delete").is_some());
    harness.get_by_label("Confirm Delete").click();
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().config().dirichlet.len(),
        added
    );
    assert_eq!(harness.state().selection(), TreeSelection::Mesh);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn loads_ui_enforces_dimensions_groups_and_2d_z_rules() {
    let (dir, state) = open_2d_case("loads-ui");
    let mut harness = ui_harness(state);
    harness.run();

    let traction_choices = harness.state().surface_traction_group_choices();
    assert_eq!(traction_choices.len(), 4);
    assert!(traction_choices.iter().all(|choice| choice.dimension == 1));
    assert!(traction_choices.iter().all(|choice| choice.key != "domain"));

    let traction_index = harness
        .state()
        .project()
        .unwrap()
        .config()
        .surface_tractions
        .len();
    harness.get_by_label("+ Surface Traction").click();
    harness.run();
    assert_eq!(
        harness.state().selection(),
        TreeSelection::SurfaceTraction(traction_index)
    );
    assert_eq!(
        harness
            .state()
            .project()
            .unwrap()
            .config()
            .surface_tractions
            .len(),
        traction_index + 1
    );
    assert!(harness.query_by_label("Surface Traction").is_some());
    assert!(harness.query_by_label("Group").is_some());
    assert!(harness.query_by_label("Traction X (N/m²)").is_some());
    assert!(harness.query_by_label("Traction Y (N/m²)").is_some());
    assert!(harness.query_by_label("Traction Z (N/m²)").is_none());
    assert!(
        harness
            .query_all_by_label_contains("2D Mesh: out-of-plane z component hidden")
            .next()
            .is_some()
    );

    let x_field = harness.get_by_label("Traction X (N/m²)");
    x_field.click();
    x_field.set_text_value_accesskit("25");
    harness.run();
    let y_field = harness.get_by_label("Traction Y (N/m²)");
    y_field.click();
    y_field.set_text_value_accesskit("-100");
    harness.run();
    let traction = harness
        .state()
        .project()
        .unwrap()
        .config()
        .surface_tractions[traction_index]
        .traction;
    assert_abs_diff_eq!(traction[0], 25.0, epsilon = 1e-12);
    assert_abs_diff_eq!(traction[1], -100.0, epsilon = 1e-12);
    assert_abs_diff_eq!(traction[2], 0.0, epsilon = 0.0);

    // 2D z is forced to 0 even when a command tries to set it.
    harness
        .state_mut()
        .set_surface_traction_component_text(traction_index, 2, "999");
    assert_abs_diff_eq!(
        harness
            .state()
            .project()
            .unwrap()
            .config()
            .surface_tractions[traction_index]
            .traction[2],
        0.0,
        epsilon = 0.0
    );
    assert_eq!(
        harness
            .state()
            .surface_traction_component_text(traction_index, 2),
        "0"
    );

    // Non-finite text is rejected as a parse error and leaves config unchanged.
    let x_field = harness.get_by_label("Traction X (N/m²)");
    x_field.click();
    x_field.set_text_value_accesskit("NaN");
    harness.run();
    assert!(
        harness
            .state()
            .surface_traction_errors(traction_index)
            .components[0]
            .as_deref()
            .unwrap()
            .contains("finite")
    );
    assert!(
        harness
            .query_all_by_label_contains("Must be a finite number")
            .next()
            .is_some()
    );
    assert!(harness.state().has_bc_parse_errors());
    assert!(!harness.state().can_save());
    assert_abs_diff_eq!(
        harness
            .state()
            .project()
            .unwrap()
            .config()
            .surface_tractions[traction_index]
            .traction[0],
        25.0,
        epsilon = 1e-12
    );
    let x_field = harness.get_by_label("Traction X (N/m²)");
    x_field.click();
    x_field.set_text_value_accesskit("25");
    harness.run();
    assert!(!harness.state().has_bc_parse_errors());

    // A domain group is rejected for Surface Traction.
    harness
        .state_mut()
        .set_surface_traction_group(traction_index, Some("domain".into()));
    assert!(
        harness
            .state()
            .surface_traction_errors(traction_index)
            .group
            .as_deref()
            .unwrap()
            .contains("boundary dimension")
    );
    harness
        .state_mut()
        .set_surface_traction_group(traction_index, Some("right".into()));
    assert!(
        harness
            .state()
            .surface_traction_errors(traction_index)
            .is_empty()
    );

    // Nodal Force: 0-based node + three components (2D hides z).
    harness.get_by_label("+ Nodal Force").click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::NodalForce(0));
    assert!(harness.query_by_label("Nodal Force").is_some());
    assert!(harness.query_by_label("Node (0-based)").is_some());
    assert!(harness.query_by_label("Force X (N)").is_some());
    assert!(harness.query_by_label("Force Y (N)").is_some());
    assert!(harness.query_by_label("Force Z (N)").is_none());

    let node_field = harness.get_by_label("Node (0-based)");
    node_field.click();
    node_field.set_text_value_accesskit("999");
    harness.run();
    assert!(
        harness
            .state()
            .nodal_force_errors(0)
            .node
            .as_deref()
            .unwrap()
            .contains("out of bounds")
    );
    let node_field = harness.get_by_label("Node (0-based)");
    node_field.click();
    node_field.set_text_value_accesskit("2");
    harness.run();
    let force_field = harness.get_by_label("Force X (N)");
    force_field.click();
    force_field.set_text_value_accesskit("5");
    harness.run();
    let spec = &harness.state().project().unwrap().config().nodal_forces[0];
    assert_eq!(spec.node, 2);
    assert_abs_diff_eq!(spec.force[0], 5.0, epsilon = 1e-12);
    assert_abs_diff_eq!(spec.force[2], 0.0, epsilon = 0.0);
    harness
        .state_mut()
        .set_nodal_force_component_text(0, 2, "7");
    assert_abs_diff_eq!(
        harness.state().project().unwrap().config().nodal_forces[0].force[2],
        0.0,
        epsilon = 0.0
    );

    // Body Force remains global and hides z in 2D.
    harness.get_by_label("Body Force").click();
    harness.run();
    assert!(harness.query_by_label("Body force X (N/m³)").is_some());
    assert!(harness.query_by_label("Body force Y (N/m³)").is_some());
    assert!(harness.query_by_label("Body force Z (N/m³)").is_none());
    harness.state_mut().set_body_force_component(0, 2.0);
    harness.state_mut().set_body_force_component(2, 9.0);
    let body_force = harness.state().project().unwrap().config().body_force;
    assert_abs_diff_eq!(body_force[0], 2.0, epsilon = 1e-12);
    assert_abs_diff_eq!(body_force[2], 0.0, epsilon = 0.0);

    let _ = std::fs::remove_dir_all(&dir);

    // 3D has all three axes and excludes the 3D domain from BC/load groups.
    let (dir_3d, state_3d) = open_3d_case("loads-3d");
    let mut harness_3d = ui_harness(state_3d);
    harness_3d.run();
    let choices_3d = harness_3d.state().dirichlet_group_choices();
    assert_eq!(choices_3d.len(), 2);
    assert!(
        choices_3d
            .iter()
            .all(|choice| choice.dimension == 2 && choice.key != "domain")
    );
    assert_eq!(
        harness_3d.state().surface_traction_group_choices(),
        choices_3d
    );

    harness_3d.get_by_label("+ Dirichlet").click();
    harness_3d.run();
    assert!(harness_3d.query_by_label("z").is_some());
    harness_3d.get_by_label("z").click();
    harness_3d.run();
    assert!(
        harness_3d.state().project().unwrap().config().dirichlet[0]
            .components
            .contains(&2)
    );

    harness_3d.get_by_label("+ Surface Traction").click();
    harness_3d.run();
    assert!(harness_3d.query_by_label("Traction Z (N/m²)").is_some());
    let z_field = harness_3d.get_by_label("Traction Z (N/m²)");
    z_field.click();
    z_field.set_text_value_accesskit("7");
    harness_3d.run();
    assert_abs_diff_eq!(
        harness_3d
            .state()
            .project()
            .unwrap()
            .config()
            .surface_tractions[0]
            .traction[2],
        7.0,
        epsilon = 1e-12
    );

    harness_3d.get_by_label("+ Nodal Force").click();
    harness_3d.run();
    assert!(harness_3d.query_by_label("Force Z (N)").is_some());
    harness_3d.get_by_label("Body Force").click();
    harness_3d.run();
    assert!(harness_3d.query_by_label("Body force Z (N/m³)").is_some());
    let _ = std::fs::remove_dir_all(&dir_3d);
}

#[test]
fn invalid_shapes_are_reported_by_form_and_core_validator() {
    let (dir, mut state) = open_2d_case("invalid-shapes");
    let mesh = state.project().unwrap().mesh().unwrap().clone();

    let index = state.add_dirichlet().unwrap();
    state.set_dirichlet_group(index, Some("domain".into()));
    let errors = state.dirichlet_errors(index);
    assert!(errors.reference.as_deref().unwrap().contains("dimension"));
    let issues = validate_bc_loads(&mesh, state.project().unwrap().config());
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::DirichletGroupInvalidDimension)
    );

    state.set_dirichlet_component(index, 0, false);
    assert!(
        state
            .dirichlet_errors(index)
            .components
            .as_deref()
            .unwrap()
            .contains("non-empty")
    );
    let issues = validate_bc_loads(&mesh, state.project().unwrap().config());
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::DirichletComponentsEmpty)
    );

    state.set_dirichlet_group(index, Some("left".into()));
    state.set_dirichlet_component(index, 0, true);
    state.set_dirichlet_value_text(index, "NaN");
    assert!(
        state.project().unwrap().config().dirichlet[index]
            .value
            .is_none()
    );
    assert!(
        state
            .dirichlet_errors(index)
            .value
            .as_deref()
            .unwrap()
            .contains("finite")
    );
    let mut bad_config = state.project().unwrap().config().clone();
    bad_config.dirichlet[index].value = Some(f64::NAN);
    let issues = validate_bc_loads(&mesh, &bad_config);
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::DirichletValueNotFinite)
    );

    state.set_dirichlet_use_node(index, true);
    state.set_dirichlet_node_text(index, "999");
    assert!(
        state
            .dirichlet_errors(index)
            .node
            .as_deref()
            .unwrap()
            .contains("out of bounds")
    );
    let issues = validate_bc_loads(&mesh, state.project().unwrap().config());
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::DirichletNodeOutOfBounds)
    );

    let traction = state.add_surface_traction().unwrap();
    state.set_surface_traction_group(traction, Some("domain".into()));
    assert!(
        state
            .surface_traction_errors(traction)
            .group
            .as_deref()
            .unwrap()
            .contains("boundary dimension")
    );
    let issues = validate_bc_loads(&mesh, state.project().unwrap().config());
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::SurfaceTractionGroupInvalidDimension)
    );

    let nodal = state.add_nodal_force().unwrap();
    state.set_nodal_force_node_text(nodal, "999");
    assert!(
        state
            .nodal_force_errors(nodal)
            .node
            .as_deref()
            .unwrap()
            .contains("out of bounds")
    );
    let issues = validate_bc_loads(&mesh, state.project().unwrap().config());
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::NodalForceNodeOutOfBounds)
    );

    state.set_body_force_component(0, f64::NAN);
    assert_abs_diff_eq!(
        state.project().unwrap().config().body_force[0],
        0.0,
        epsilon = 0.0
    );
    let mut bad_config = state.project().unwrap().config().clone();
    bad_config.body_force[0] = f64::NAN;
    let issues = validate_bc_loads(&mesh, &bad_config);
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::BodyForceNotFinite)
    );

    // Parse errors are inline-only and block Save without corrupting config.
    state.select(TreeSelection::Dirichlet(index));
    state.set_dirichlet_node_text(index, "abc");
    assert!(state.has_bc_parse_errors());
    assert!(!state.can_save());
    assert!(state.save().is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewport_pick_fills_active_form_and_updates_highlight() {
    let (dir, mut state) = open_2d_case("pick-form");
    state.viewport_mut().fit_view([800.0, 600.0]);
    let (midpoint, bottom_index) = boundary_edge_midpoint(&state, "bottom");
    let node_screen = state.viewport().project_node(3, [800.0, 600.0]).unwrap();

    let dirichlet = state.add_dirichlet().unwrap();
    assert_eq!(state.selection(), TreeSelection::Dirichlet(dirichlet));
    let event = state.pick_viewport(midpoint, [800.0, 600.0]);
    assert_eq!(
        event,
        Some(ViewportEvent::SelectPhysicalGroup(bottom_index))
    );
    assert_eq!(state.selection(), TreeSelection::Dirichlet(dirichlet));
    assert_eq!(
        state.project().unwrap().config().dirichlet[dirichlet]
            .group
            .as_deref(),
        Some("bottom")
    );
    assert_eq!(
        state.viewport_highlight(),
        Highlight::PhysicalGroup(bottom_index)
    );
    assert!(state.dirichlet_errors(dirichlet).is_empty());

    let event = state.pick_viewport(node_screen, [800.0, 600.0]);
    assert_eq!(event, Some(ViewportEvent::SelectNode(3)));
    assert_eq!(state.selection(), TreeSelection::Dirichlet(dirichlet));
    let spec = &state.project().unwrap().config().dirichlet[dirichlet];
    assert!(spec.group.is_none());
    assert_eq!(spec.node, Some(3));
    assert_eq!(state.dirichlet_node_text(dirichlet), "3");
    assert!(state.dirichlet_use_node(dirichlet));
    assert_eq!(state.viewport_highlight(), Highlight::Node(3));

    let traction = state.add_surface_traction().unwrap();
    let event = state.pick_viewport(midpoint, [800.0, 600.0]);
    assert_eq!(
        event,
        Some(ViewportEvent::SelectPhysicalGroup(bottom_index))
    );
    assert_eq!(state.selection(), TreeSelection::SurfaceTraction(traction));
    assert_eq!(
        state.project().unwrap().config().surface_tractions[traction].group,
        "bottom"
    );
    assert_eq!(
        state.viewport_highlight(),
        Highlight::PhysicalGroup(bottom_index)
    );

    let nodal = state.add_nodal_force().unwrap();
    let event = state.pick_viewport(node_screen, [800.0, 600.0]);
    assert_eq!(event, Some(ViewportEvent::SelectNode(3)));
    assert_eq!(state.selection(), TreeSelection::NodalForce(nodal));
    assert_eq!(
        state.project().unwrap().config().nodal_forces[nodal].node,
        3
    );
    assert_eq!(state.nodal_force_node_text(nodal), "3");
    assert_eq!(state.viewport_highlight(), Highlight::Node(3));

    // With no form active, picks keep the original tree selection behavior.
    state.select(TreeSelection::Mesh);
    let event = state.pick_viewport(midpoint, [800.0, 600.0]);
    assert_eq!(
        event,
        Some(ViewportEvent::SelectPhysicalGroup(bottom_index))
    );
    assert_eq!(
        state.selection(),
        TreeSelection::PhysicalGroup(bottom_index)
    );
    assert_eq!(
        state.viewport_highlight(),
        Highlight::PhysicalGroup(bottom_index)
    );
    let event = state.pick_viewport(node_screen, [800.0, 600.0]);
    assert_eq!(event, Some(ViewportEvent::SelectNode(3)));
    assert_eq!(state.selection(), TreeSelection::Node(3));
    assert_eq!(state.viewport_highlight(), Highlight::Node(3));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_2d_case_forces_out_of_plane_load_components_to_zero() {
    let dir = temp_dir("open-2d-normalize");
    let case_path = write_case(
        &dir,
        MESH_2D,
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
            "dirichlet": [{ "group": "left", "components": [0, 1, 2] }],
            "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 5.0] }],
            "nodal_forces": [{ "node": 1, "force": [0.0, 1.0, -2.0] }],
            "body_force": [0.0, 0.0, 3.0]
        }"#,
    );
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    let config = state.project().unwrap().config();
    assert_eq!(config.dirichlet[0].components, vec![0, 1]);
    assert_abs_diff_eq!(config.body_force[2], 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(config.surface_tractions[0].traction[2], 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(config.nodal_forces[0].force[2], 0.0, epsilon = 0.0);
    assert!(
        state
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.message.contains("hidden and forced to 0"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn model_changes_mark_dirty_and_mesh_replacement_keeps_stale_refs_for_validation() {
    let (dir, mut state) = open_2d_case("model-changed");
    let dirichlet = state.add_dirichlet().unwrap();
    state.set_dirichlet_group(dirichlet, Some("bottom".into()));
    let traction = state.add_surface_traction().unwrap();
    state.set_surface_traction_group(traction, Some("right".into()));
    assert!(state.is_dirty());
    assert!(state.project().unwrap().analysis_result().is_none());

    // Save clears dirty; another edit marks dirty again through notify_model_changed.
    state.save().unwrap();
    assert!(!state.is_dirty());
    state.set_body_force_component(1, -9.81);
    assert!(state.is_dirty());

    state.open_case_at(dir.join("case.json"));
    state.poll_jobs();
    assert_eq!(state.mesh_dim(), Some(2));
    let input_dir = dir.join("input");
    std::fs::create_dir_all(&input_dir).unwrap();
    let input = input_dir.join("renamed.msh");
    std::fs::write(&input, MESH_2D_RENAMED).unwrap();
    state.request_import_mesh(&input);
    state.poll_jobs();
    assert!(!state.is_importing_mesh());
    assert_eq!(state.selection(), TreeSelection::Mesh);
    let config = state.project().unwrap().config();
    assert_eq!(config.dirichlet[dirichlet].group.as_deref(), Some("bottom"));
    assert_eq!(config.surface_tractions[traction].group, "right");

    state.select(TreeSelection::Dirichlet(dirichlet));
    assert!(
        state
            .dirichlet_errors(dirichlet)
            .reference
            .as_deref()
            .unwrap()
            .contains("not found")
    );
    state.select(TreeSelection::SurfaceTraction(traction));
    assert!(
        state
            .surface_traction_errors(traction)
            .group
            .as_deref()
            .unwrap()
            .contains("not found")
    );
    let mesh = state.project().unwrap().mesh().unwrap();
    let issues = rust_fem::validation::validate_bc_loads(mesh, state.project().unwrap().config());
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::DirichletGroupNotFound)
    );
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == ValidationCode::SurfaceTractionGroupNotFound)
    );

    let _ = std::fs::remove_dir_all(&dir);
}
