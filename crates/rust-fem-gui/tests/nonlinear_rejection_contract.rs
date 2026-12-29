use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rust_fem_gui::app::{AppState, DiagnosticSeverity};
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::InlineJobRunner;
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
$Nodes
4
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 0.0 1.0 0.0
4 0.0 0.0 1.0
$EndNodes
$Elements
1
1 4 2 10 1 1 2 3 4
$EndElements
"#;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-nonlinear-reject-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn inline_state() -> AppState {
    AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh())
}

fn ui_harness(state: AppState) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state)
}

fn snapshot_dir(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&current)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = path.strip_prefix(dir).unwrap().to_path_buf();
                out.insert(relative, std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

fn write_linear_project(dir: &Path) -> PathBuf {
    std::fs::write(dir.join("mesh.msh"), MESH_2D).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(
        &case_path,
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
            "dirichlet": [{ "group": "left", "components": [0, 1] }],
            "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0],
            "output_vtu": "linear_out.vtu",
            "output_json": "linear_out.json"
        }"#,
    )
    .unwrap();
    case_path
}

fn write_case(dir: &Path, name: &str, mesh: &str, json: &str) -> PathBuf {
    std::fs::write(dir.join("mesh.msh"), mesh).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, json).unwrap();
    path
}

fn last_error_containing(state: &AppState, needle: &str) -> String {
    state
        .diagnostics()
        .iter()
        .rev()
        .find(|diagnostic| {
            diagnostic.severity == DiagnosticSeverity::Error && diagnostic.message.contains(needle)
        })
        .map(|diagnostic| diagnostic.message.clone())
        .unwrap_or_else(|| panic!("expected error diagnostic containing '{needle}'"))
}

