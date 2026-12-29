use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use approx::{assert_abs_diff_eq, assert_relative_eq};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_fem::analysis::{AnalysisReport, AnalysisResult};
use rust_fem::error::FemError;
use rust_fem::io::{write_json_result, write_vtu_result};
use rust_fem_gui::app::{AppState, DiagnosticPhase, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::{CustomJob, InlineJobRunner, JobEvent, JobOutput, JobRunner};
use rust_fem_gui::results::{
    ResultField, ScaleMode, auto_deformation_scale, compute_field_values_f64, contour_color,
};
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
        "rust-fem-results-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn inline_state() -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh())
}

type PayloadSlot = Arc<Mutex<Option<Result<AnalysisResult, FemError>>>>;

fn scripted_state() -> (AppState, Arc<AtomicBool>, PayloadSlot) {
    let armed = Arc::new(AtomicBool::new(false));
    let payload = Arc::new(Mutex::new(None));
    let state = AppState::with_job_runner_and_gmsh(
        Box::new(ScriptedRunner {
            armed: Arc::clone(&armed),
            payload: Arc::clone(&payload),
        }),
        GmshConfig::without_gmsh(),
    );
    (state, armed, payload)
}

struct ScriptedRunner {
    armed: Arc<AtomicBool>,
    payload: PayloadSlot,
}

