//! Integration tests for linear Quad4 MITC4 shell static solves, constraints,
//! loads, reactions, CLI dispatch, and failure/no-partial-output behavior.

use std::path::{Path, PathBuf};
use std::process::Command;

use approx::{assert_abs_diff_eq, assert_relative_eq};
use rust_fem::analysis::ShellStaticAnalysis;
use rust_fem::error::FemError;
use rust_fem::io::{CaseConfig, DirichletSpec, MaterialSpec, NodalForceSpec, ShellConfig};
use rust_fem::material::{ElasticityKind, MaterialModel};
use rust_fem::mesh::{Cell, CellType, Mesh, PhysicalGroup, structured_quad};

const E: f64 = 200.0e9;
const NU: f64 = 0.3;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-shell-solver-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn shell_material() -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::LinearElastic,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind: ElasticityKind::Shell,
        yield_stress: None,
        hardening_modulus: None,
    }
}

fn shell_case(thickness: f64, pressure: f64) -> CaseConfig {
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: shell_material(),
        dirichlet: vec![DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0, 1, 2, 3, 4, 5],
            value: Some(0.0),
        }],
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear: None,
        fracture: None,
        shell: Some(ShellConfig {
            thickness,
            pressure,
        }),
        contact: None,
    }
}

fn vtu_data_array(text: &str, name: &str) -> Vec<f64> {
    let marker = format!("Name=\"{name}\"");
    let array_start = text.find(&marker).expect("VTU array present");
    let content_start = text[array_start..]
        .find('>')
        .map(|i| array_start + i + 1)
        .unwrap();
    let content_end = text[content_start..]
        .find("</DataArray>")
        .map(|i| content_start + i)
        .unwrap();
    text[content_start..content_end]
        .split_whitespace()
        .map(|s| s.parse::<f64>().unwrap())
        .collect()
}

/// Structured 2x2 plate mapped onto the vertical x-z plane (x, 0, y), so the
/// right-hand-rule element normal is `-y`. This exercises shell local frames
/// that are not aligned with the global x-y plane.
fn vertical_shell_plate() -> Mesh {
    let mut mesh = structured_quad(2, 2, 1.0, 1.0, false);
    for node in &mut mesh.nodes {
        let (x, y, _) = (node[0], node[1], node[2]);
        *node = [x, 0.0, y];
    }
    mesh
}

