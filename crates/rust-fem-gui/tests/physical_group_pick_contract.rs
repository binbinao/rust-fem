use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem::mesh::CellType;
use rust_fem_gui::app::{AppState, TargetPickTarget, TreeSelection};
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

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-groups-{tag}-{}-{nanos}",
        std::process::id()
    ));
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
            "nodal_forces": [],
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

fn domain_center_screen(state: &AppState) -> [f64; 2] {
    let a = state.viewport().project_node(0, [800.0, 600.0]).unwrap();
    let b = state.viewport().project_node(2, [800.0, 600.0]).unwrap();
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

#[test]
fn outline_and_selectors_show_descriptors_and_filter_groups() {
    let (dir, state) = open_2d_case("outline-filter");
    let mut harness = ui_harness(state);
    harness.run();

    assert!(
        harness
            .query_by_label("left · 左侧边 (x≈0) (dim 1, tag 1)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("bottom · 底边 (y≈0) (dim 1, tag 3)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("domain · 域区域 (centroid x≈0.500, y≈0.500) (dim 2, tag 10)")
            .is_some()
    );

    let dirichlet_choices = harness.state().dirichlet_group_choices();
    assert_eq!(dirichlet_choices.len(), 4);
    assert!(
        dirichlet_choices.iter().all(|choice| {
            choice.label.contains(" · ") && choice.label.contains("(dim 1, tag ")
        })
    );
    assert!(dirichlet_choices.iter().any(|choice| {
        choice.label == "left · 左侧边 (x≈0) (dim 1, tag 1)" && choice.descriptor == "左侧边 (x≈0)"
    }));
    let traction_choices = harness.state().surface_traction_group_choices();
    assert_eq!(traction_choices, dirichlet_choices);

    // Filter by Geometry Descriptor.
    let filter = harness.get_by_label("Filter Physical Groups");
    filter.click();
    filter.set_text_value_accesskit("底边");
    harness.run();
    assert!(
        harness
            .query_by_label("bottom · 底边 (y≈0) (dim 1, tag 3)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("left · 左侧边 (x≈0) (dim 1, tag 1)")
            .is_none()
    );
    assert!(harness.query_by_label("Surfaces (dim 2)").is_none());

    // Filter by dimension and tag.
    harness.state_mut().set_physical_group_filter("dim 1");
    harness.run();
    assert!(harness.query_by_label("Curves (dim 1)").is_some());
    assert!(
        harness
            .query_by_label("left · 左侧边 (x≈0) (dim 1, tag 1)")
            .is_some()
    );
    assert!(harness.query_by_label("Surfaces (dim 2)").is_none());

    harness.state_mut().set_physical_group_filter("tag 10");
    harness.run();
    assert!(
        harness
            .query_by_label("domain · 域区域 (centroid x≈0.500, y≈0.500) (dim 2, tag 10)")
            .is_some()
    );
    assert!(harness.query_by_label("Curves (dim 1)").is_none());

    // Filter by raw name and show a no-match state.
    harness.state_mut().set_physical_group_filter("left");
    harness.run();
    assert!(
        harness
            .query_by_label("left · 左侧边 (x≈0) (dim 1, tag 1)")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("bottom · 底边 (y≈0) (dim 1, tag 3)")
            .is_none()
    );

    harness
        .state_mut()
        .set_physical_group_filter("no-such-group");
    harness.run();
    assert!(
        harness
            .query_by_label("No matching Physical Groups")
            .is_some()
    );

    harness.state_mut().set_physical_group_filter("");
    harness.run();
    assert!(
        harness
            .query_by_label("domain · 域区域 (centroid x≈0.500, y≈0.500) (dim 2, tag 10)")
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn target_pick_hover_assigns_compatible_group_and_cancels_cleanly() {
    let (dir, mut state) = open_2d_case("pick-state");
    state.viewport_mut().fit_view([800.0, 600.0]);
    let (midpoint, bottom_index) = boundary_edge_midpoint(&state, "bottom");
    let center = domain_center_screen(&state);

    let dirichlet = state.add_dirichlet().unwrap();
    assert_eq!(state.selection(), TreeSelection::Dirichlet(dirichlet));
    let original_group = state.project().unwrap().config().dirichlet[dirichlet]
        .group
        .clone();
    assert_eq!(original_group.as_deref(), Some("left"));

    assert!(state.start_target_pick());
    let pick = state.target_pick().unwrap();
    assert_eq!(pick.target, TargetPickTarget::Dirichlet(dirichlet));
    assert_eq!(pick.dimension, 1);
    assert_eq!(pick.hovered_group, None);

    // Hovering a compatible boundary highlights it.
    assert_eq!(
        state.hover_target_pick(midpoint, [800.0, 600.0]),
        Some(bottom_index)
    );
    assert_eq!(
        state.target_pick().unwrap().hovered_group,
        Some(bottom_index)
    );
    assert_eq!(
        state.viewport_highlight(),
        Highlight::PhysicalGroup(bottom_index)
    );

    // Incompatible domain (dim 2) is ignored while pick mode stays active.
    state.clear_target_pick_hover();
    assert_eq!(state.pick_viewport(center, [800.0, 600.0]), None);
    assert!(state.is_picking_target());
    assert_eq!(
        state.project().unwrap().config().dirichlet[dirichlet]
            .group
            .as_deref(),
        Some("left")
    );

    // Clicking a compatible boundary assigns the current target and exits.
    let event = state.pick_viewport(midpoint, [800.0, 600.0]);
    assert_eq!(
        event,
        Some(ViewportEvent::SelectPhysicalGroup(bottom_index))
    );
    assert!(!state.is_picking_target());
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

    // Surface Traction uses the same pick mode and cancel leaves it unchanged.
    let traction = state.add_surface_traction().unwrap();
    assert_eq!(state.selection(), TreeSelection::SurfaceTraction(traction));
    let traction_group = state.project().unwrap().config().surface_tractions[traction]
        .group
        .clone();
    assert!(state.start_target_pick());
    let pick = state.target_pick().unwrap();
    assert_eq!(pick.target, TargetPickTarget::SurfaceTraction(traction));
    assert_eq!(pick.dimension, 1);
    state.hover_target_pick(midpoint, [800.0, 600.0]);
    state.cancel_target_pick();
    assert!(!state.is_picking_target());
    assert_eq!(
        state.project().unwrap().config().surface_tractions[traction].group,
        traction_group
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn target_pick_button_status_banner_escape_and_cancel_ui() {
    let (dir, state) = open_2d_case("pick-ui");
    let mut harness = ui_harness(state);
    harness.run();

    harness.get_by_label("+ Dirichlet").click();
    harness.run();
    assert!(matches!(
        harness.state().selection(),
        TreeSelection::Dirichlet(_)
    ));
    assert!(harness.query_by_label("从视口拾取").is_some());

    harness.get_by_label("从视口拾取").click();
    harness.run();
    assert!(harness.state().is_picking_target());
    assert_eq!(harness.state().target_pick_dimension(), Some(1));
    assert!(
        harness
            .query_all_by_label_contains("视口目标拾取")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("取消拾取 (Esc)").is_some());

    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(!harness.state().is_picking_target());
    assert!(
        harness
            .query_all_by_label_contains("视口目标拾取")
            .next()
            .is_none()
    );

    harness.get_by_label("从视口拾取").click();
    harness.run();
    assert!(harness.state().is_picking_target());
    harness.get_by_label("取消拾取 (Esc)").click();
    harness.run();
    assert!(!harness.state().is_picking_target());
    assert!(harness.query_by_label("取消拾取 (Esc)").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn three_d_pick_mode_marks_incompatible_groups_unavailable() {
    let (dir, state) = open_3d_case("pick-3d");
    let mut harness = ui_harness(state);
    harness.run();

    harness.get_by_label("+ Dirichlet").click();
    harness.run();
    let choices = harness.state().dirichlet_group_choices();
    assert_eq!(choices.len(), 2);
    assert!(
        choices
            .iter()
            .all(|choice| choice.label.contains(" · ") && choice.label.contains("(dim 2, tag "))
    );

    harness.get_by_label("从视口拾取").click();
    harness.run();
    assert_eq!(harness.state().target_pick_dimension(), Some(2));

    let domain = harness
        .query_all_by_label_contains("domain · 域区域")
        .next()
        .expect("domain group should remain listed in the outline");
    assert!(domain.accesskit_node().is_disabled());
    let face = harness
        .query_all_by_label_contains("face_left · ")
        .next()
        .expect("boundary face group should remain listed in the outline");
    assert!(!face.accesskit_node().is_disabled());

    let _ = std::fs::remove_dir_all(&dir);
}
