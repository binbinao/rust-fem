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

const MESH_SHELL: &str = r#"$MeshFormat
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
        "rust-fem-shell-reject-{tag}-{}-{nanos}",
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

fn write_shell_case(
    dir: &Path,
    name: &str,
    shell_kind: bool,
    include_shell_block: bool,
) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("mesh.msh"), MESH_SHELL).unwrap();
    let kind = if shell_kind { "Shell" } else { "PlaneStrain" };
    let shell_block = if include_shell_block {
        r#",
            "shell": { "thickness": 0.01, "pressure": 1000.0 }"#
    } else {
        ""
    };
    let json = format!(
        r#"{{
            "mesh_path": "mesh.msh",
            "material": {{
                "youngs_modulus": 2.0e11,
                "poisson_ratio": 0.3,
                "kind": "{kind}"
            }}{shell_block},
            "dirichlet": [{{ "group": "left", "components": [0, 1, 2, 3, 4, 5] }}],
            "surface_tractions": [],
            "nodal_forces": [],
            "body_force": [0.0, 0.0, 0.0],
            "output_vtu": "shell_out.vtu",
            "output_json": "shell_out.json"
        }}"#
    );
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
fn opening_shell_cases_shows_cli_diagnostic_and_preserves_current_project() {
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

    for (label, shell_kind, include_shell_block) in [
        ("shell-kind-and-config", true, true),
        ("shell-config-only", false, true),
        ("shell-kind-only", true, false),
    ] {
        let shell_dir = dir.join(label);
        let shell_case = write_shell_case(&shell_dir, "case.json", shell_kind, include_shell_block);
        let disk_before = snapshot_dir(&shell_dir);

        state.open_case_at(&shell_case);
        state.poll_jobs();

        assert!(
            !state.is_loading_mesh(),
            "{label}: rejection must not load a Mesh"
        );
        assert_eq!(
            snapshot_dir(&shell_dir),
            disk_before,
            "{label}: rejected file and directory must remain byte-for-byte untouched"
        );
        assert!(!shell_dir.join("shell_out.vtu").exists());
        assert!(!shell_dir.join("shell_out.json").exists());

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

        let message = last_error_containing(&state, "desktop GUI");
        assert!(
            message.contains("shell") && message.contains("Shell"),
            "{label}: diagnostic should identify shell rejection, got: {message}"
        );
        assert!(
            message.contains("rust-fem CLI"),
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
            .query_all_by_label_contains("shell configuration")
            .next()
            .is_some()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_shell_case_without_project_keeps_none_and_reports_diagnostic() {
    let dir = temp_dir("no-project");
    let shell_case = write_shell_case(&dir, "shell.json", true, true);
    let disk_before = snapshot_dir(&dir);

    let mut state = inline_state();
    state.request_open_case(&shell_case);
    state.poll_jobs();

    assert!(state.project().is_none());
    assert!(!state.is_loading_mesh());
    assert_eq!(snapshot_dir(&dir), disk_before);
    let message = last_error_containing(&state, "desktop GUI");
    assert!(message.contains("rust-fem CLI"), "got: {message}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn request_open_shell_case_with_dirty_project_rejects_before_prompt_or_save() {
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

    let shell_dir = dir.join("shell");
    let shell_case = write_shell_case(&shell_dir, "case.json", true, true);
    let shell_disk_before = snapshot_dir(&shell_dir);

    state.request_open_case(&shell_case);
    state.poll_jobs();

    assert!(
        state.dirty_prompt().is_none(),
        "shell rejection must happen before the unsaved-changes prompt"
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
    assert_eq!(snapshot_dir(&shell_dir), shell_disk_before);
    let message = last_error_containing(&state, "desktop GUI");
    assert!(message.contains("rust-fem CLI"), "got: {message}");

    let _ = std::fs::remove_dir_all(&dir);
}