#[test]
fn clamped_cantilever_shell_tip_force_balances_and_recovers_6dof_results() {
    let mesh = structured_quad(4, 2, 4.0, 1.0, false);
    let n_nodes = mesh.nodes.len();
    let n_elements = mesh.domain_cells().len();
    assert_eq!(n_nodes, 15);
    assert_eq!(n_elements, 8);
    let left_nodes = [0usize, 5, 10];
    let tip_node = 14usize;

    let dir = temp_dir("cantilever");
    let mut cfg = shell_case(0.05, 0.0);
    cfg.nodal_forces = vec![NodalForceSpec {
        node: tip_node,
        force: [0.0, 0.0, -10.0],
    }];
    cfg.output_vtu = Some(dir.join("cannot_be_written_by_solve.vtu"));
    cfg.output_json = Some(dir.join("cannot_be_written_by_solve.json"));

    let result = ShellStaticAnalysis::solve(&mesh, &cfg).unwrap();
    assert!(
        !cfg.output_vtu.as_ref().unwrap().exists(),
        "solve must not write VTU output"
    );
    assert!(
        !cfg.output_json.as_ref().unwrap().exists(),
        "solve must not write JSON output"
    );
    result.validate_contract().unwrap();

    assert_eq!(result.report.n_nodes, n_nodes);
    assert_eq!(result.report.n_elements, n_elements);
    assert_eq!(result.report.n_total_dof, 6 * n_nodes);
    assert_eq!(result.report.n_free_dof, 6 * n_nodes - 6 * left_nodes.len());
    assert_eq!(result.u_full.len(), 6 * n_nodes);
    assert_eq!(result.reaction_forces.len(), 6 * n_nodes);
    assert!(result.report.relative_residual < 1e-10);
    assert!(result.report.equilibrium_rel_error < 1e-10);
    assert!(result.u_full.iter().all(|v| v.is_finite()));
    assert!(result.reaction_forces.iter().all(|v| v.is_finite()));

    assert_abs_diff_eq!(result.report.reaction_sum[0], 0.0, epsilon = 1e-6);
    assert_abs_diff_eq!(result.report.reaction_sum[1], 0.0, epsilon = 1e-6);
    assert_relative_eq!(
        result.report.reaction_sum[2],
        10.0,
        max_relative = 1e-9,
        epsilon = 1e-6
    );

    for &node in &left_nodes {
        for comp in 0..6 {
            assert_abs_diff_eq!(result.u_full[6 * node + comp], 0.0, epsilon = 1e-15);
        }
    }
    assert!(
        result.u_full[6 * tip_node + 2] < -1e-9,
        "downward tip force should produce negative z displacement, got {}",
        result.u_full[6 * tip_node + 2]
    );
    assert!(
        result.u_full[6 * tip_node + 4].abs() > 1e-12,
        "bending should produce a nonzero tip rotation"
    );

    for node in 0..n_nodes {
        if left_nodes.contains(&node) {
            continue;
        }
        for comp in 0..6 {
            assert_abs_diff_eq!(
                result.reaction_forces[6 * node + comp],
                0.0,
                epsilon = 1e-15
            );
        }
    }

    let expected_max = (0..n_nodes)
        .map(|node| {
            let base = 6 * node;
            (result.u_full[base].powi(2)
                + result.u_full[base + 1].powi(2)
                + result.u_full[base + 2].powi(2))
            .sqrt()
        })
        .fold(0.0_f64, f64::max);
    assert_relative_eq!(
        result.report.max_displacement_norm,
        expected_max,
        max_relative = 1e-12,
        epsilon = 1e-30
    );

    // `run` writes both outputs only after solving.
    ShellStaticAnalysis::run(&mesh, &cfg).unwrap();
    assert!(cfg.output_vtu.as_ref().unwrap().exists());
    assert!(cfg.output_json.as_ref().unwrap().exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pressure_on_vertical_shell_plate_follows_element_normal_and_balances() {
    let mesh = vertical_shell_plate();
    let n_nodes = mesh.nodes.len();
    let left_nodes = [0usize, 3, 6];
    let cfg = shell_case(0.02, 100.0);
    assert_eq!(mesh.domain_cells().len(), 4);

    let result = ShellStaticAnalysis::solve(&mesh, &cfg).unwrap();
    assert!(result.report.relative_residual < 1e-10);
    assert!(result.report.equilibrium_rel_error < 1e-10);

    // The mapped plate lies in x-z with right-hand normal -y, so positive
    // pressure pushes along -y over area 1.0.
    assert_abs_diff_eq!(result.report.reaction_sum[0], 0.0, epsilon = 1e-6);
    assert_relative_eq!(
        result.report.reaction_sum[1],
        100.0,
        max_relative = 1e-9,
        epsilon = 1e-6
    );
    assert_abs_diff_eq!(result.report.reaction_sum[2], 0.0, epsilon = 1e-6);

    for node in 0..n_nodes {
        if left_nodes.contains(&node) {
            assert_abs_diff_eq!(result.u_full[6 * node + 1], 0.0, epsilon = 1e-15);
        } else {
            assert!(
                result.u_full[6 * node + 1] < -1e-12,
                "pressure along -y should bend free nodes toward -y"
            );
        }
    }
}

#[test]
fn group_and_node_dirichlet_targets_match_and_support_rotation_components() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let tip_node = 8usize;
    let left_nodes = [0usize, 3, 6];

    let mut group_cfg = shell_case(0.02, 0.0);
    group_cfg.nodal_forces = vec![NodalForceSpec {
        node: tip_node,
        force: [0.0, 0.0, -5.0],
    }];
    let group_result = ShellStaticAnalysis::solve(&mesh, &group_cfg).unwrap();

    let mut node_cfg = group_cfg.clone();
    node_cfg.dirichlet = left_nodes
        .iter()
        .map(|&node| DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![0, 1, 2, 3, 4, 5],
            value: Some(0.0),
        })
        .collect();
    let node_result = ShellStaticAnalysis::solve(&mesh, &node_cfg).unwrap();

    assert_eq!(
        group_result.report.n_free_dof,
        node_result.report.n_free_dof
    );
    for (a, b) in group_result.u_full.iter().zip(node_result.u_full.iter()) {
        assert_relative_eq!(a, b, max_relative = 1e-12, epsilon = 1e-15);
    }
    for (a, b) in group_result
        .reaction_forces
        .iter()
        .zip(node_result.reaction_forces.iter())
    {
        assert_relative_eq!(a, b, max_relative = 1e-11, epsilon = 1e-9);
    }

    // Node-targeted rotational component 5 accepts a nonzero prescribed value.
    let mut rotation_cfg = shell_case(0.02, 0.0);
    rotation_cfg.dirichlet.push(DirichletSpec {
        group: None,
        node: Some(tip_node),
        components: vec![5],
        value: Some(0.02),
    });
    let rotation_result = ShellStaticAnalysis::solve(&mesh, &rotation_cfg).unwrap();
    assert_eq!(
        rotation_result.report.n_free_dof,
        6 * mesh.nodes.len() - 6 * left_nodes.len() - 1
    );
    assert_relative_eq!(
        rotation_result.u_full[6 * tip_node + 5],
        0.02,
        max_relative = 1e-14,
        epsilon = 1e-15
    );
    assert!(rotation_result.report.relative_residual < 1e-10);
}