impl JobRunner for ScriptedRunner {
    fn submit(
        &mut self,
        id: u64,
        job: CustomJob,
        events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    ) {
        if self.armed.load(Ordering::SeqCst) {
            let payload = self
                .payload
                .lock()
                .unwrap()
                .take()
                .expect("scripted payload should be armed before Solve");
            let _ = events.send(JobEvent {
                id,
                output: JobOutput::Custom(Box::new(payload)),
            });
            drop(job);
        } else {
            InlineJobRunner.submit(id, job, events, cancel);
        }
    }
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

fn write_case(dir: &Path, mesh: &str, json: serde_json::Value) -> PathBuf {
    std::fs::write(dir.join("mesh.msh"), mesh).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(&case_path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
    case_path
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn solve_inline(state: &mut AppState) {
    assert!(state.solve());
    state.poll_jobs();
    assert!(!state.is_solving());
    assert!(state.has_displayable_result());
}

fn mesh_bbox_diagonal(state: &AppState) -> f64 {
    let mesh = state.project().unwrap().mesh().unwrap();
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for node in &mesh.nodes {
        for axis in 0..3 {
            min[axis] = min[axis].min(node[axis]);
            max[axis] = max[axis].max(node[axis]);
        }
    }
    ((max[0] - min[0]).powi(2) + (max[1] - min[1]).powi(2) + (max[2] - min[2]).powi(2)).sqrt()
}

fn parse_vtu_array(text: &str, name: &str) -> Vec<f64> {
    let marker = format!("Name=\"{name}\"");
    let start = text.find(&marker).expect("VTU DataArray name should exist");
    let open_end = text[start..].find('>').unwrap() + start + 1;
    let close = text[open_end..].find("</DataArray>").unwrap() + open_end;
    text[open_end..close]
        .split_whitespace()
        .map(|token| token.parse::<f64>().unwrap())
        .collect()
}

#[test]
fn results_ui_fields_deformation_scale_range_and_report_2d() {
    let dir = temp_dir("ui-2d");
    let case_path = write_case(&dir, MESH_2D, valid_case_json(true));
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    solve_inline(&mut state);

    let expected_max_disp = state
        .project()
        .unwrap()
        .analysis_result()
        .unwrap()
        .report
        .max_displacement_norm;
    let bbox = mesh_bbox_diagonal(&state);
    assert_abs_diff_eq!(
        state.effective_deformation_scale().unwrap(),
        auto_deformation_scale(bbox, expected_max_disp),
        epsilon = 1e-12
    );
    assert!(state.result_display().deformed);
    assert_eq!(
        state.result_display().field,
        ResultField::DisplacementMagnitude
    );
    assert!(!state.set_result_field(ResultField::Uz));
    let _ = state.set_result_field(ResultField::Ux);
    let _ = state.set_result_field(ResultField::DisplacementMagnitude);

    let mut harness = ui_harness(state);
    harness.run();
    harness.get_by_label("Results").click();
    harness.run();
    assert_eq!(harness.state().selection(), TreeSelection::Results);
    for label in [
        "Result Field",
        "Deformed",
        "Undeformed",
        "Scale Mode",
        "Color Range",
        "Analysis Report",
        "Nodes: 4",
        "Domain elements: 1",
        "Total DOFs: 8",
        "Free DOFs: 4",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "expected Results label '{label}'"
        );
    }
    for needle in [
        "Relative residual:",
        "Equilibrium relative error:",
        "Max displacement norm:",
        "Reaction sum:",
        "Legend: Displacement Magnitude [m]",
        "Min:",
        "Max:",
    ] {
        assert!(
            harness.query_all_by_label_contains(needle).next().is_some(),
            "expected Results label containing '{needle}'"
        );
    }
    assert!(
        harness
            .query_all_by_label_contains("Effective scale:")
            .next()
            .is_some()
    );

    // 2D field selector contains only four fields and switches the active field.
    harness.get_by_label("Result Field").click();
    harness.run();
    assert!(harness.query_all_by_label("Uz").next().is_none());
    assert!(harness.query_all_by_label("Ux").next().is_some());
    assert!(
        harness
            .query_all_by_label("Nodal von Mises")
            .next()
            .is_some()
    );
    harness
        .query_all_by_label("Nodal von Mises")
        .next()
        .unwrap()
        .click();
    harness.run();
    assert_eq!(
        harness.state().result_display().field,
        ResultField::NodalVonMises
    );
    assert!(
        harness
            .query_all_by_label_contains("Legend: Nodal von Mises [Pa]")
            .next()
            .is_some()
    );

    // Deformation/scale/range changes keep result/field revisions unchanged.
    let (result_rev, field_rev) = harness.state().result_revisions();
    harness.get_by_label("Undeformed").click();
    harness.run();
    assert!(!harness.state().result_display().deformed);
    assert_eq!(harness.state().result_revisions(), (result_rev, field_rev));

    harness.state_mut().set_result_scale_mode(ScaleMode::True);
    assert_abs_diff_eq!(
        harness.state().effective_deformation_scale().unwrap(),
        1.0,
        epsilon = 0.0
    );
    assert_eq!(harness.state().result_revisions(), (result_rev, field_rev));

    harness.state_mut().set_result_scale_mode(ScaleMode::Custom);
    harness.state_mut().set_custom_scale_text("25");
    assert_abs_diff_eq!(
        harness.state().effective_deformation_scale().unwrap(),
        25.0,
        epsilon = 0.0
    );
    assert_eq!(harness.state().result_revisions(), (result_rev, field_rev));

    harness.state_mut().set_custom_scale_text("abc");
    assert!(
        harness
            .state()
            .custom_scale_error()
            .as_deref()
            .unwrap()
            .contains("number")
    );
    assert!(harness.state().effective_deformation_scale().is_none());
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Custom scale must be a number")
            .next()
            .is_some()
    );
    harness.state_mut().set_custom_scale_text("12.5");
    assert!(harness.state().custom_scale_error().is_none());

    // Manual range validation falls back safely and Reset Auto restores auto.
    let auto_range = harness.state().active_color_range().unwrap();
    harness
        .state_mut()
        .set_result_range_mode(rust_fem_gui::results::RangeMode::Manual);
    assert!(!harness.state().result_display().manual_min_text.is_empty());
    harness.state_mut().set_manual_range_min_text("-100");
    harness.state_mut().set_manual_range_max_text("1000");
    assert_eq!(harness.state().active_color_range(), Some([-100.0, 1000.0]));
    assert_eq!(harness.state().result_revisions(), (result_rev, field_rev));
    harness.state_mut().set_manual_range_min_text("2000");
    assert!(
        harness
            .state()
            .result_range_error()
            .as_deref()
            .unwrap()
            .contains("less than")
    );
    assert_abs_diff_eq!(
        harness.state().active_color_range().unwrap()[0],
        auto_range[0],
        epsilon = 1e-12
    );
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Manual min must be less than max")
            .next()
            .is_some()
    );
    harness.get_by_label("Reset Auto").click_accesskit();
    harness.run();
    assert_eq!(
        harness.state().result_display().range_mode,
        rust_fem_gui::results::RangeMode::Auto
    );
    assert!(harness.state().result_range_error().is_none());
    assert_eq!(harness.state().active_color_range(), Some(auto_range));

