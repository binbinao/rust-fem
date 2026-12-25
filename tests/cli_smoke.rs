use std::path::{Path, PathBuf};
use std::process::Command;

use approx::assert_relative_eq;
use rust_fem::analysis::LinearStaticAnalysis;
use rust_fem::io::CaseConfig;
use rust_fem::mesh::read_gmsh_22;

const MSH_SQUARE: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
4
1 1 "bottom"
1 2 "right"
1 3 "top"
1 4 "left"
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
1 3 2 10 10 1 2 3 4
2 1 2 4 4 4 1
3 1 2 2 2 2 3
4 1 2 1 1 1 2
5 1 2 3 3 3 4
$EndElements
"#;

fn make_temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rust-fem-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_fixture(dir: &Path) -> PathBuf {
    std::fs::write(dir.join("mesh.msh"), MSH_SQUARE).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(
        &case_path,
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
            "dirichlet": [ { "group": "left", "components": [0, 1] } ],
            "surface_tractions": [ { "group": "right", "traction": [1.0e6, 0.0, 0.0] } ],
            "body_force": [0.0, 0.0, 0.0],
            "output_vtu": "out.vtu",
            "output_json": "out/result.json"
        }"#,
    )
    .unwrap();
    case_path
}

#[test]
fn equilibrium_report_detects_balanced_loads() {
    let dir = make_temp_dir("smoke");
    let case_path = write_fixture(&dir);

    // 1. Direct library invocation.
    let cfg = CaseConfig::from_file(&case_path).unwrap();
    assert_eq!(cfg.mesh_path, dir.join("mesh.msh"));
    let mesh = read_gmsh_22(&cfg.mesh_path).unwrap();
    let (res, report) = LinearStaticAnalysis::run(&mesh, &cfg).unwrap();
    assert!(report.equilibrium_rel_error < 1e-10);
    assert!(res.relative_residual < 1e-10);
    assert!(report.relative_residual < 1e-10);
    assert_eq!(report.n_elements, 1);
    assert_relative_eq!(report.reaction_sum[0], -1.0e6, max_relative = 1e-10);
    assert!(cfg.output_vtu.as_ref().unwrap().exists());
    let json_path = cfg.output_json.as_ref().unwrap();
    assert!(json_path.exists());
    let exported: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(json_path).unwrap()).unwrap();
    let u_json: Vec<f64> = exported["u_full"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert_eq!(u_json.len(), res.u_full.len());
    for (a, b) in u_json.iter().zip(res.u_full.iter()) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    for (a, b) in exported["reaction_sum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .zip(report.reaction_sum.iter())
    {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-6);
    }
    assert_eq!(
        exported["n_free_dof"].as_u64().unwrap() as usize,
        report.n_free_dof
    );

    let vtu_text = std::fs::read_to_string(cfg.output_vtu.as_ref().unwrap()).unwrap();
    assert!(vtu_text.contains("<VTKFile type=\"UnstructuredGrid\""));
    assert!(vtu_text.contains("Name=\"Displacement\""));
    assert!(vtu_text.contains("Name=\"NodalVonMises\""));
    assert!(vtu_text.contains("<DataArray type=\"Float64\" NumberOfComponents=\"3\""));
    // Quad4 VTK cell type is 9 (and boundary Line2 cells excluded from Cells).
    assert!(vtu_text.contains("Name=\"types\""));
    let types_line = vtu_text
        .lines()
        .skip_while(|l| !l.contains("Name=\"types\""))
        .nth(1)
        .unwrap()
        .trim();
    assert_eq!(types_line, "9");

    // 2. CLI binary invocation on valid case.
    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run rust-fem binary");
    assert!(
        output.status.success(),
        "expected success, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout_json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let eq_err = stdout_json["equilibrium_rel_error"].as_f64().unwrap();
    assert!(eq_err < 1e-10);
    assert!(dir.join("out.vtu").exists());

    // 3. CLI binary on invalid config exits non-zero.
    let bad_case = dir.join("bad.json");
    std::fs::write(&bad_case, "{ not valid json").unwrap();
    let bad_out = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&bad_case)
        .output()
        .expect("run rust-fem binary with bad config");
    assert!(!bad_out.status.success());

    // 4. Missing arg exits non-zero.
    let no_arg = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .output()
        .expect("run rust-fem binary with no args");
    assert!(!no_arg.status.success());

    let _ = std::fs::remove_dir_all(&dir);
}