#[test]
fn invalid_shell_cases_fail_before_writing_outputs() {
    let dir = temp_dir("failures");
    let valid_mesh = structured_quad(2, 2, 1.0, 1.0, false);
    let valid_cfg = shell_case(0.01, 0.0);

    // Unsupported load: nonzero body force.
    let mut bad_load = valid_cfg.clone();
    bad_load.body_force = [0.0, 0.0, -1.0];
    bad_load.output_vtu = Some(dir.join("bad_load.vtu"));
    bad_load.output_json = Some(dir.join("bad_load.json"));
    let err = ShellStaticAnalysis::run(&valid_mesh, &bad_load).unwrap_err();
    assert!(matches!(err, FemError::Config(_)));
    assert!(err.to_string().contains("SHELL_LOAD_UNSUPPORTED"), "{err}");
    assert!(!bad_load.output_vtu.as_ref().unwrap().exists());
    assert!(!bad_load.output_json.as_ref().unwrap().exists());

    // Unsupported material model with shell kind.
    let mut bad_material = valid_cfg.clone();
    bad_material.material.model = MaterialModel::J2Plasticity;
    bad_material.material.yield_stress = Some(250.0e6);
    bad_material.material.hardening_modulus = Some(1.0e9);
    bad_material.output_vtu = Some(dir.join("bad_material.vtu"));
    bad_material.output_json = Some(dir.join("bad_material.json"));
    let err = ShellStaticAnalysis::run(&valid_mesh, &bad_material).unwrap_err();
    assert!(matches!(err, FemError::Config(_)));
    assert!(err.to_string().contains("SHELL_NOT_APPLICABLE"), "{err}");
    assert!(!bad_material.output_vtu.as_ref().unwrap().exists());
    assert!(!bad_material.output_json.as_ref().unwrap().exists());

    // Unsupported non-Quad4 shell domain cells.
    let tri_mesh = structured_quad(1, 1, 1.0, 1.0, true);
    let mut bad_mesh_cfg = valid_cfg.clone();
    bad_mesh_cfg.dirichlet.clear();
    bad_mesh_cfg.nodal_forces.clear();
    bad_mesh_cfg.output_vtu = Some(dir.join("bad_mesh.vtu"));
    bad_mesh_cfg.output_json = Some(dir.join("bad_mesh.json"));
    let err = ShellStaticAnalysis::run(&tri_mesh, &bad_mesh_cfg).unwrap_err();
    assert!(matches!(err, FemError::Config(_)));
    assert!(err.to_string().contains("SHELL_MESH_UNSUPPORTED"), "{err}");
    assert!(!bad_mesh_cfg.output_vtu.as_ref().unwrap().exists());
    assert!(!bad_mesh_cfg.output_json.as_ref().unwrap().exists());

    // Warped Quad4 shell element fails geometry validation during assembly.
    let warped_mesh = Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.05],
            [0.0, 1.0, 0.0],
        ],
        cells: vec![Cell {
            id: 7,
            cell_type: CellType::Quad4,
            nodes: vec![0, 1, 2, 3],
            physical_tag: Some(1),
        }],
        physical_groups: vec![PhysicalGroup {
            dimension: 2,
            tag: 1,
            name: Some("surface".into()),
        }],
    };
    let mut warped_cfg = valid_cfg.clone();
    warped_cfg.dirichlet = vec![DirichletSpec {
        group: None,
        node: Some(0),
        components: vec![0, 1, 2, 3, 4, 5],
        value: Some(0.0),
    }];
    warped_cfg.output_vtu = Some(dir.join("warped.vtu"));
    warped_cfg.output_json = Some(dir.join("warped.json"));
    let err = ShellStaticAnalysis::run(&warped_mesh, &warped_cfg).unwrap_err();
    assert!(
        matches!(err, FemError::Mesh(_)),
        "unexpected error: {err:?}"
    );
    let message = err.to_string();
    assert!(message.contains("7"), "{message}");
    assert!(message.contains("non-planar"), "{message}");
    assert!(!warped_cfg.output_vtu.as_ref().unwrap().exists());
    assert!(!warped_cfg.output_json.as_ref().unwrap().exists());

    // Out-of-range shell Dirichlet component is rejected before outputs.
    let mut bad_component = valid_cfg.clone();
    bad_component.dirichlet = vec![DirichletSpec {
        group: None,
        node: Some(0),
        components: vec![6],
        value: Some(0.0),
    }];
    bad_component.output_vtu = Some(dir.join("bad_component.vtu"));
    bad_component.output_json = Some(dir.join("bad_component.json"));
    let err = ShellStaticAnalysis::run(&valid_mesh, &bad_component).unwrap_err();
    assert!(matches!(err, FemError::Config(_)));
    assert!(
        err.to_string()
            .contains("DIRICHLET_COMPONENT_OUT_OF_BOUNDS"),
        "{err}"
    );
    assert!(!bad_component.output_vtu.as_ref().unwrap().exists());
    assert!(!bad_component.output_json.as_ref().unwrap().exists());

    let _ = std::fs::remove_dir_all(&dir);
}

