use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use approx::{assert_abs_diff_eq, assert_relative_eq};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rust_fem::analysis::{AnalysisReport, AnalysisResult};
use rust_fem::error::FemError;
use rust_fem_gui::app::{AppState, TreeSelection};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::{CustomJob, InlineJobRunner, JobEvent, JobOutput, JobRunner};
use rust_fem_gui::results::{ResultField, compute_field_values_f64, format_result_value};
use rust_fem_gui::ui;
use rust_fem_gui::viewport::Highlight;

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
        "rust-fem-node-probe-{tag}-{}-{nanos}",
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

#[test]
fn node_probe_2d_ui_click_legend_extrema_blank_clear_and_stale() {
    let dir = temp_dir("2d");
    let case_path = write_case(&dir, MESH_2D, valid_case_json());
    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();
    solve_inline(&mut state);
    state.viewport_mut().fit_view([800.0, 600.0]);
    state.select(TreeSelection::Results);
    assert_eq!(
        state.result_display().field,
        ResultField::DisplacementMagnitude
    );

    let result = state.project().unwrap().analysis_result().unwrap().clone();
    let mesh = state.project().unwrap().mesh().unwrap().clone();
    let magnitude = compute_field_values_f64(2, &result, ResultField::DisplacementMagnitude);
    let ux = compute_field_values_f64(2, &result, ResultField::Ux);
    let mut min_node = 0;
    let mut max_node = 0;
    for (node, &value) in magnitude.iter().enumerate() {
        if value < magnitude[min_node] {
            min_node = node;
        }
        if value > magnitude[max_node] {
            max_node = node;
        }
    }
    assert_eq!(state.result_extrema(), Some((min_node, max_node)));
    assert_ne!(min_node, max_node);

    // A constrained node reports its nonzero reaction force.
    assert!(state.select_result_node(3));
    let constrained_probe = state.result_probe_info().unwrap();
    assert!(
        constrained_probe.reaction[0].abs() + constrained_probe.reaction[1].abs() > 1e-6,
        "constrained node reaction should be nonzero: {:?}",
        constrained_probe.reaction
    );

    // Viewport pick uses the current displayed (deformed) node position.
    let picked_node = 2;
    let screen = state
        .viewport()
        .project_result_node(picked_node, [800.0, 600.0])
        .unwrap();
    assert_eq!(
        state.pick_results_viewport(screen, [800.0, 600.0]),
        Some(picked_node)
    );
    assert_eq!(state.result_probe_node(), Some(picked_node));
    let probe = state.result_probe_info().unwrap();
    assert_eq!(probe.node, picked_node);
    assert_eq!(probe.coordinates, mesh.nodes[picked_node]);
    let base = picked_node * 2;
    assert_abs_diff_eq!(probe.displacement[0], result.u_full[base], epsilon = 1e-15);
    assert_abs_diff_eq!(
        probe.displacement[1],
        result.u_full[base + 1],
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(probe.displacement[2], 0.0, epsilon = 0.0);
    assert_relative_eq!(
        probe.displacement_magnitude,
        magnitude[picked_node],
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(
        probe.nodal_von_mises,
        result.nodal_von_mises[picked_node],
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(
        probe.reaction[0],
        result.reaction_forces[base],
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(
        probe.reaction[1],
        result.reaction_forces[base + 1],
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(probe.reaction[0], 0.0, epsilon = 1e-15);
    assert_abs_diff_eq!(probe.reaction[1], 0.0, epsilon = 1e-15);
    assert_eq!(probe.current_field, ResultField::DisplacementMagnitude);
    assert_relative_eq!(
        probe.current_value,
        magnitude[picked_node],
        max_relative = 1e-12,
        epsilon = 1e-15
    );

    let mut harness = ui_harness(state);
    harness.run();
    for label in [
        "Node Probe".to_string(),
        format!("Node {picked_node} (0-based)"),
        format!(
            "Coordinates: X = {}, Y = {}",
            format_result_value(probe.coordinates[0]),
            format_result_value(probe.coordinates[1])
        ),
        format!(
            "Displacement: X = {}, Y = {}",
            format_result_value(probe.displacement[0]),
            format_result_value(probe.displacement[1])
        ),
        format!(
            "Reaction: X = {}, Y = {}",
            format_result_value(probe.reaction[0]),
            format_result_value(probe.reaction[1])
        ),
        format!(
            "Current field (Displacement Magnitude): {} m",
            format_result_value(probe.current_value)
        ),
    ] {
        assert!(
            harness.query_all_by_label(&label).next().is_some(),
            "expected 2D probe label '{label}'"
        );
    }
    for label in ["Displacement magnitude:", "Nodal von Mises:"] {
        assert!(
            harness.query_all_by_label_contains(label).next().is_some(),
            "expected probe label containing '{label}'"
        );
    }
    let max_label = format!("Max node: {max_node} (0-based)");
    let min_label = format!("Min node: {min_node} (0-based)");
    assert!(harness.query_all_by_label(&max_label).next().is_some());
    assert!(harness.query_all_by_label(&min_label).next().is_some());
    harness.get_by_label(&max_label).click();
    harness.run();
    assert_eq!(harness.state().result_probe_node(), Some(max_node));
    assert_eq!(
        harness.state().viewport_highlight(),
        Highlight::Node(max_node)
    );
    let max_probe = harness.state().result_probe_info().unwrap();
    assert_eq!(max_probe.node, max_node);
    assert_relative_eq!(
        max_probe.current_value,
        magnitude[max_node],
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    assert!(
        harness
            .query_all_by_label_contains(&format!("Node {max_node} (0-based)"))
            .next()
            .is_some()
    );

    // Switching the field refreshes the probe value from the cached field.
    assert!(harness.state_mut().set_result_field(ResultField::Ux));
    harness.run();
    let ux_probe = harness.state().result_probe_info().unwrap();
    assert_eq!(ux_probe.node, max_node);
    assert_eq!(ux_probe.current_field, ResultField::Ux);
    assert_abs_diff_eq!(ux_probe.current_value, ux[max_node], epsilon = 1e-15);
    assert!(
        harness
            .query_all_by_label_contains("Current field (Ux):")
            .next()
            .is_some()
    );

    let (ux_min_node, ux_max_node) = harness.state().result_extrema().unwrap();
    let ux_min_label = format!("Min node: {ux_min_node} (0-based)");
    harness.get_by_label(&ux_min_label).click();
    harness.run();
    assert_eq!(harness.state().result_probe_node(), Some(ux_min_node));
    let min_probe = harness.state().result_probe_info().unwrap();
    assert_eq!(min_probe.node, ux_min_node);
    assert_abs_diff_eq!(min_probe.current_value, ux[ux_min_node], epsilon = 1e-15);

    // Clicking empty viewport space clears the probe without clearing results.
    assert_eq!(
        harness
            .state_mut()
            .pick_results_viewport([1.0, 1.0], [800.0, 600.0]),
        None
    );
    assert_eq!(harness.state().result_probe_node(), None);
    assert!(harness.state().result_probe_info().is_none());
    assert_eq!(harness.state().viewport_highlight(), Highlight::None);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Node Probe")
            .next()
            .is_none()
    );
    assert!(
        harness
            .query_all_by_label(&format!("Max node: {ux_max_node} (0-based)"))
            .next()
            .is_some()
    );
    // The generic viewport pick command also routes to Result node picking
    // while Results view is selected.
    assert_eq!(
        harness.state_mut().pick_viewport(screen, [800.0, 600.0]),
        None
    );
    assert_eq!(harness.state().result_probe_node(), Some(picked_node));
    assert!(
        harness
            .state_mut()
            .pick_results_viewport([1.0, 1.0], [800.0, 600.0])
            .is_none()
    );
    assert_eq!(harness.state().result_probe_node(), None);

    // Stale / no-result state disables node probe and Max/Min positioning.
    harness.state_mut().set_dirichlet_value_text(0, "0.001");
    harness.run();
    assert!(!harness.state().has_displayable_result());
    assert!(harness.state().result_probe_node().is_none());
    assert!(harness.state().result_probe_info().is_none());
    assert!(harness.state().result_extrema().is_none());
    assert!(!harness.state_mut().select_result_node(1));
    assert_eq!(
        harness
            .state_mut()
            .pick_results_viewport(screen, [800.0, 600.0]),
        None
    );
    assert_eq!(harness.state().viewport_highlight(), Highlight::None);
    assert!(
        harness
            .query_all_by_label_contains("Max node:")
            .next()
            .is_none()
    );
    assert!(
        harness
            .query_all_by_label_contains("Node Probe")
            .next()
            .is_none()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn node_probe_3d_shows_xyz_and_uz_current_field() {
    let dir = temp_dir("3d");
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
    state.select(TreeSelection::Results);
    assert!(state.select_result_node(0));
    let probe = state.result_probe_info().unwrap();
    assert_eq!(probe.node, 0);
    assert_abs_diff_eq!(probe.displacement[0], 0.001, epsilon = 1e-15);
    assert_abs_diff_eq!(probe.displacement[1], 0.002, epsilon = 1e-15);
    assert_abs_diff_eq!(probe.displacement[2], 0.003, epsilon = 1e-15);
    assert_abs_diff_eq!(
        probe.displacement_magnitude,
        (0.001_f64.powi(2) + 0.002_f64.powi(2) + 0.003_f64.powi(2)).sqrt(),
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(probe.reaction[2], 0.0, epsilon = 0.0);
    assert_eq!(probe.current_field, ResultField::Uz);
    assert_abs_diff_eq!(probe.current_value, 0.003, epsilon = 1e-15);

    let mut harness = ui_harness(state);
    harness.run();
    for label in [
        "Node Probe",
        "Node 0 (0-based)",
        "Coordinates: X = 0, Y = 0, Z = 0",
        "Displacement: X = 1.000000e-3, Y = 2.000000e-3, Z = 3.000000e-3",
        "Displacement magnitude:",
        "Nodal von Mises: 0 Pa",
        "Reaction: X = 0, Y = 0, Z = 0",
        "Current field (Uz): 3.000000e-3 m",
    ] {
        assert!(
            harness.query_all_by_label_contains(label).next().is_some(),
            "expected 3D probe label containing '{label}'"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