    // Switching field changes field revision and keeps scale mode/range mode.
    let (_, field_rev) = harness.state().result_revisions();
    assert!(harness.state_mut().set_result_field(ResultField::Ux));
    let (new_result_rev, new_field_rev) = harness.state().result_revisions();
    assert_eq!(new_result_rev, result_rev);
    assert_eq!(new_field_rev, field_rev + 1);
    assert_eq!(
        harness.state().result_display().scale_mode,
        ScaleMode::Custom
    );
    assert_eq!(
        harness.state().result_display().range_mode,
        rust_fem_gui::results::RangeMode::Auto
    );

    // Model changes clear result/cache/viewport and disable Results controls.
    harness.state_mut().set_dirichlet_value_text(0, "0.001");
    harness.run();
    assert!(!harness.state().has_displayable_result());
    assert!(
        harness
            .state()
            .project()
            .unwrap()
            .analysis_result()
            .is_none()
    );
    assert!(harness.state().project().unwrap().result_stale());
    assert!(!harness.state().viewport().has_result());
    assert!(harness.state().active_color_range().is_none());
    assert!(!harness.state_mut().set_result_field(ResultField::Uy));
    assert!(
        harness
            .query_all_by_label_contains("Model changed — re-run Solve")
            .next()
            .is_some()
    );
    assert!(
        harness
            .get_by_label("Result Field")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .query_all_by_label_contains("Legend: Nodal von Mises")
            .next()
            .is_none()
    );