fn shell_plate_msh() -> &'static str {
    r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
2
1 2 "left"
2 1 "surface"
$EndPhysicalNames
$Nodes
9
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 2.0 0.0 0.0
4 0.0 1.0 0.0
5 1.0 1.0 0.0
6 2.0 1.0 0.0
7 0.0 2.0 0.0
8 1.0 2.0 0.0
9 2.0 2.0 0.0
$EndNodes
$Elements
6
1 3 2 1 1 1 2 5 4
2 3 2 1 1 4 5 8 7
3 3 2 1 1 2 3 6 5
4 3 2 1 1 5 6 9 8
5 1 2 2 2 1 4
6 1 2 2 2 4 7
$EndElements
"#
}

fn write_cli_case(dir: &Path, name: &str, json: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, json).unwrap();
    path
}

#[test]
fn cli_dispatches_shell_and_writes_report_vtu_json_without_stress_fields() {
    let dir = temp_dir("cli");
    std::fs::write(dir.join("mesh.msh"), shell_plate_msh()).unwrap();
    let case_path = write_cli_case(
        &dir,
        "case.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "youngs_modulus": 200000000000.0,
                "poisson_ratio": 0.3,
                "kind": "Shell"
            },
            "dirichlet": [ { "group": "left", "components": [0, 1, 2, 3, 4, 5] } ],
            "nodal_forces": [ { "node": 8, "force": [0.0, 0.0, -25.0] } ],
            "shell": { "thickness": 0.02, "pressure": 0.0 },
            "output_vtu": "out.vtu",
            "output_json": "out.json"
        }"#,
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run rust-fem binary");
    assert!(
        output.status.success(),
        "expected success, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["n_nodes"].as_u64().unwrap(), 9);
    assert_eq!(report["n_elements"].as_u64().unwrap(), 4);
    assert_eq!(report["n_total_dof"].as_u64().unwrap(), 54);
    assert_eq!(report["n_free_dof"].as_u64().unwrap(), 36);
    assert_eq!(report["shell_element_count"].as_u64().unwrap(), 4);
    assert_eq!(report["shell_dof_per_node"].as_u64().unwrap(), 6);
    assert_eq!(report["shell_n_total_dof"].as_u64().unwrap(), 54);
    assert_eq!(report["shell_n_free_dof"].as_u64().unwrap(), 36);
    assert_abs_diff_eq!(
        report["shell_thickness"].as_f64().unwrap(),
        0.02,
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(
        report["shell_pressure"].as_f64().unwrap(),
        0.0,
        epsilon = 1e-15
    );
    assert!(report["relative_residual"].as_f64().unwrap() < 1e-10);
    assert!(report["shell_final_residual"].as_f64().unwrap() < 1e-10);
    assert_relative_eq!(
        report["reaction_sum"][2].as_f64().unwrap(),
        25.0,
        max_relative = 1e-8,
        epsilon = 1e-6
    );

    let json_path = dir.join("out.json");
    let vtu_path = dir.join("out.vtu");
    assert!(json_path.exists());
    assert!(vtu_path.exists());
    let json_text = std::fs::read_to_string(&json_path).unwrap();
    assert!(
        !json_text.contains("NodalVonMises"),
        "shell JSON must not include NodalVonMises"
    );
    assert!(
        !json_text.to_ascii_lowercase().contains("stress"),
        "shell JSON must not include stress-resultant fields"
    );
    let exported: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    let u_json: Vec<f64> = exported["u_full"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_f64().unwrap())
        .collect();
    assert_eq!(u_json.len(), 54);
    assert_eq!(exported["n_free_dof"].as_u64().unwrap(), 36);
    let reaction_sum: Vec<f64> = exported["reaction_sum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_f64().unwrap())
        .collect();
    assert_eq!(reaction_sum.len(), 3);
    assert_abs_diff_eq!(reaction_sum[0], 0.0, epsilon = 1e-6);
    assert_abs_diff_eq!(reaction_sum[1], 0.0, epsilon = 1e-6);
    assert_relative_eq!(reaction_sum[2], 25.0, max_relative = 1e-8, epsilon = 1e-6);
    assert_eq!(exported["shell"]["n_elements"].as_u64().unwrap(), 4);
    assert_eq!(exported["shell"]["n_nodes"].as_u64().unwrap(), 9);
    assert_eq!(exported["shell"]["n_total_dof"].as_u64().unwrap(), 54);
    assert_eq!(exported["shell"]["dof_per_node"].as_u64().unwrap(), 6);
    assert_abs_diff_eq!(
        exported["shell"]["thickness"].as_f64().unwrap(),
        0.02,
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(
        exported["shell"]["pressure"].as_f64().unwrap(),
        0.0,
        epsilon = 1e-15
    );

    let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
    assert!(vtu_text.contains("<VTKFile type=\"UnstructuredGrid\""));
    assert!(vtu_text.contains("Name=\"Displacement\""));
    assert!(vtu_text.contains("Name=\"Rotation\""));
    assert!(
        !vtu_text.contains("NodalVonMises"),
        "shell VTU must not include NodalVonMises"
    );
    let displacement = vtu_data_array(&vtu_text, "Displacement");
    let rotation = vtu_data_array(&vtu_text, "Rotation");
    assert_eq!(displacement.len(), 9 * 3);
    assert_eq!(rotation.len(), 9 * 3);
    for node in 0..9 {
        for comp in 0..3 {
            assert_relative_eq!(
                displacement[3 * node + comp],
                u_json[6 * node + comp],
                max_relative = 1e-13,
                epsilon = 1e-30
            );
            assert_relative_eq!(
                rotation[3 * node + comp],
                u_json[6 * node + comp + 3],
                max_relative = 1e-13,
                epsilon = 1e-30
            );
        }
    }

    // CLI failure exits non-zero and writes no partial outputs.
    let bad_case = write_cli_case(
        &dir,
        "bad_case.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "youngs_modulus": 200000000000.0,
                "poisson_ratio": 0.3,
                "kind": "Shell"
            },
            "dirichlet": [ { "group": "left", "components": [0, 1, 2, 3, 4, 5] } ],
            "body_force": [0.0, 0.0, -1.0],
            "shell": { "thickness": 0.02 },
            "output_vtu": "bad.vtu",
            "output_json": "bad.json"
        }"#,
    );
    let bad_out = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&bad_case)
        .output()
        .expect("run rust-fem binary on invalid shell case");
    assert!(!bad_out.status.success());
    let stderr = String::from_utf8_lossy(&bad_out.stderr);
    assert!(stderr.contains("SHELL_LOAD_UNSUPPORTED"), "{stderr}");
    assert!(!dir.join("bad.vtu").exists());
    assert!(!dir.join("bad.json").exists());

    let _ = std::fs::remove_dir_all(&dir);
}
