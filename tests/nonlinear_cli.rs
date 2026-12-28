mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use approx::assert_relative_eq;
use rust_fem::analysis::NonlinearStaticAnalysis;
use rust_fem::io::CaseConfig;

const MSH_QUAD_STRIP: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
5
1 1 "bottom"
1 2 "right"
1 3 "top"
1 4 "left"
2 10 "domain"
$EndPhysicalNames
$Nodes
6
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 2.0 0.0 0.0
4 0.0 1.0 0.0
5 1.0 1.0 0.0
6 2.0 1.0 0.0
$EndNodes
$Elements
8
1 3 2 10 10 1 2 5 4
2 3 2 10 10 2 3 6 5
3 1 2 1 1 1 2
4 1 2 1 1 2 3
5 1 2 2 2 3 6
6 1 2 3 3 6 5
7 1 2 3 3 5 4
8 1 2 4 4 4 1
$EndElements
"#;

fn write_case_file(dir: &Path, name: &str, json: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, json).unwrap();
    path
}

fn vtu_data_array_after(text: &str, marker: &str) -> Vec<f64> {
    let start = text.find(marker).expect("VTU marker present");
    let content_start = text[start..]
        .find('>')
        .map(|offset| start + offset + 1)
        .unwrap();
    let content_end = text[content_start..]
        .find("</DataArray>")
        .map(|offset| content_start + offset)
        .unwrap();
    text[content_start..content_end]
        .split_whitespace()
        .map(|value| value.parse::<f64>().unwrap())
        .collect()
}

