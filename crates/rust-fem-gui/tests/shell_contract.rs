use std::path::{Path, PathBuf};

use approx::{assert_abs_diff_eq, assert_relative_eq};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem::io::CaseConfig;
use rust_fem::material::ElasticityKind;
use rust_fem_gui::app::{
    AppState, DiagnosticSeverity, DirtyDecision, PendingAction, TreeSelection,
    allowed_material_kinds,
};
use rust_fem_gui::jobs::InlineJobRunner;
use rust_fem_gui::ui;
use rust_fem_gui::viewport::{Highlight, ViewportEvent};

fn new_state() -> AppState {
    AppState::with_job_runner(Box::new(InlineJobRunner))
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("rust-fem-gui-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn example_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("examples/cantilever_q4")
}

fn copy_example_case(dir: &Path) -> PathBuf {
    let source = example_dir();
    std::fs::copy(source.join("mesh.msh"), dir.join("mesh.msh")).unwrap();
    let case_path = dir.join("case.json");
    std::fs::copy(source.join("case.json"), &case_path).unwrap();
    case_path
}

fn write_3d_case(dir: &Path) -> PathBuf {
    std::fs::write(
        dir.join("mesh.msh"),
        r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$Nodes
4
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 0.0 1.0 0.0
4 0.0 0.0 1.0
$EndNodes
$Elements
1
1 4 2 1 1 1 2 3 4
$EndElements
"#,
    )
    .unwrap();
    let case_path = dir.join("case_3d.json");
    std::fs::write(
        &case_path,
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "ThreeDimensional" },
            "dirichlet": [],
            "surface_tractions": [],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0]
        }"#,
    )
    .unwrap();
    case_path
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn open_example(state: &mut AppState, dir: &Path) -> PathBuf {
    let case_path = copy_example_case(dir);
    state.open_case_at(&case_path);
    assert!(state.is_loading_mesh());
    state.poll_jobs();
    assert!(!state.is_loading_mesh());
    assert!(state.project().is_some());
    case_path
}

#[test]
fn startup_layout_uses_classic_cae_four_zone_shell() {
    let mut harness = ui_harness(new_state());
    harness.run();

    for label in [
        "Model Outline",
        "Analysis",
        "Results",
        "Inspector",
        "Start Screen",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "expected accessible label '{label}'"
        );
    }
    assert!(harness.query_by_label("Diagnostics Drawer").is_some());
    assert!(harness.query_by_label("Save").is_some());
    // Secondary file actions live in the File menu rather than the top chrome.
    harness.get_by_label("File").click();
    harness.run();
    for label in [
        "New Analysis Case",
        "Open Analysis Case",
        "Save",
        "Save As",
        "Import Mesh…",
        "Generate Mesh…",
        "Quit",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "expected File menu label '{label}'"
        );
    }
    assert_eq!(harness.state().project().map(|p| p.case_path()), None);
    assert!(!harness.state().can_save());
}

