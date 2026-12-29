use std::path::{Path, PathBuf};

use approx::assert_relative_eq;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rust_fem_gui::app::AppState;
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::InlineJobRunner;
use rust_fem_gui::ui;
use rust_fem_gui::viewport::ViewPreset;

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
2 4.0 0.0 0.0
3 4.0 2.0 0.0
4 0.0 2.0 0.0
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
        "rust-fem-view-nav-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_case(dir: &Path, mesh: &str, config: serde_json::Value) -> PathBuf {
    std::fs::write(dir.join("mesh.msh"), mesh).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(&case_path, serde_json::to_string_pretty(&config).unwrap()).unwrap();
    case_path
}

fn open_ui_harness(case_path: &Path) -> Harness<'static, AppState> {
    let mut state =
        AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh());
    state.open_case_at(case_path);
    state.poll_jobs();
    assert!(state.project().and_then(|p| p.mesh()).is_some());
    assert!(!state.is_loading_mesh());
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn model_snapshot(state: &AppState) -> (Vec<[f64; 3]>, String) {
    let project = state.project().expect("project open");
    let nodes = project.mesh().expect("mesh loaded").nodes.clone();
    let config = serde_json::to_string(project.config()).unwrap();
    (nodes, config)
}

fn assert_button_accessible(harness: &Harness<'_, AppState>, label: &str) {
    assert!(
        harness
            .query_by_role_and_label(Role::Button, label)
            .is_some(),
        "{label} should expose a Button role and accessible name"
    );
}

#[test]
fn three_d_view_controls_switch_presets_without_mutating_model() {
    let dir = temp_dir("3d");
    let config = serde_json::json!({
        "mesh_path": "mesh.msh",
        "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "ThreeDimensional" },
        "dirichlet": [{ "group": "face_left", "components": [0, 1, 2] }],
        "surface_tractions": [],
        "nodal_forces": [],
        "body_force": [0.0, 0.0, 0.0]
    });
    let case_path = write_case(&dir, MESH_3D, config);
    let original_case = std::fs::read_to_string(&case_path).unwrap();
    let mut harness = open_ui_harness(&case_path);
    let before = model_snapshot(harness.state());

    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Iso)
    );
    for label in ["Fit", "Front", "Top", "Right", "Iso"] {
        assert_button_accessible(&harness, label);
    }
    for label in ["X axis view", "Y axis view", "Z axis view"] {
        assert_button_accessible(&harness, label);
    }
    assert!(harness.query_by_label("XY").is_none());
    assert!(harness.query_by_label("Scale").is_none());

    for (label, preset) in [
        ("Front", ViewPreset::Front),
        ("Top", ViewPreset::Top),
        ("Right", ViewPreset::Right),
        ("Iso", ViewPreset::Iso),
    ] {
        harness.get_by_role_and_label(Role::Button, label).click();
        harness.run();
        assert_eq!(
            harness.state().viewport().active_preset(),
            Some(preset),
            "clicking {label} should switch the camera preset"
        );
    }

    harness.get_by_role_and_label(Role::Button, "Fit").click();
    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Iso)
    );

    harness
        .get_by_role_and_label(Role::Button, "Z axis view")
        .click();
    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Top)
    );

    harness
        .get_by_role_and_label(Role::Button, "X axis view")
        .click();
    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Right)
    );

    harness
        .get_by_role_and_label(Role::Button, "Y axis view")
        .click();
    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Front)
    );

    // F still fits the view and preserves the chosen orientation.
    harness.state_mut().viewport_mut().orbit(25.0, -10.0);
    assert_eq!(harness.state().viewport().active_preset(), None);
    harness.get_by_role_and_label(Role::Button, "Front").click();
    harness.run();
    let target_after_click = harness
        .state()
        .viewport()
        .view_chrome([900.0, 600.0])
        .unwrap();
    assert_eq!(target_after_click.active_preset, Some(ViewPreset::Front));
    harness.key_press(egui::Key::F);
    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Front),
        "F fit should not reset the preset orientation"
    );

    let after = model_snapshot(harness.state());
    assert_eq!(
        before, after,
        "camera presets must not mutate Mesh or case config"
    );
    assert_eq!(std::fs::read_to_string(&case_path).unwrap(), original_case);
    assert!(!harness.state().is_dirty());
}

#[test]
fn two_d_view_shows_xy_controls_axes_and_scale_reference() {
    let dir = temp_dir("2d");
    let config = serde_json::json!({
        "mesh_path": "mesh.msh",
        "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
        "dirichlet": [{ "group": "left", "components": [0, 1] }],
        "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
        "nodal_forces": [],
        "body_force": [0.0, 0.0, 0.0]
    });
    let case_path = write_case(&dir, MESH_2D, config);
    let mut harness = open_ui_harness(&case_path);
    let before = model_snapshot(harness.state());

    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Xy)
    );
    assert_button_accessible(&harness, "Fit");
    assert_button_accessible(&harness, "XY");
    assert_button_accessible(&harness, "X axis view");
    assert_button_accessible(&harness, "Y axis view");
    for absent in ["Front", "Top", "Right", "Iso", "Z axis view"] {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, absent)
                .is_none(),
            "{absent} should not be offered in 2D"
        );
    }
    assert!(harness.query_by_label("Scale").is_some());
    let chrome = harness
        .state()
        .viewport()
        .view_chrome([900.0, 600.0])
        .expect("2D chrome");
    let scale = chrome.scale.expect("2D scale reference");
    assert!(scale.world_length > 0.0);
    assert!(scale.pixel_length > 0.0);
    assert!(scale.label.ends_with(" m"));

    harness.state_mut().viewport_mut().orbit(80.0, 30.0);
    assert_eq!(harness.state().viewport().active_preset(), None);
    harness.get_by_role_and_label(Role::Button, "XY").click();
    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Xy)
    );

    harness.state_mut().viewport_mut().orbit(80.0, 30.0);
    harness.run();
    harness
        .get_by_role_and_label(Role::Button, "X axis view")
        .click();
    harness.run();
    assert_eq!(
        harness.state().viewport().active_preset(),
        Some(ViewPreset::Xy)
    );

    let after = model_snapshot(harness.state());
    assert_eq!(
        before, after,
        "2D camera controls must not mutate Mesh or case config"
    );
    assert_relative_eq!(after.0[1][0], 4.0, epsilon = 1e-12);
}