#[test]
fn cli_dispatches_j2_quad4_and_failure_writes_no_files() {
    let dir = common::temp_dir("nonlinear-cli");
    std::fs::write(dir.join("mesh.msh"), MSH_QUAD_STRIP).unwrap();
    let case_path = write_case_file(
        &dir,
        "case.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "J2Plasticity",
                "youngs_modulus": 210000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain",
                "yield_stress": 250.0,
                "hardening_modulus": 10000.0
            },
            "dirichlet": [ { "group": "left", "components": [0, 1] } ],
            "surface_tractions": [ { "group": "right", "traction": [300.0, 0.0, 0.0] } ],
            "nonlinear": { "initial_increment": 0.25 },
            "output_vtu": "out/result.vtu",
            "output_json": "out/result.json"
        }"#,
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run rust-fem binary");
    assert!(
        output.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for key in [
        "n_nodes",
        "n_elements",
        "n_total_dof",
        "n_free_dof",
        "relative_residual",
        "equilibrium_rel_error",
        "max_displacement_norm",
        "reaction_sum",
        "n_load_steps",
        "n_newton_iterations",
        "n_cutbacks",
        "final_load_factor",
        "load_steps",
    ] {
        assert!(
            stdout.get(key).is_some(),
            "CLI nonlinear report missing key {key}: {stdout}"
        );
    }
    assert!(stdout["relative_residual"].as_f64().unwrap() <= 1e-8);
    assert!(stdout["equilibrium_rel_error"].as_f64().unwrap() <= 1e-8);
    assert_eq!(stdout["n_load_steps"].as_u64().unwrap(), 4);
    assert_eq!(stdout["n_cutbacks"].as_u64().unwrap(), 0);
    assert_eq!(stdout["final_load_factor"].as_f64().unwrap(), 1.0);
    let load_steps = stdout["load_steps"].as_array().unwrap();
    assert_eq!(load_steps.len(), 4);
    for (step, expected_factor) in load_steps.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_eq!(step["load_factor"].as_f64().unwrap(), expected_factor);
        assert!(step["iterations"].as_u64().unwrap() >= 1);
        assert!(step["relative_residual"].as_f64().unwrap() <= 1e-8);
        assert!(step["displacement_increment_norm"].as_f64().unwrap() >= 0.0);
        assert!(step["max_displacement_norm"].as_f64().unwrap() > 0.0);
    }
    let total_steps_iterations: u64 = load_steps
        .iter()
        .map(|step| step["iterations"].as_u64().unwrap())
        .sum();
    assert_eq!(
        stdout["n_newton_iterations"].as_u64().unwrap(),
        total_steps_iterations
    );

    // Cross-validate CLI-written files against the library result for the same case.
    let cfg = CaseConfig::from_file(&case_path).unwrap();
    let mesh = rust_fem::mesh::read_gmsh_22(&cfg.mesh_path).unwrap();
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap();
    assert_eq!(result.load_steps.len(), 4);
    assert_eq!(result.n_cutbacks, 0);
    assert_eq!(result.report.relative_residual, stdout["relative_residual"]);
    assert_eq!(
        result.n_newton_iterations,
        stdout["n_newton_iterations"].as_u64().unwrap() as usize
    );

    let vtu_path = dir.join("out/result.vtu");
    let json_path = dir.join("out/result.json");
    assert!(vtu_path.exists());
    assert!(json_path.exists());
    let exported: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    let u_json: Vec<f64> = exported["u_full"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert_eq!(u_json.len(), result.u_full.len());
    for (a, b) in u_json.iter().zip(&result.u_full) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    let peeq = result.nodal_equivalent_plastic_strain.as_ref().unwrap();
    let peeq_json: Vec<f64> = exported["nodal_equivalent_plastic_strain"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert_eq!(peeq_json.len(), peeq.len());
    for (a, b) in peeq_json.iter().zip(peeq) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    assert!(peeq.iter().any(|&value| value > 0.0));
    let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
    let vtu_peeq = vtu_data_array_after(&vtu_text, "Name=\"EquivalentPlasticStrain\"");
    assert_eq!(vtu_peeq.len(), peeq.len());
    for (a, b) in vtu_peeq.iter().zip(peeq) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    let vtu_vm = vtu_data_array_after(&vtu_text, "Name=\"NodalVonMises\"");
    for (a, b) in vtu_vm.iter().zip(&result.nodal_von_mises) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }

    // Nonlinear failure exits non-zero and writes no partial VTU/JSON.
    let fail_case = write_case_file(
        &dir,
        "fail.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "J2Plasticity",
                "youngs_modulus": 210000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain",
                "yield_stress": 250.0,
                "hardening_modulus": 10000.0
            },
            "dirichlet": [ { "group": "left", "components": [0, 1] } ],
            "surface_tractions": [ { "group": "right", "traction": [300.0, 0.0, 0.0] } ],
            "nonlinear": { "initial_increment": 0.25, "max_iterations": 1 },
            "output_vtu": "fail_out.vtu",
            "output_json": "fail_out.json"
        }"#,
    );
    let fail_output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&fail_case)
        .output()
        .expect("run rust-fem binary on failing nonlinear case");
    assert!(!fail_output.status.success());
    assert!(!fail_output.stderr.is_empty());
    assert!(!dir.join("fail_out.vtu").exists());
    assert!(!dir.join("fail_out.json").exists());

    // Linear CLI output remains compatible (no nonlinear-only keys).
    let linear_case = write_case_file(
        &dir,
        "linear.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 210000.0, "poisson_ratio": 0.3, "kind": "PlaneStrain" },
            "dirichlet": [ { "group": "left", "components": [0, 1] } ],
            "surface_tractions": [ { "group": "right", "traction": [100.0, 0.0, 0.0] } ]
        }"#,
    );
    let linear_output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&linear_case)
        .output()
        .expect("run rust-fem binary on linear case");
    assert!(
        linear_output.status.success(),
        "linear CLI failed: {}",
        String::from_utf8_lossy(&linear_output.stderr)
    );
    let linear_stdout: serde_json::Value = serde_json::from_slice(&linear_output.stdout).unwrap();
    assert!(linear_stdout.get("n_load_steps").is_none());
    assert!(linear_stdout.get("n_newton_iterations").is_none());
    assert!(linear_stdout.get("load_steps").is_none());
    assert!(linear_stdout.get("relative_residual").is_some());

    let _ = std::fs::remove_dir_all(&dir);
}