#[test]
fn new_case_is_draft_undefined_material_and_blocks_save() {
    let dir = temp_dir("new-draft");
    let case_path = dir.join("draft.json");
    let mut state = new_state();
    state.new_case_at(&case_path);

    assert!(!case_path.exists(), "new draft must not write invalid JSON");
    assert!(state.is_dirty());
    assert!(!state.can_save());
    assert!(state.material_errors().is_empty());
    let project = state.project().unwrap();
    assert_eq!(project.case_path(), case_path);
    assert!(project.mesh().is_none());
    assert!(state.material_errors().is_empty());
    assert!(state.save().is_err());
    assert!(!case_path.exists());

    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.query_by_label("Material undefined").is_some());
    assert!(
        harness
            .query_by_label("Material undefined — Check Model / Solve blocked")
            .is_some()
    );
    let save = harness.get_by_label("Save");
    assert!(save.accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_existing_case_loads_mesh_via_jobs_and_enables_save() {
    let dir = temp_dir("open");
    let mut state = new_state();
    let case_path = open_example(&mut state, &dir);

    let project = state.project().unwrap();
    assert_eq!(project.case_path(), case_path);
    assert!(!project.is_dirty());
    assert!(project.mesh().is_some());
    assert_relative_eq!(
        project.config().material.youngs_modulus,
        200e9,
        max_relative = 1e-12
    );
    assert!(state.can_save());
    assert!(
        state
            .diagnostics()
            .iter()
            .any(|d| d.severity != DiagnosticSeverity::Error)
    );

    let mut harness = ui_harness(state);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Nodes:")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("Material undefined").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failed_open_preserves_current_project_and_logs_error() {
    let dir = temp_dir("open-fail");
    let mut state = new_state();
    let case_path = open_example(&mut state, &dir);
    let original_nodes = state.project().unwrap().mesh().unwrap().nodes.len();

    let bad_case = dir.join("bad_mesh_case.json");
    std::fs::write(
        &bad_case,
        r#"{
            "mesh_path": "missing.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" }
        }"#,
    )
    .unwrap();
    state.open_case_at(&bad_case);
    state.poll_jobs();

    let project = state.project().unwrap();
    assert_eq!(project.case_path(), case_path);
    assert_eq!(project.mesh().unwrap().nodes.len(), original_nodes);
    assert!(state.diagnostics().iter().any(|d| {
        d.severity == DiagnosticSeverity::Error && d.message.contains("failed to load Mesh")
    }));

    // A missing config file keeps the current project untouched as well.
    state.open_case_at(dir.join("does_not_exist.json"));
    state.poll_jobs();
    assert_eq!(state.project().unwrap().case_path(), case_path);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn material_edit_inline_validation_and_save_via_ui() {
    let dir = temp_dir("material-ui");
    let mut state = new_state();
    let case_path = open_example(&mut state, &dir);
    let mut harness = ui_harness(state);
    harness.run();

    // Select Material in the tree.
    harness.get_by_label("Material").click();
    harness.run();
    assert!(harness.query_by_label("Young's modulus (Pa)").is_some());
    assert!(harness.query_by_label("Poisson's ratio").is_some());

    // Invalid E blocks Save and shows an inline error.
    let e_field = harness.get_by_label("Young's modulus (Pa)");
    e_field.click();
    e_field.set_text_value_accesskit("0");
    harness.run();
    assert!(!harness.state().can_save());
    assert!(
        harness
            .state()
            .material_errors()
            .youngs_modulus
            .as_deref()
            .unwrap()
            .contains("finite and positive")
    );
    assert!(
        harness
            .query_by_label_contains("finite and positive")
            .is_some()
    );
    let save = harness.get_by_label("Save");
    assert!(save.accesskit_node().is_disabled());

    // Valid values enable Save and persist through UI click.
    let e_field = harness.get_by_label("Young's modulus (Pa)");
    e_field.click();
    e_field.set_text_value_accesskit("210000000000");
    harness.run();
    let nu_field = harness.get_by_label("Poisson's ratio");
    nu_field.click();
    nu_field.set_text_value_accesskit("0.25");
    harness.run();
    assert!(harness.state().material_errors().is_empty());
    assert!(harness.state().can_save());
    let save = harness.get_by_label("Save");
    assert!(!save.accesskit_node().is_disabled());
    save.click();
    harness.run();

    assert!(!harness.state().is_dirty());
    let saved = CaseConfig::from_file(&case_path).unwrap();
    assert_relative_eq!(saved.material.youngs_modulus, 210e9, max_relative = 1e-12);
    assert_relative_eq!(saved.material.poisson_ratio, 0.25, max_relative = 1e-12);
    assert_eq!(saved.mesh_path, dir.join("mesh.msh"));
    assert_eq!(
        saved.output_vtu.as_deref(),
        Some(dir.join("cantilever_out.vtu").as_path())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dirty_prompt_supports_cancel_discard_and_close() {
    let dir = temp_dir("dirty");
    let mut state = new_state();
    let case_path = open_example(&mut state, &dir);
    state.set_youngs_modulus_text("201000000000");
    assert!(state.is_dirty());
    let new_path = dir.join("new_case.json");

    let mut harness = ui_harness(state);
    harness.run();
    harness.state_mut().request_new_case(&new_path);
    harness.run();
    assert!(harness.query_by_label("Unsaved changes").is_some());
    assert!(matches!(
        harness.state().dirty_prompt(),
        Some(PendingAction::New { path }) if path == &new_path
    ));

    // Cancel keeps the project and dirty state.
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(harness.state().dirty_prompt().is_none());
    assert_eq!(harness.state().project().unwrap().case_path(), case_path);
    assert!(harness.state().is_dirty());
    assert!(!new_path.exists());

    // Discard performs the pending New action without writing a file.
    harness.state_mut().request_new_case(&new_path);
    harness.run();
    harness.get_by_label("Discard").click();
    harness.run();
    assert!(harness.state().dirty_prompt().is_none());
    assert_eq!(harness.state().project().unwrap().case_path(), new_path);
    assert!(harness.state().project().unwrap().mesh().is_none());
    assert!(!new_path.exists());

    // Close also prompts when dirty; Discard approves/requests closing.
    harness.state_mut().set_youngs_modulus_text("202000000000");
    harness.state_mut().request_close();
    harness.run();
    assert!(harness.query_by_label("Unsaved changes").is_some());
    harness.get_by_label("Discard").click();
    harness.run();
    assert!(harness.state().dirty_prompt().is_none());
    assert!(harness.state().close_approved());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_as_rebases_relative_paths_and_updates_case_path() {
    let dir = temp_dir("save-as");
    let mut state = new_state();
    let original_case = open_example(&mut state, &dir);
    let nested = dir.join("nested/deeper/case.json");
    state.save_as(&nested).unwrap();

    assert!(nested.exists());
    assert!(!state.is_dirty());
    assert_eq!(state.project().unwrap().case_path(), nested);
    let saved_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&nested).unwrap()).unwrap();
    assert_eq!(saved_json["mesh_path"], "../../mesh.msh");
    assert_eq!(saved_json["output_vtu"], "../../cantilever_out.vtu");
    let reloaded = CaseConfig::from_file(&nested).unwrap();
    assert_eq!(reloaded.mesh_path, dir.join("mesh.msh"));
    assert_eq!(
        reloaded.output_vtu.as_deref(),
        Some(dir.join("cantilever_out.vtu").as_path())
    );
    let original_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&original_case).unwrap()).unwrap();
    assert_eq!(original_json["mesh_path"], "mesh.msh");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn material_kind_and_2d_out_of_plane_inputs_follow_mesh_dimension() {
    let dir = temp_dir("dims");
    let mesh_2d = copy_example_case(&dir);

    // Add a nonzero out-of-plane body force to a 2D case; loading must force it to zero.
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&mesh_2d).unwrap()).unwrap();
    json["body_force"] = serde_json::json!([0.0, 0.0, 1.0]);
    std::fs::write(&mesh_2d, serde_json::to_string_pretty(&json).unwrap()).unwrap();

    let mut state = new_state();
    state.open_case_at(&mesh_2d);
    state.poll_jobs();
    assert_eq!(state.mesh_dim(), Some(2));
    assert_abs_diff_eq!(
        state.project().unwrap().config().body_force[2],
        0.0,
        epsilon = 1e-12
    );
    assert_eq!(
        allowed_material_kinds(2),
        &[ElasticityKind::PlaneStress, ElasticityKind::PlaneStrain]
    );
    assert!(!state.set_material_kind(ElasticityKind::ThreeDimensional));

    let mut harness = ui_harness(state);
    harness.run();
    harness
        .state_mut()
        .select(rust_fem_gui::app::TreeSelection::BodyForce);
    harness.run();
    assert!(harness.query_by_label("Body force X (N/m³)").is_some());
    assert!(harness.query_by_label("Body force Z (N/m³)").is_none());
    let x_field = harness.get_by_label("Body force X (N/m³)");
    x_field.set_value_accesskit(12.5);
    harness.run();
    assert_relative_eq!(
        harness.state().project().unwrap().config().body_force[0],
        12.5,
        max_relative = 1e-12
    );
    assert_abs_diff_eq!(
        harness.state().project().unwrap().config().body_force[2],
        0.0,
        epsilon = 1e-12
    );

    // 3D Mesh drives ThreeDimensional-only material and shows the Z input.
    let dir_3d = temp_dir("dims3d");
    let case_3d = write_3d_case(&dir_3d);
    let mut state_3d = new_state();
    state_3d.open_case_at(&case_3d);
    state_3d.poll_jobs();
    assert_eq!(state_3d.mesh_dim(), Some(3));
    assert_eq!(
        allowed_material_kinds(3),
        &[ElasticityKind::ThreeDimensional]
    );
    assert!(!state_3d.set_material_kind(ElasticityKind::PlaneStress));
    let mut harness_3d = ui_harness(state_3d);
    harness_3d.run();
    harness_3d
        .state_mut()
        .select(rust_fem_gui::app::TreeSelection::BodyForce);
    harness_3d.run();
    assert!(harness_3d.query_by_label("Body force Z (N/m³)").is_some());

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir_3d);
}

