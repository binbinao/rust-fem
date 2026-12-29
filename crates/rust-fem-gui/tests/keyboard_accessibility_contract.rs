use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui::accesskit::{Role, Toggled};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem_gui::app::{AppState, FileDialogKind, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::InlineJobRunner;
use rust_fem_gui::theme::{self, DesignTokens, FOCUS_RING_WIDTH, ThemePreference};
use rust_fem_gui::ui;
use rust_fem_gui::ui::components;
use rust_fem_gui::workflow::WorkflowStep;

type DialogRequests = Arc<Mutex<Vec<(FileDialogKind, Option<PathBuf>)>>>;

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
        "rust-fem-keyboard-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn inline_state() -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh())
}

fn state_with_dialogs(
    provider: impl Fn(FileDialogKind, Option<&Path>) -> Option<PathBuf> + 'static,
) -> AppState {
    inline_state().with_file_dialog_provider(provider)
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
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("mesh.msh"), MESH_2D).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(&case_path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
    case_path
}

fn open_valid_state(tag: &str) -> (AppState, PathBuf) {
    let dir = temp_dir(tag);
    let case_path = write_case(&dir, valid_case_json());
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert!(state.project().and_then(|project| project.mesh()).is_some());
    (state, dir)
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn projection(state: &AppState, node: usize) -> [f64; 2] {
    state
        .viewport()
        .project_node(node, [900.0, 600.0])
        .expect("projected node")
}

fn assert_close(a: [f64; 2], b: [f64; 2]) {
    assert!(
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6,
        "projection mismatch: {a:?} vs {b:?}"
    );
}

#[test]
fn file_shortcuts_dispatch_through_injected_dialogs_and_save() {
    let dir = temp_dir("shortcuts-files");
    let case_a = write_case(&dir.join("a"), valid_case_json());
    let case_b = write_case(&dir.join("b"), valid_case_json());
    let new_path = dir.join("new_case/case.json");
    let save_as_path = dir.join("save_as/case.json");
    let requests: DialogRequests = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&requests);
    let (case_b_for_provider, new_for_provider, save_as_for_provider) =
        (case_b.clone(), new_path.clone(), save_as_path.clone());
    let mut state = state_with_dialogs(move |kind, current_case| {
        recorded.lock().unwrap().push((
            kind,
            current_case.map(|path| path.parent().unwrap().to_path_buf()),
        ));
        Some(match kind {
            FileDialogKind::NewCase => new_for_provider.clone(),
            FileDialogKind::OpenCase => case_b_for_provider.clone(),
            FileDialogKind::SaveAs => save_as_for_provider.clone(),
        })
    });
    state.open_case_at(&case_a);
    state.poll_jobs();
    assert_eq!(state.project().unwrap().case_path(), case_a.as_path());

    let mut harness = ui_harness(state);
    harness.run();

    // Mod+S saves a dirty case in place.
    harness.state_mut().set_youngs_modulus_text("210000000000");
    harness.run();
    assert!(harness.state().is_dirty());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert!(!harness.state().is_dirty());
    assert_eq!(
        harness.state().project().unwrap().case_path(),
        case_a.as_path()
    );
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&case_a).unwrap()).unwrap();
    assert_eq!(saved["material"]["youngs_modulus"], 2.1e11);

    // Mod+Shift+S saves to the Save As path without triggering plain Save.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().case_path(),
        save_as_path.as_path()
    );
    assert!(save_as_path.is_file());
    assert!(!harness.state().is_dirty());

    // Mod+O opens the prompted Analysis Case.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::O);
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().case_path(),
        case_b.as_path()
    );

    // Mod+N creates a draft Analysis Case at the prompted path.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    assert_eq!(
        harness.state().project().unwrap().case_path(),
        new_path.as_path()
    );
    assert!(harness.state().is_dirty());
    assert!(!new_path.exists());

    let recorded = requests.lock().unwrap().clone();
    assert_eq!(
        recorded,
        vec![
            (
                FileDialogKind::SaveAs,
                Some(case_a.parent().unwrap().to_path_buf())
            ),
            (
                FileDialogKind::OpenCase,
                Some(save_as_path.parent().unwrap().to_path_buf())
            ),
            (
                FileDialogKind::NewCase,
                Some(case_b.parent().unwrap().to_path_buf())
            ),
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mod_number_shortcuts_switch_workflow_steps() {
    let (state, dir) = open_valid_state("shortcuts-steps");
    let mut harness = ui_harness(state);
    harness.run();

    for (key, step, selection) in [
        (Key::Num4, WorkflowStep::Results, TreeSelection::Results),
        (Key::Num1, WorkflowStep::Mesh, TreeSelection::Mesh),
        (Key::Num2, WorkflowStep::Setup, TreeSelection::Material),
        (Key::Num3, WorkflowStep::Solve, TreeSelection::Solve),
    ] {
        harness.key_press_modifiers(Modifiers::COMMAND, key);
        harness.run();
        assert_eq!(harness.state().workflow_step(), step);
        assert_eq!(harness.state().selection(), selection);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn f_shortcut_fits_view_and_is_suppressed_while_text_edit_is_focused() {
    let (state, dir) = open_valid_state("shortcut-fit");
    let mut harness = ui_harness(state);
    harness.run();
    let fitted = projection(harness.state(), 0);

    harness.state_mut().viewport_mut().zoom(600.0);
    harness.run();
    let zoomed = projection(harness.state(), 0);
    assert!(
        (zoomed[0] - fitted[0]).abs() > 1.0 || (zoomed[1] - fitted[1]).abs() > 1.0,
        "zoom should change the projection before testing F"
    );

    // Focus a text field: single-key F is typed text, not a viewport shortcut.
    let field = harness.get_by_label("Young's modulus (Pa)");
    field.focus();
    harness.run();
    assert!(harness.get_by_label("Young's modulus (Pa)").is_focused());
    harness.key_press(Key::F);
    harness.run();
    assert_close(projection(harness.state(), 0), zoomed);

    // Blur the field and press F: the view fits again without changing the preset.
    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press(Key::F);
    harness.run();
    assert_close(projection(harness.state(), 0), fitted);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn escape_closes_each_modal_and_cancels_pending_delete() {
    // Dirty-changes prompt.
    let (mut state, dir) = open_valid_state("escape-dirty");
    state.set_youngs_modulus_text("201000000000");
    state.request_close();
    assert!(state.dirty_prompt().is_some());
    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.query_by_label("Unsaved changes").is_some());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().dirty_prompt().is_none());
    assert!(!harness.state().close_approved());
    assert!(harness.query_by_label("Unsaved changes").is_none());
    assert!(harness.state().project().is_some());
    let _ = std::fs::remove_dir_all(&dir);

    // Generate Mesh dialog.
    let (mut state, dir) = open_valid_state("escape-generate");
    state.open_generate_dialog();
    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.state().generate_dialog_open());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().generate_dialog_open());
    assert!(harness.query_by_label("Generate Mesh").is_none());
    let _ = std::fs::remove_dir_all(&dir);

    // Start Screen example picker and Start from CAD/Mesh dialogs.
    let mut harness = ui_harness(inline_state());
    harness.run();
    harness.state_mut().open_example_picker();
    harness.run();
    assert!(harness.state().example_picker_open());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().example_picker_open());

    harness.state_mut().open_start_cad_mesh_dialog();
    harness.run();
    assert!(harness.state().start_cad_mesh_dialog_open());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().start_cad_mesh_dialog_open());

    // Inline delete confirmation.
    let (mut state, dir) = open_valid_state("escape-delete");
    state.select(TreeSelection::Dirichlet(0));
    state.request_delete(TreeSelection::Dirichlet(0));
    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.query_by_label("Confirm Delete").is_some());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().pending_delete().is_none());
    assert!(harness.query_by_label("Confirm Delete").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn escape_closes_modal_before_cancelling_viewport_target_pick() {
    let (mut state, dir) = open_valid_state("escape-priority");
    state.select(TreeSelection::Dirichlet(0));
    let mut harness = ui_harness(state);
    harness.run();

    harness.get_by_label("从视口拾取").click();
    harness.run();
    assert!(harness.state().is_picking_target());

    harness.state_mut().open_generate_dialog();
    harness.run();
    assert!(harness.state().generate_dialog_open());
    assert!(harness.state().is_picking_target());

    // First Escape closes only the modal; the active target pick survives.
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().generate_dialog_open());
    assert!(harness.state().is_picking_target());

    // Second Escape cancels the target pick.
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().is_picking_target());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn global_shortcuts_are_suppressed_while_a_modal_is_open() {
    let (mut state, dir) = open_valid_state("shortcuts-modal");
    state.set_youngs_modulus_text("211000000000");
    state.open_generate_dialog();
    let mut harness = ui_harness(state);
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Num1);
    harness.run();
    assert_eq!(harness.state().workflow_step(), WorkflowStep::Setup);

    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert!(harness.state().is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workbench_controls_expose_accessible_names_and_focus_metadata() {
    // Start Screen controls and modals.
    let mut harness = ui_harness(inline_state());
    harness.run();
    assert!(harness.unnamed_widgets().is_empty());
    for label in [
        "新建 Analysis Case",
        "打开 Analysis Case",
        "打开示例",
        "从 CAD / Mesh 开始…",
    ] {
        let node = harness.get_by_role_and_label(Role::Button, label);
        assert!(!node.accesskit_node().is_disabled());
    }
    let new_button = harness.get_by_role_and_label(Role::Button, "新建 Analysis Case");
    new_button.focus();
    harness.run();
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "新建 Analysis Case")
            .is_focused()
    );

    harness.state_mut().open_example_picker();
    harness.run();
    assert!(harness.unnamed_widgets().is_empty());
    harness.key_press(Key::Escape);
    harness.run();

    harness.state_mut().open_start_cad_mesh_dialog();
    harness.run();
    assert!(harness.unnamed_widgets().is_empty());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "选择 case.json…")
            .is_some()
    );
    harness.key_press(Key::Escape);
    harness.run();

    // Open workbench: outline, app bar, inspector forms, viewport controls and drawer.
    let (mut state, dir) = open_valid_state("accessible-workbench");
    state.select(TreeSelection::Dirichlet(0));
    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.unnamed_widgets().is_empty());

    for label in [
        "Workflow step Mesh",
        "Workflow step Setup",
        "Workflow step Solve",
        "Workflow step Results",
        "Theme: Dark",
        "Save",
        "Material",
        "Delete Boundary Condition",
        "从视口拾取",
        "Fit",
        "X axis view",
        "Diagnostics Drawer",
    ] {
        let node = harness.get_by_role_and_label(Role::Button, label);
        assert!(
            !node.accesskit_node().is_disabled(),
            "{label} should be enabled"
        );
    }
    assert!(harness.query_by_label("Model Outline").is_some());

    // Focusable controls accept keyboard focus and report it.
    for label in [
        "Workflow step Results",
        "Filter Physical Groups",
        "Value (m)",
        "Fit",
    ] {
        let node = harness.get_by_label(label);
        node.focus();
        harness.run();
        assert!(
            harness.get_by_label(label).is_focused(),
            "{label} should be focusable"
        );
    }

    // Selected outline rows and the current step expose a text marker and selected state.
    harness.get_by_label("Workflow step Setup").click();
    harness.run();
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Workflow step Setup")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    let material = harness.get_by_label("Material");
    assert_eq!(material.accesskit_node().toggled(), Some(Toggled::True));
    assert!(
        harness.query_by_label("Setup: Active").is_some()
            || harness.query_by_label("Setup: Complete").is_some(),
        "active step should expose its status as text"
    );

    // Expanded diagnostics drawer keeps every filter/control named.
    harness.state_mut().set_diagnostics_expanded(true);
    harness.run();
    assert!(harness.unnamed_widgets().is_empty());
    for label in ["All", "Errors", "Warnings", "Info", "Clear"] {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, label)
                .is_some(),
            "diagnostic filter {label} should be a named button"
        );
    }

    // Results sections and legend controls stay named after Solve.
    harness
        .state_mut()
        .select_workflow_step(WorkflowStep::Solve);
    assert!(harness.state_mut().check_model());
    assert!(harness.state_mut().solve());
    harness.state_mut().poll_jobs();
    assert!(harness.state().has_displayable_result());
    harness
        .state_mut()
        .select_workflow_step(WorkflowStep::Results);
    harness.run();
    assert!(harness.unnamed_widgets().is_empty());
    for label in ["Display", "Probe", "Analysis Report"] {
        assert!(
            harness.query_all_by_label_contains(label).next().is_some(),
            "expected results section {label}"
        );
    }
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Fit")
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn theme_focus_rings_are_visible_in_dark_and_light() {
    fn channel_luminance(channel: u8) -> f64 {
        let value = f64::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    fn luminance(color: egui::Color32) -> f64 {
        0.2126 * channel_luminance(color.r())
            + 0.7152 * channel_luminance(color.g())
            + 0.0722 * channel_luminance(color.b())
    }
    fn contrast(a: egui::Color32, b: egui::Color32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    const {
        assert!(FOCUS_RING_WIDTH >= 2.0);
    }
    for tokens in [DesignTokens::dark(), DesignTokens::light()] {
        let expected = egui::Stroke::new(FOCUS_RING_WIDTH, tokens.colors.focus_ring);
        assert_eq!(components::focus_ring_stroke(&tokens), expected);
        for surface in [
            tokens.colors.background,
            tokens.colors.panel,
            tokens.colors.surface,
        ] {
            assert!(
                contrast(tokens.colors.focus_ring, surface) >= 3.0,
                "focus ring must be visible on surface {surface:?}"
            );
        }
        let mut style = egui::Style::default();
        theme::apply_style(&mut style, &tokens);
        assert_eq!(style.visuals.widgets.active.bg_stroke, expected);
    }

    // Both themes render and focus the same keyboard-reachable control.
    for preference in [ThemePreference::Dark, ThemePreference::Light] {
        let dir = temp_dir(match preference {
            ThemePreference::Dark => "focus-dark",
            _ => "focus-light",
        });
        let mut state = AppState::with_job_runner_and_gmsh(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
        );
        state.set_theme_preference(preference);
        let mut harness = ui_harness(state);
        harness.run();
        let expected = DesignTokens::for_theme(preference.resolved(None));
        assert_eq!(theme::tokens(&harness.ctx), expected);
        let label = format!("Theme: {}", preference.label());
        let node = harness.get_by_label(&label);
        node.focus();
        harness.run();
        assert!(harness.get_by_label(&label).is_focused());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn tab_focus_order_traverses_top_chrome_outline_inspector_and_viewport() {
    let (mut state, dir) = open_valid_state("tab-order");
    state.select(TreeSelection::Dirichlet(0));
    let mut harness = ui_harness(state);
    harness.run();

    let mut labels: Vec<String> = Vec::new();
    let mut roles: Vec<String> = Vec::new();
    for _ in 0..65 {
        harness.key_press(Key::Tab);
        harness.run();
        let Some(node) = harness
            .root()
            .children_recursive()
            .find(|node| node.is_focused())
        else {
            continue;
        };
        let node = node.accesskit_node();
        labels.push(node.label().unwrap_or_default());
        roles.push(format!("{:?}", node.role()));
    }

    let expected = [
        "File",
        "Analysis",
        "Help",
        "Workflow step Mesh",
        "Workflow step Setup",
        "Workflow step Solve",
        "Workflow step Results",
        "Theme: Dark",
        "Save",
        "Check Model",
        "Diagnostics Drawer",
        "Collapse Model Outline",
        "Mesh stage",
        "Mesh",
        "Physical Groups",
        "Filter Physical Groups",
        "Curves (dim 1)",
        "Setup stage",
        "Material",
        "+ Dirichlet",
        "Solve stage",
        "Validation Summary",
        "Results stage",
        "Results",
        "Collapse Inspector",
        "Physical Group",
        "Node",
        "Group",
        "从视口拾取",
        "x",
        "y",
        "Value (m)",
        "Delete Boundary Condition",
        "Go to Solve",
        "Fit View",
        "3D Viewport canvas",
        "Fit",
        "XY",
        "X axis view",
        "Y axis view",
    ];
    let mut cursor = 0usize;
    for wanted in expected {
        let found = labels[cursor..]
            .iter()
            .position(|label| label == wanted)
            .unwrap_or_else(|| {
                panic!(
                    "expected tab focus to reach '{wanted}' after index {cursor}; order: {labels:?} roles: {roles:?}"
                )
            });
        cursor += found + 1;
    }
    // Tab cycles back to the top chrome instead of trapping focus in the viewport.
    assert_eq!(labels[0], "File");
    assert!(
        labels[cursor..].iter().any(|label| label == "File"),
        "tab focus should cycle back to the menu bar: {labels:?}"
    );
    assert!(
        labels.iter().any(|label| label == "3D Viewport canvas"),
        "viewport canvas should have an accessible name"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_severity_blocked_and_selected_states_include_text_cues() {
    let dir = temp_dir("cues");
    let invalid_json = serde_json::json!({
        "mesh_path": "mesh.msh",
        "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
        "dirichlet": [{ "group": "left", "components": [] }],
        "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
        "nodal_forces": [],
        "body_force": [0.0, 0.0, 1.0]
    });
    let case_path = write_case(&dir, invalid_json);
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert!(!state.check_model());
    let mut harness = ui_harness(state);
    harness.run();

    // Blocked context banner exposes a text tone label, not only color.
    assert!(
        harness
            .query_all_by_label_contains("[Error]")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("Check Model failed")
            .is_some(),
        "blocked banner should carry a visible reason"
    );
    let outline_status = harness
        .query_all_by_label_contains("blocked")
        .next()
        .is_some()
        || harness
            .query_all_by_label_contains("Blocked")
            .next()
            .is_some();
    assert!(outline_status, "blocked state should expose text status");

    // Diagnostics severities carry text badges in addition to color.
    harness.state_mut().set_diagnostics_expanded(true);
    harness.run();
    for badge in ["ERROR", "WARNING", "INFO"] {
        assert!(
            harness.query_all_by_label(badge).next().is_some(),
            "expected severity text badge {badge}"
        );
    }

    // Current step and selected outline row expose selected state metadata.
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Workflow step Setup")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn escape_closes_overwrite_and_example_conflict_modals() {
    // Mesh overwrite confirmation modal.
    let (mut state, dir) = open_valid_state("escape-overwrite");
    let source_dir = dir.join("source");
    std::fs::create_dir_all(&source_dir).unwrap();
    let input = source_dir.join("mesh.msh");
    std::fs::write(&input, MESH_2D).unwrap();
    state.request_import_mesh(&input);
    assert!(state.mesh_overwrite_prompt().is_some());
    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.query_by_label("Mesh file already exists").is_some());
    let old_mesh = std::fs::read_to_string(dir.join("mesh.msh")).unwrap();
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().mesh_overwrite_prompt().is_none());
    assert!(!harness.state().is_importing_mesh());
    assert_eq!(
        std::fs::read_to_string(dir.join("mesh.msh")).unwrap(),
        old_mesh
    );
    let _ = std::fs::remove_dir_all(&dir);

    // Bundled Example conflict modal.
    let dir = temp_dir("escape-example-conflict");
    let source_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("examples");
    let destination_root = dir.join("examples");
    std::fs::create_dir_all(destination_root.join("cantilever_q4")).unwrap();
    let mut state = inline_state().with_examples_paths(&source_root, &destination_root);
    assert!(state.request_open_example("cantilever_q4"));
    assert!(state.example_conflict().is_some());
    let mut harness = ui_harness(state);
    harness.run();
    assert!(harness.query_by_label("示例目录已存在").is_some());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().example_conflict().is_none());
    assert!(harness.state().project().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