    // Reopening the project never restores a result.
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
    assert!(!harness.state().viewport().has_result());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn results_ui_3d_field_list_includes_uz_and_rejects_bad_result_integrity() {
    let dir = temp_dir("ui-3d");
    let case_path = write_case(
        &dir,
        MESH_3D,
        serde_json::json!({
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "ThreeDimensional" },
            "dirichlet": [],
            "surface_tractions": [],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0]
        }),
    );
    let (mut state, armed, payload) = scripted_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    assert_eq!(state.mesh_dim(), Some(3));
    let mut u_full = vec![0.0; 12];
    u_full[0] = 0.001;
    u_full[1] = 0.002;
    u_full[2] = 0.003;
    let valid_result = AnalysisResult {
        report: AnalysisReport {
            n_nodes: 4,
            n_elements: 1,
            n_total_dof: 12,
            n_free_dof: 12,
            relative_residual: 1e-12,
            equilibrium_rel_error: 1e-13,
            max_displacement_norm: (0.001_f64.powi(2) + 0.002_f64.powi(2) + 0.003_f64.powi(2))
                .sqrt(),
            reaction_sum: [0.0; 3],
        },
        u_full,
        reaction_forces: vec![0.0; 12],
        nodal_von_mises: vec![0.0, 10.0, 20.0, 30.0],
    };
    *payload.lock().unwrap() = Some(Ok(valid_result));
    armed.store(true, Ordering::SeqCst);
    assert!(state.solve());
    state.poll_jobs();
    assert!(state.has_displayable_result());
    assert!(state.set_result_field(ResultField::Uz));
    let uz_values = compute_field_values_f64(
        3,
        state.project().unwrap().analysis_result().unwrap(),
        ResultField::Uz,
    );
    assert_abs_diff_eq!(uz_values[0], 0.003, epsilon = 1e-15);

    let mut harness = ui_harness(state);
    harness.run();
    harness.get_by_label("Results").click();
    harness.run();
    harness.get_by_label("Result Field").click();
    harness.run();
    assert!(harness.query_all_by_label("Uz").next().is_some());
    harness.query_all_by_label("Uz").next().unwrap().click();
    harness.run();
    assert_eq!(harness.state().result_display().field, ResultField::Uz);
    assert_eq!(
        harness.state().viewport_highlight(),
        rust_fem_gui::viewport::Highlight::None
    );

    // Bad result payload: integrity guard rejects it without rendering or panicking.
    let case_2d = write_case(&dir, MESH_2D, valid_case_json(false));
    let (mut state, armed, payload) = scripted_state();
    state.open_case_at(&case_2d);
    state.poll_jobs();
    let mut bad = AnalysisResult {
        report: AnalysisReport {
            n_nodes: 4,
            n_elements: 1,
            n_total_dof: 8,
            n_free_dof: 4,
            relative_residual: 1e-12,
            equilibrium_rel_error: 1e-13,
            max_displacement_norm: 0.001,
            reaction_sum: [0.0; 3],
        },
        u_full: vec![0.0; 7],
        reaction_forces: vec![0.0; 8],
        nodal_von_mises: vec![0.0; 4],
    };
    bad.u_full.push(0.0);
    bad.u_full.pop();
    *payload.lock().unwrap() = Some(Ok(bad));
    armed.store(true, Ordering::SeqCst);
    assert!(state.solve());
    state.poll_jobs();
    assert!(!state.is_solving());
    assert!(!state.has_displayable_result());
    assert!(state.project().unwrap().analysis_result().is_none());
    assert!(!state.viewport().has_result());
    assert!(state.diagnostics().iter().any(|diagnostic| {
        diagnostic.phase == DiagnosticPhase::Solve
            && diagnostic.code.as_deref() == Some("RESULT_INTEGRITY_ERROR")
            && diagnostic.message.contains("u_full length")
    }));
    let mut harness = ui_harness(state);
    harness.run();
    harness.state_mut().select(TreeSelection::Results);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("No Analysis Result")
            .next()
            .is_some()
    );
    assert!(
        harness
            .get_by_label("Result Field")
            .accesskit_node()
            .is_disabled()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn results_workspace_sections_banner_probe_hint_and_compact_legend() {
    let dir = temp_dir("results-workspace");
    let case_path = write_case(&dir, MESH_2D, valid_case_json(false));
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    state.select(TreeSelection::Results);

    let mut harness = ui_harness(state);
    harness.run();

    // No-result state: status banner, collapsible sections, disabled controls,
    // probe hint and no legend overlay.
    assert!(
        harness
            .query_all_by_label("No Analysis Result")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label("Run Check Model / Solve")
            .next()
            .is_some()
    );
    for section in ["Display", "Probe", "Analysis Report"] {
        assert!(
            harness.query_by_label(section).is_some(),
            "expected Results section '{section}'"
        );
    }
    assert!(
        harness
            .get_by_label("Result Field")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .query_all_by_label_contains("Click a node")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Legend:")
            .next()
            .is_none()
    );

    // Solving is announced; replacing the state with a completed result turns
    // the banner ready and shows the aligned report rows.
    harness.state_mut().select(TreeSelection::Results);
    solve_inline(harness.state_mut());
    harness.run();
    assert!(
        harness
            .query_all_by_label("Analysis Result ready")
            .next()
            .is_some()
    );
    assert!(harness.query_all_by_label("Nodes: 4").next().is_some());
    assert!(
        harness
            .query_all_by_label("Domain elements: 1")
            .next()
            .is_some()
    );
    assert!(harness.query_all_by_label("Total DOFs: 8").next().is_some());
    assert!(harness.query_all_by_label("Free DOFs: 4").next().is_some());

    // Display and Analysis Report sections collapse and restore their content.
    harness.get_by_label("Display").click();
    harness.run();
    assert!(harness.query_by_label("Result Field").is_none());
    harness.get_by_label("Analysis Report").click();
    harness.run();
    assert!(harness.query_all_by_label("Total DOFs: 8").next().is_none());
    harness.get_by_label("Analysis Report").click();
    harness.run();
    assert!(harness.query_all_by_label("Total DOFs: 8").next().is_some());
    harness.get_by_label("Display").click();
    harness.run();
    assert!(harness.query_by_label("Result Field").is_some());

    // Compact legend keeps field/unit, min/max, deformation scale and the
    // clickable Min/Max node controls without duplicating report rows.
    assert!(
        harness
            .query_all_by_label_contains("Legend: Displacement Magnitude [m]")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Deformation scale:")
            .next()
            .is_some()
    );
    let (min_node, max_node) = harness.state().result_extrema().unwrap();
    let max_label = format!("Max node: {max_node} (0-based)");
    let min_label = format!("Min node: {min_node} (0-based)");
    assert!(harness.query_by_label(&max_label).is_some());
    assert!(harness.query_by_label(&min_label).is_some());
    assert_eq!(harness.query_all_by_label("Analysis Report").count(), 1);
    assert_eq!(harness.query_all_by_label("Total DOFs: 8").count(), 1);

    harness.get_by_label(&max_label).click();
    harness.run();
    assert_eq!(harness.state().result_probe_node(), Some(max_node));
    assert!(harness.query_all_by_label("Node Probe").next().is_some());
    assert!(
        harness
            .query_all_by_label_contains(&format!("Node {max_node} (0-based)"))
            .next()
            .is_some()
    );

    // Stale result: warning banner, disabled controls, probe hint, no legend.
    harness.state_mut().set_dirichlet_value_text(0, "0.001");
    harness.run();
    assert!(
        harness
            .query_all_by_label("No Analysis Result")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label("Model changed — re-run Solve")
            .next()
            .is_some()
    );
    assert!(
        harness
            .get_by_label("Result Field")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .query_all_by_label_contains("Click a node")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Legend:")
            .next()
            .is_none()
    );
    assert_eq!(harness.query_all_by_label("Node Probe").count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn results_fields_match_vtu_json_exports_and_auto_scale() {
    let dir = temp_dir("cross-validate");
    let case_path = write_case(&dir, MESH_2D, valid_case_json(false));
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    solve_inline(&mut state);

    let mesh = state.project().unwrap().mesh().unwrap().clone();
    let result = state.project().unwrap().analysis_result().unwrap().clone();
    let vtu_path = dir.join("cross.vtu");
    let json_path = dir.join("cross.json");
    write_vtu_result(&vtu_path, &mesh, &result).unwrap();
    write_json_result(&json_path, &result).unwrap();

    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    let json_u: Vec<f64> = json["u_full"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_f64().unwrap())
        .collect();
    assert_eq!(json_u.len(), result.u_full.len());
    for (actual, expected) in json_u.iter().zip(result.u_full.iter()) {
        assert_abs_diff_eq!(actual, expected, epsilon = 1e-15);
    }

    let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
    let vtu_disp = parse_vtu_array(&vtu_text, "Displacement");
    let vtu_vm = parse_vtu_array(&vtu_text, "NodalVonMises");
    assert_eq!(vtu_disp.len(), mesh.nodes.len() * 3);
    assert_eq!(vtu_vm.len(), mesh.nodes.len());
    for (node, value) in vtu_vm.iter().enumerate() {
        assert_relative_eq!(result.nodal_von_mises[node], *value, max_relative = 1e-12);
    }
    let computed_vm = compute_field_values_f64(2, &result, ResultField::NodalVonMises);
    for (node, value) in computed_vm.iter().enumerate() {
        assert_relative_eq!(vtu_vm[node], *value, max_relative = 1e-12);
    }
    let magnitude = compute_field_values_f64(2, &result, ResultField::DisplacementMagnitude);
    let max_from_magnitude = magnitude.iter().copied().fold(0.0_f64, f64::max);
    assert_relative_eq!(
        result.report.max_displacement_norm,
        max_from_magnitude,
        max_relative = 1e-12
    );
    for node in 0..mesh.nodes.len() {
        let expected_x = json_u[node * 2];
        let expected_y = json_u[node * 2 + 1];
        assert_relative_eq!(
            vtu_disp[node * 3],
            expected_x,
            max_relative = 1e-12,
            epsilon = 1e-15
        );
        assert_relative_eq!(
            vtu_disp[node * 3 + 1],
            expected_y,
            max_relative = 1e-12,
            epsilon = 1e-15
        );
        assert_abs_diff_eq!(vtu_disp[node * 3 + 2], 0.0, epsilon = 1e-15);
    }
    let bbox = mesh_bbox_diagonal(&state);
    let auto_scale = 0.1 * bbox / max_from_magnitude;
    assert_relative_eq!(
        state.effective_deformation_scale().unwrap(),
        auto_scale,
        max_relative = 1e-12
    );
    let range = state.active_color_range().unwrap();
    let min_magnitude = magnitude.iter().copied().fold(f64::INFINITY, f64::min);
    assert_relative_eq!(
        range[0],
        min_magnitude,
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    assert_relative_eq!(
        range[1],
        max_from_magnitude,
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    // Palette endpoints are the documented linear blue/red stops.
    assert_eq!(contour_color(0.0), [0.0, 0.0, 1.0]);
    assert_eq!(contour_color(1.0), [1.0, 0.0, 0.0]);
    let _ = std::fs::remove_dir_all(&dir);
}