#[test]
fn dirty_prompt_blocks_open_until_discard_then_reloads_case() {
    let dir = temp_dir("dirty-open");
    let mut state = new_state();
    let case_path = open_example(&mut state, &dir);
    state.set_youngs_modulus_text("204000000000");
    assert!(state.is_dirty());

    let mut harness = ui_harness(state);
    harness.run();
    harness.state_mut().request_open_case(&case_path);
    harness.run();
    assert!(harness.query_by_label("Unsaved changes").is_some());
    assert!(matches!(
        harness.state().dirty_prompt(),
        Some(PendingAction::Open { path }) if path == &case_path
    ));
    harness.get_by_label("Discard").click();
    harness.run();
    let project = harness.state().project().unwrap();
    assert_eq!(project.case_path(), case_path);
    assert!(!project.is_dirty());
    assert_relative_eq!(
        project.config().material.youngs_modulus,
        200e9,
        max_relative = 1e-12
    );
    assert!(project.mesh().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pending_mesh_load_blocks_prompts_until_completed() {
    let dir_a = temp_dir("pending-a");
    let dir_b = temp_dir("pending-b");
    let mut state = new_state();
    open_example(&mut state, &dir_a);
    let case_b = copy_example_case(&dir_b);
    state.set_youngs_modulus_text("205000000000");
    assert!(state.is_dirty());

    state.request_open_case(&case_b);
    assert!(matches!(
        state.dirty_prompt(),
        Some(PendingAction::Open { .. })
    ));
    state.resolve_dirty_prompt(DirtyDecision::Discard);
    assert!(state.is_loading_mesh());
    assert!(state.project().is_some());

    let new_path = dir_a.join("blocked_new.json");
    state.request_new_case(&new_path);
    assert!(state.dirty_prompt().is_none());
    state.request_open_case(&case_b);
    assert!(state.dirty_prompt().is_none());
    state.request_close();
    assert!(state.dirty_prompt().is_none());
    assert!(!state.close_approved());
    assert!(
        state
            .diagnostics()
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Error
                && d.message.contains("while a Mesh is loading"))
    );

    state.poll_jobs();
    let project = state.project().unwrap();
    assert_eq!(project.case_path(), case_b);
    assert!(!project.is_dirty());
    assert_relative_eq!(
        project.config().material.youngs_modulus,
        200e9,
        max_relative = 1e-12
    );
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn dirty_prompt_can_save_and_continue_before_close() {
    let dir = temp_dir("dirty-save");
    let mut state = new_state();
    let case_path = open_example(&mut state, &dir);
    state.set_youngs_modulus_text("203000000000");
    state.request_close();
    assert!(matches!(state.dirty_prompt(), Some(PendingAction::Close)));
    state.resolve_dirty_prompt(DirtyDecision::Save);
    assert!(state.dirty_prompt().is_none());
    assert!(state.close_approved());
    assert!(!state.is_dirty());
    let saved = CaseConfig::from_file(&case_path).unwrap();
    assert_relative_eq!(saved.material.youngs_modulus, 203e9, max_relative = 1e-12);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewport_renders_fit_controls_in_headless_harness() {
    let dir = temp_dir("viewport-ui");
    let mut state = new_state();
    open_example(&mut state, &dir);

    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.query_by_label("Fit View").is_some());
    assert!(
        harness
            .query_all_by_label_contains("2D Mesh")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Drag: orbit")
            .next()
            .is_some()
    );
    harness.get_by_label("Fit View").click();
    harness.run();
    assert_eq!(harness.state().viewport_highlight(), Highlight::None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewport_node_pick_updates_selection_and_shows_zero_based_index() {
    let dir = temp_dir("viewport-node");
    let mut state = new_state();
    open_example(&mut state, &dir);
    state.viewport_mut().fit_view([800.0, 600.0]);
    let node_screen = state.viewport().project_node(0, [800.0, 600.0]).unwrap();

    let event = state.pick_viewport(node_screen, [800.0, 600.0]);
    assert_eq!(event, Some(ViewportEvent::SelectNode(0)));
    assert_eq!(state.selection(), TreeSelection::Node(0));
    assert_eq!(state.viewport_highlight(), Highlight::Node(0));

    let mut harness = ui_harness(state);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Node index (0-based): 0")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Selection: Node 0 (0-based)")
            .next()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewport_boundary_pick_maps_to_physical_group_and_highlights() {
    let dir = temp_dir("viewport-group");
    let mut state = new_state();
    open_example(&mut state, &dir);
    state.viewport_mut().fit_view([800.0, 600.0]);
    let (group_index, edge) = state
        .project()
        .unwrap()
        .mesh()
        .unwrap()
        .cells
        .iter()
        .find_map(|cell| {
            if cell.cell_type != rust_fem::mesh::CellType::Line2 || cell.nodes.len() != 2 {
                return None;
            }
            let tag = cell.physical_tag?;
            let group_index = state
                .project()
                .unwrap()
                .mesh()
                .unwrap()
                .physical_groups
                .iter()
                .position(|group| group.tag == tag && group.dimension == 1)?;
            Some((group_index, [cell.nodes[0], cell.nodes[1]]))
        })
        .expect("cantilever_q4 should contain a boundary edge");
    let a = state
        .viewport()
        .project_node(edge[0], [800.0, 600.0])
        .unwrap();
    let b = state
        .viewport()
        .project_node(edge[1], [800.0, 600.0])
        .unwrap();
    let midpoint = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];

    let event = state.pick_viewport(midpoint, [800.0, 600.0]);
    assert_eq!(event, Some(ViewportEvent::SelectPhysicalGroup(group_index)));
    assert_eq!(
        state.selection(),
        TreeSelection::PhysicalGroup(group_index),
        "boundary edge should map to its physical group"
    );
    assert_eq!(
        state.viewport_highlight(),
        Highlight::PhysicalGroup(group_index)
    );

    let group_name = state.project().unwrap().mesh().unwrap().physical_groups[group_index]
        .name
        .clone()
        .unwrap_or_else(|| {
            format!(
                "tag {}",
                state.project().unwrap().mesh().unwrap().physical_groups[group_index].tag
            )
        });
    let mut harness = ui_harness(state);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains(&format!("Physical Group: {group_name}"))
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains(&format!("Name: {group_name}"))
            .next()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewport_enters_three_d_case_without_gpu_and_picks_node() {
    let dir = temp_dir("viewport-3d");
    let case_path = write_3d_case(&dir);
    let mut state = new_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert_eq!(state.mesh_dim(), Some(3));
    assert!(state.viewport().has_scene());

    state.viewport_mut().fit_view([800.0, 600.0]);
    let node_screen = state.viewport().project_node(0, [800.0, 600.0]).unwrap();
    let event = state.pick_viewport(node_screen, [800.0, 600.0]);
    assert_eq!(event, Some(ViewportEvent::SelectNode(0)));

    let mut harness = ui_harness(state);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("3D Mesh")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Node index (0-based): 0")
            .next()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_case_clears_viewport_scene() {
    let dir = temp_dir("viewport-clear");
    let mut state = new_state();
    open_example(&mut state, &dir);
    assert!(state.viewport().has_scene());
    state.new_case_at(dir.join("draft.json"));
    assert!(!state.viewport().has_scene());
    let _ = std::fs::remove_dir_all(&dir);
}