#[test]
fn opening_nonlinear_cases_shows_cli_diagnostic_and_preserves_current_project() {
    let dir = temp_dir("preserve");
    let project_dir = dir.join("project");
    std::fs::create_dir_all(&project_dir).unwrap();
    let linear_case = write_linear_project(&project_dir);

    let mut state = inline_state();
    state.open_case_at(&linear_case);
    state.poll_jobs();
    assert!(state.project().is_some());
    assert!(state.solve());
    state.poll_jobs();
    assert!(state.has_displayable_result());

    let project_before = state.project().unwrap();
    let case_before = project_before.case_path().to_path_buf();
    let config_before = project_before.config().clone();
    let mesh_before = project_before.mesh().unwrap().clone();
    let result_before = project_before.analysis_result().cloned();
    let selection_before = state.selection();
    let youngs_before = state.material_editor().youngs_modulus_text().to_string();
    let poisson_before = state.material_editor().poisson_ratio_text().to_string();
    assert!(result_before.is_some());

    let j2_dir = dir.join("j2");
    std::fs::create_dir_all(&j2_dir).unwrap();
    let j2_case = write_case(
        &j2_dir,
        "case.json",
        MESH_2D,
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "J2Plasticity",
                "youngs_modulus": 2.0e11,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain",
                "yield_stress": 2.5e8,
                "hardening_modulus": 1.0e9
            },
            "dirichlet": [{ "group": "left", "components": [0, 1] }],
            "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0],
            "output_vtu": "j2_out.vtu",
            "output_json": "j2_out.json",
            "nonlinear": { "initial_increment": 0.1, "max_steps": 1000 }
        }"#,
    );

    let neo_dir = dir.join("neo");
    std::fs::create_dir_all(&neo_dir).unwrap();
    let neo_case = write_case(
        &neo_dir,
        "case.json",
        MESH_3D,
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "NeoHookean",
                "youngs_modulus": 1.0e6,
                "poisson_ratio": 0.45,
                "kind": "ThreeDimensional"
            },
            "dirichlet": [{ "node": 0, "components": [0, 1, 2] }],
            "surface_tractions": [],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0],
            "output_vtu": "neo_out.vtu",
            "output_json": "neo_out.json"
        }"#,
    );

    for (label, case_path, model) in [
        ("J2Plasticity", &j2_case, "J2Plasticity"),
        ("NeoHookean", &neo_case, "NeoHookean"),
    ] {
        let rejected_dir = case_path.parent().unwrap();
        let disk_before = snapshot_dir(rejected_dir);

        state.open_case_at(case_path);
        state.poll_jobs();

        assert!(
            !state.is_loading_mesh(),
            "{label}: rejection must not load a Mesh"
        );
        assert_eq!(
            snapshot_dir(rejected_dir),
            disk_before,
            "{label}: rejected file and directory must remain byte-for-byte untouched"
        );
        assert!(!rejected_dir.join("j2_out.vtu").exists());
        assert!(!rejected_dir.join("j2_out.json").exists());
        assert!(!rejected_dir.join("neo_out.vtu").exists());
        assert!(!rejected_dir.join("neo_out.json").exists());

        let project = state.project().unwrap();
        assert_eq!(
            project.case_path(),
            case_before,
            "{label}: case path changed"
        );
        assert_eq!(project.config(), &config_before, "{label}: config changed");
        assert_eq!(project.mesh(), Some(&mesh_before), "{label}: mesh changed");
        assert_eq!(
            project.analysis_result(),
            result_before.as_ref(),
            "{label}: result changed"
        );
        assert!(!project.is_dirty(), "{label}: current project became dirty");
        assert!(state.has_displayable_result());
        assert_eq!(state.selection(), selection_before);
        assert_eq!(state.material_editor().youngs_modulus_text(), youngs_before);
        assert_eq!(state.material_editor().poisson_ratio_text(), poisson_before);

        let message = last_error_containing(&state, model);
        assert!(
            message.contains("nonlinear"),
            "{label}: diagnostic should identify nonlinear rejection, got: {message}"
        );
        assert!(
            message.contains("CLI"),
            "{label}: diagnostic should suggest the CLI, got: {message}"
        );
    }

    let mut harness = ui_harness(state);
    harness.run();
    harness.get_by_label("Diagnostics Drawer").click();
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("use the rust-fem CLI")
            .next()
            .is_some(),
        "rejection diagnostic should be visible in the Diagnostics Drawer"
    );
    assert!(
        harness
            .query_all_by_label_contains("J2Plasticity")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("NeoHookean")
            .next()
            .is_some()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_nonlinear_case_without_project_keeps_none_and_reports_diagnostic() {
    let dir = temp_dir("no-project");
    let j2_case = write_case(
        &dir,
        "j2.json",
        MESH_2D,
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "J2Plasticity",
                "youngs_modulus": 2.0e11,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain",
                "yield_stress": 2.5e8,
                "hardening_modulus": 1.0e9
            }
        }"#,
    );
    let disk_before = snapshot_dir(&dir);

    let mut state = inline_state();
    state.request_open_case(&j2_case);
    state.poll_jobs();

    assert!(state.project().is_none());
    assert!(!state.is_loading_mesh());
    assert_eq!(snapshot_dir(&dir), disk_before);
    let message = last_error_containing(&state, "J2Plasticity");
    assert!(message.contains("CLI"), "got: {message}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn request_open_nonlinear_case_with_dirty_project_rejects_before_prompt_or_save() {
    let dir = temp_dir("dirty");
    let project_dir = dir.join("project");
    std::fs::create_dir_all(&project_dir).unwrap();
    let linear_case = write_linear_project(&project_dir);

    let mut state = inline_state();
    state.open_case_at(&linear_case);
    state.poll_jobs();
    state.set_youngs_modulus_text("205000000000");
    assert!(state.is_dirty());

    let config_before = state.project().unwrap().config().clone();
    let linear_disk_before = snapshot_dir(&project_dir);

    let neo_dir = dir.join("neo");
    std::fs::create_dir_all(&neo_dir).unwrap();
    let neo_case = write_case(
        &neo_dir,
        "case.json",
        MESH_3D,
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "NeoHookean",
                "youngs_modulus": 1.0e6,
                "poisson_ratio": 0.45,
                "kind": "ThreeDimensional"
            }
        }"#,
    );
    let neo_disk_before = snapshot_dir(&neo_dir);

    state.request_open_case(&neo_case);
    state.poll_jobs();

    assert!(
        state.dirty_prompt().is_none(),
        "nonlinear rejection must happen before the unsaved-changes prompt"
    );
    assert!(!state.is_loading_mesh());
    assert!(state.is_dirty());
    let project = state.project().unwrap();
    assert_eq!(project.case_path(), linear_case);
    assert_eq!(project.config(), &config_before);
    assert_eq!(
        snapshot_dir(&project_dir),
        linear_disk_before,
        "current project must not be saved while rejecting the target case"
    );
    assert_eq!(snapshot_dir(&neo_dir), neo_disk_before);
    let message = last_error_containing(&state, "NeoHookean");
    assert!(message.contains("CLI"), "got: {message}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explicit_linear_elastic_model_still_opens_solves_and_round_trips() {
    let dir = temp_dir("linear-explicit");
    std::fs::write(dir.join("mesh.msh"), MESH_2D).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(
        &case_path,
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "LinearElastic",
                "youngs_modulus": 2.0e11,
                "poisson_ratio": 0.3,
                "kind": "PlaneStress"
            },
            "dirichlet": [{ "group": "left", "components": [0, 1] }],
            "surface_tractions": [{ "group": "right", "traction": [0.0, -1000000.0, 0.0] }],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0],
            "output_vtu": "linear_out.vtu",
            "output_json": "linear_out.json"
        }"#,
    )
    .unwrap();

    let mut state = inline_state();
    state.open_case_at(&case_path);
    state.poll_jobs();

    assert!(state.project().is_some());
    assert!(state.mesh_dim() == Some(2));
    assert!(state.check_model());
    assert!(state.solve());
    state.poll_jobs();
    assert!(state.has_displayable_result());

    state.save().unwrap();
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&case_path).unwrap()).unwrap();
    assert!(saved["material"].get("model").is_none());
    assert_eq!(saved["material"]["kind"], "PlaneStress");
    assert_eq!(saved["dirichlet"][0]["group"], "left");
    assert_eq!(saved["surface_tractions"][0]["group"], "right");
    assert_eq!(saved["body_force"], serde_json::json!([0.0, 0.0, 0.0]));

    let _ = std::fs::remove_dir_all(&dir);
}
