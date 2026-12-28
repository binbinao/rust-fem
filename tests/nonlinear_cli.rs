mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use approx::assert_relative_eq;
use rust_fem::analysis::NonlinearStaticAnalysis;
use rust_fem::io::CaseConfig;
use rust_fem::mesh::{CellType, Mesh, read_gmsh_22, structured_hex, structured_quad};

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

fn vtu_points(text: &str) -> Vec<f64> {
    let points_start = text.find("<Points>").expect("VTU Points present");
    let array_start = text[points_start..]
        .find("<DataArray")
        .map(|offset| points_start + offset)
        .unwrap();
    let content_start = text[array_start..]
        .find('>')
        .map(|offset| array_start + offset + 1)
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

fn gmsh_type_code(cell_type: CellType) -> u32 {
    match cell_type {
        CellType::Point => 15,
        CellType::Line2 => 1,
        CellType::Tri3 => 2,
        CellType::Quad4 => 3,
        CellType::Tet4 => 4,
        CellType::Hex8 => 5,
    }
}

fn mesh_to_gmsh_22(mesh: &Mesh, triangulate_boundary_quad: bool) -> String {
    use std::fmt::Write as _;

    let mut cells: Vec<(u32, i32, Vec<usize>)> = Vec::new();
    for cell in &mesh.cells {
        let is_boundary_quad =
            cell.cell_type == CellType::Quad4 && cell.cell_type.dim() == mesh.dim - 1;
        if triangulate_boundary_quad && is_boundary_quad {
            let (a, b, c, d) = (cell.nodes[0], cell.nodes[1], cell.nodes[2], cell.nodes[3]);
            let tag = cell.physical_tag.unwrap_or(0);
            cells.push((2, tag, vec![a, b, c]));
            cells.push((2, tag, vec![a, c, d]));
        } else {
            cells.push((
                gmsh_type_code(cell.cell_type),
                cell.physical_tag.unwrap_or(0),
                cell.nodes.clone(),
            ));
        }
    }

    let mut out = String::new();
    out.push_str("$MeshFormat\n2.2 0 8\n$EndMeshFormat\n");
    out.push_str("$PhysicalNames\n");
    writeln!(out, "{}", mesh.physical_groups.len()).unwrap();
    for group in &mesh.physical_groups {
        writeln!(
            out,
            "{} {} \"{}\"",
            group.dimension,
            group.tag,
            group.name.clone().unwrap_or_default()
        )
        .unwrap();
    }
    out.push_str("$EndPhysicalNames\n");

    out.push_str("$Nodes\n");
    writeln!(out, "{}", mesh.nodes.len()).unwrap();
    for (i, p) in mesh.nodes.iter().enumerate() {
        writeln!(out, "{} {:.17e} {:.17e} {:.17e}", i + 1, p[0], p[1], p[2]).unwrap();
    }
    out.push_str("$EndNodes\n");

    out.push_str("$Elements\n");
    writeln!(out, "{}", cells.len()).unwrap();
    for (i, (type_code, tag, nodes)) in cells.iter().enumerate() {
        write!(out, "{} {type_code} 1 {tag}", i + 1).unwrap();
        for &node in nodes {
            write!(out, " {}", node + 1).unwrap();
        }
        out.push('\n');
    }
    out.push_str("$EndElements\n");
    out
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
fn cli_dispatches_j2_tri3_tet4_hex8_and_outputs_contract() {
    let cases = [
        (
            "tri3",
            structured_quad(2, 1, 2.0, 1.0, true),
            false,
            "PlaneStrain",
            vec![0, 1],
            300.0,
            5.0,
        ),
        (
            "tet4",
            structured_hex(1, 1, 1, 2.0, 1.0, 1.0, true),
            true,
            "ThreeDimensional",
            vec![0, 1, 2],
            600.0,
            10.0,
        ),
        (
            "hex8",
            structured_hex(1, 1, 1, 2.0, 1.0, 1.0, false),
            false,
            "ThreeDimensional",
            vec![0, 1, 2],
            600.0,
            12.0,
        ),
    ];

    for (name, mesh, triangulate, kind, components, traction, vtk_type) in cases {
        let dir = common::temp_dir(&format!("nonlinear-cli-{name}"));
        let mesh_text = mesh_to_gmsh_22(&mesh, triangulate);
        std::fs::write(dir.join("mesh.msh"), mesh_text).unwrap();
        let case_path = write_case_file(
            &dir,
            "case.json",
            &format!(
                r#"{{
                    "mesh_path": "mesh.msh",
                    "material": {{
                        "model": "J2Plasticity",
                        "youngs_modulus": 210000.0,
                        "poisson_ratio": 0.3,
                        "kind": "{kind}",
                        "yield_stress": 250.0,
                        "hardening_modulus": 10000.0
                    }},
                    "dirichlet": [ {{ "group": "left", "components": {components:?} }} ],
                    "surface_tractions": [ {{ "group": "right", "traction": [{traction}, 0.0, 0.0] }} ],
                    "nonlinear": {{ "initial_increment": 0.25 }},
                    "output_vtu": "out/result.vtu",
                    "output_json": "out/result.json"
                }}"#
            ),
        );

        let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
            .arg(&case_path)
            .output()
            .unwrap_or_else(|err| panic!("failed to run CLI for {name}: {err}"));
        assert!(
            output.status.success(),
            "{name} CLI failed: {}",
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
                "{name}: CLI nonlinear report missing key {key}"
            );
        }
        assert!(stdout["relative_residual"].as_f64().unwrap() <= 1e-8);
        assert!(stdout["equilibrium_rel_error"].as_f64().unwrap() <= 1e-8);
        assert_relative_eq!(
            stdout["final_load_factor"].as_f64().unwrap(),
            1.0,
            epsilon = 1e-12
        );
        let load_steps = stdout["load_steps"].as_array().unwrap();
        assert!(!load_steps.is_empty(), "{name}: no load steps");
        assert_eq!(
            stdout["n_load_steps"].as_u64().unwrap() as usize,
            load_steps.len()
        );
        let total_iterations: u64 = load_steps
            .iter()
            .map(|step| step["iterations"].as_u64().unwrap())
            .sum();
        assert_eq!(
            stdout["n_newton_iterations"].as_u64().unwrap(),
            total_iterations
        );
        assert_relative_eq!(
            load_steps.last().unwrap()["load_factor"].as_f64().unwrap(),
            1.0,
            epsilon = 1e-12
        );

        let cfg = CaseConfig::from_file(&case_path).unwrap();
        let loaded_mesh = read_gmsh_22(&cfg.mesh_path).unwrap();
        let result = NonlinearStaticAnalysis::solve(&loaded_mesh, &cfg).unwrap();
        assert_relative_eq!(
            result.report.relative_residual,
            stdout["relative_residual"].as_f64().unwrap(),
            max_relative = 0.0,
            epsilon = 1e-15
        );
        assert_eq!(
            result.n_newton_iterations,
            stdout["n_newton_iterations"].as_u64().unwrap() as usize
        );
        assert_eq!(
            result.n_cutbacks,
            stdout["n_cutbacks"].as_u64().unwrap() as usize
        );
        let dim = loaded_mesh.dim;
        let n_nodes = loaded_mesh.nodes.len();
        let peeq = result.nodal_equivalent_plastic_strain.as_ref().unwrap();

        let json_path = dir.join("out/result.json");
        let exported: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
        let u_json: Vec<f64> = exported["u_full"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert_eq!(u_json.len(), n_nodes * dim, "{name}: u_full length");
        for (a, b) in u_json.iter().zip(&result.u_full) {
            assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
        }
        assert_eq!(
            exported["n_free_dof"].as_u64().unwrap() as usize,
            result.report.n_free_dof
        );
        let peeq_json: Vec<f64> = exported["nodal_equivalent_plastic_strain"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert_eq!(peeq_json.len(), n_nodes, "{name}: PEEQ length");
        for (a, b) in peeq_json.iter().zip(peeq) {
            assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
        }
        assert!(
            peeq.iter().any(|&value| value > 0.0),
            "{name}: expected plastic yielding, got PEEQ = {peeq:?}"
        );

        let vtu_path = dir.join("out/result.vtu");
        let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
        assert!(vtu_text.contains("Name=\"Displacement\""));
        assert!(vtu_text.contains("Name=\"NodalVonMises\""));
        assert!(vtu_text.contains("Name=\"EquivalentPlasticStrain\""));
        let points = vtu_points(&vtu_text);
        assert_eq!(points.len(), n_nodes * 3, "{name}: point coordinate count");
        for (node, p) in loaded_mesh.nodes.iter().enumerate() {
            for comp in 0..3 {
                assert_relative_eq!(
                    points[node * 3 + comp],
                    p[comp],
                    max_relative = 1e-12,
                    epsilon = 1e-14
                );
            }
        }
        let displacement = vtu_data_array_after(&vtu_text, "Name=\"Displacement\"");
        assert_eq!(displacement.len(), n_nodes * 3);
        for node in 0..n_nodes {
            for comp in 0..dim {
                assert_relative_eq!(
                    displacement[node * 3 + comp],
                    result.u_full[node * dim + comp],
                    max_relative = 1e-14,
                    epsilon = 1e-30
                );
            }
            for comp in dim..3 {
                assert_relative_eq!(displacement[node * 3 + comp], 0.0, epsilon = 1e-30);
            }
        }
        let vtu_vm = vtu_data_array_after(&vtu_text, "Name=\"NodalVonMises\"");
        assert_eq!(vtu_vm.len(), n_nodes);
        for (a, b) in vtu_vm.iter().zip(&result.nodal_von_mises) {
            assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
        }
        let vtu_peeq = vtu_data_array_after(&vtu_text, "Name=\"EquivalentPlasticStrain\"");
        assert_eq!(vtu_peeq.len(), n_nodes);
        for (a, b) in vtu_peeq.iter().zip(peeq) {
            assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
        }
        let types = vtu_data_array_after(&vtu_text, "Name=\"types\"");
        assert_eq!(
            types.len(),
            loaded_mesh.domain_cells().len(),
            "{name}: VTU cell count"
        );
        for type_code in types {
            assert_relative_eq!(type_code, vtk_type, max_relative = 0.0, epsilon = 1e-12);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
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
    assert_relative_eq!(
        stdout["final_load_factor"].as_f64().unwrap(),
        1.0,
        epsilon = 1e-12
    );
    let load_steps = stdout["load_steps"].as_array().unwrap();
    assert_eq!(load_steps.len(), 4);
    for (step, expected_factor) in load_steps.iter().zip([0.25_f64, 0.5, 0.75, 1.0]) {
        assert_relative_eq!(
            step["load_factor"].as_f64().unwrap(),
            expected_factor,
            epsilon = 1e-12
        );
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
    assert_relative_eq!(
        result.report.relative_residual,
        stdout["relative_residual"].as_f64().unwrap(),
        max_relative = 0.0,
        epsilon = 1e-15
    );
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

#[test]
fn cli_dispatches_neo_hookean_all_elements_and_outputs_contract() {
    let cases = [
        (
            "tri3",
            structured_quad(2, 1, 2.0, 1.0, true),
            false,
            "PlaneStrain",
            false,
            5,
        ),
        (
            "quad4",
            structured_quad(2, 1, 2.0, 1.0, false),
            false,
            "PlaneStrain",
            false,
            9,
        ),
        (
            "tet4",
            structured_hex(2, 1, 1, 2.0, 1.0, 1.0, true),
            true,
            "ThreeDimensional",
            true,
            10,
        ),
        (
            "hex8",
            structured_hex(2, 1, 1, 2.0, 1.0, 1.0, false),
            false,
            "ThreeDimensional",
            true,
            12,
        ),
    ];

    for (name, mesh, triangulate_boundary, kind, is_3d, vtk_type) in cases {
        let dir = common::temp_dir(&format!("neo-cli-{name}"));
        let mesh_text = mesh_to_gmsh_22(&mesh, triangulate_boundary);
        std::fs::write(dir.join("mesh.msh"), mesh_text).unwrap();

        let origin = mesh
            .nodes
            .iter()
            .position(|p| (p[0]).abs() < 1e-12 && (p[1]).abs() < 1e-12 && (p[2]).abs() < 1e-12)
            .expect("origin node");
        let dirichlet = if is_3d {
            let y_axis = mesh
                .nodes
                .iter()
                .position(|p| {
                    p[0].abs() < 1e-12 && (p[1] - 1.0).abs() < 1e-12 && p[2].abs() < 1e-12
                })
                .expect("y-axis node");
            format!(
                "[{{ \"group\": \"left\", \"components\": [0] }}, \
                  {{ \"node\": {origin}, \"components\": [1, 2] }}, \
                  {{ \"node\": {y_axis}, \"components\": [2] }}]"
            )
        } else {
            format!(
                "[{{ \"group\": \"left\", \"components\": [0] }}, \
                  {{ \"node\": {origin}, \"components\": [1] }}]"
            )
        };

        let case_path = write_case_file(
            &dir,
            "case.json",
            &format!(
                r#"{{
                    "mesh_path": "mesh.msh",
                    "material": {{
                        "model": "NeoHookean",
                        "youngs_modulus": 1000.0,
                        "poisson_ratio": 0.3,
                        "kind": "{kind}"
                    }},
                    "dirichlet": {dirichlet},
                    "surface_tractions": [ {{ "group": "right", "traction": [50.0, 0.0, 0.0] }} ],
                    "nonlinear": {{ "initial_increment": 0.5, "max_increment": 0.5 }},
                    "output_vtu": "out/result.vtu",
                    "output_json": "out/result.json"
                }}"#
            ),
        );

        let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
            .arg(&case_path)
            .output()
            .unwrap_or_else(|err| panic!("failed to run CLI for {name}: {err}"));
        assert!(
            output.status.success(),
            "{name} Neo-Hookean CLI failed: {}",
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
                "{name}: CLI nonlinear report missing key {key}"
            );
        }
        assert!(stdout["relative_residual"].as_f64().unwrap() <= 1e-8);
        assert!(stdout["equilibrium_rel_error"].as_f64().unwrap() <= 1e-8);
        assert_relative_eq!(
            stdout["final_load_factor"].as_f64().unwrap(),
            1.0,
            epsilon = 1e-12
        );
        let load_steps = stdout["load_steps"].as_array().unwrap();
        assert!(!load_steps.is_empty(), "{name}: no load steps");
        assert_eq!(
            stdout["n_load_steps"].as_u64().unwrap() as usize,
            load_steps.len()
        );
        let total_iterations: u64 = load_steps
            .iter()
            .map(|step| step["iterations"].as_u64().unwrap())
            .sum();
        assert_eq!(
            stdout["n_newton_iterations"].as_u64().unwrap(),
            total_iterations
        );
        assert_relative_eq!(
            load_steps.last().unwrap()["load_factor"].as_f64().unwrap(),
            1.0,
            epsilon = 1e-12
        );

        let cfg = CaseConfig::from_file(&case_path).unwrap();
        let loaded_mesh = read_gmsh_22(&cfg.mesh_path).unwrap();
        let result = NonlinearStaticAnalysis::solve(&loaded_mesh, &cfg).unwrap();
        assert!(
            result.nodal_equivalent_plastic_strain.is_none(),
            "{name}: Neo-Hookean must not report PEEQ"
        );
        assert_relative_eq!(
            result.report.relative_residual,
            stdout["relative_residual"].as_f64().unwrap(),
            max_relative = 0.0,
            epsilon = 1e-15
        );
        assert_eq!(
            result.n_newton_iterations,
            stdout["n_newton_iterations"].as_u64().unwrap() as usize
        );
        assert_eq!(
            result.n_cutbacks,
            stdout["n_cutbacks"].as_u64().unwrap() as usize
        );
        let dim = loaded_mesh.dim;
        let n_nodes = loaded_mesh.nodes.len();

        let json_path = dir.join("out/result.json");
        let exported: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
        assert!(exported.get("u_full").is_some());
        assert!(exported.get("reaction_sum").is_some());
        assert!(exported.get("n_free_dof").is_some());
        assert!(
            exported.get("nodal_equivalent_plastic_strain").is_none(),
            "{name}: Neo-Hookean JSON must omit nodal_equivalent_plastic_strain"
        );
        let u_json: Vec<f64> = exported["u_full"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert_eq!(u_json.len(), n_nodes * dim, "{name}: u_full length");
        for (a, b) in u_json.iter().zip(&result.u_full) {
            assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
        }
        assert_eq!(
            exported["n_free_dof"].as_u64().unwrap() as usize,
            result.report.n_free_dof
        );

        let vtu_path = dir.join("out/result.vtu");
        let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
        assert!(vtu_text.contains("Name=\"Displacement\""));
        assert!(vtu_text.contains("Name=\"NodalVonMises\""));
        assert!(
            !vtu_text.contains("EquivalentPlasticStrain"),
            "{name}: Neo-Hookean VTU must omit EquivalentPlasticStrain"
        );
        let points = vtu_points(&vtu_text);
        assert_eq!(points.len(), n_nodes * 3, "{name}: point coordinate count");
        for (node, p) in loaded_mesh.nodes.iter().enumerate() {
            for comp in 0..3 {
                assert_relative_eq!(
                    points[node * 3 + comp],
                    p[comp],
                    max_relative = 1e-12,
                    epsilon = 1e-14
                );
            }
        }
        let displacement = vtu_data_array_after(&vtu_text, "Name=\"Displacement\"");
        assert_eq!(displacement.len(), n_nodes * 3);
        for node in 0..n_nodes {
            for comp in 0..dim {
                assert_relative_eq!(
                    displacement[node * 3 + comp],
                    result.u_full[node * dim + comp],
                    max_relative = 1e-14,
                    epsilon = 1e-30
                );
            }
            for comp in dim..3 {
                assert_relative_eq!(displacement[node * 3 + comp], 0.0, epsilon = 1e-30);
            }
        }
        let vtu_vm = vtu_data_array_after(&vtu_text, "Name=\"NodalVonMises\"");
        assert_eq!(vtu_vm.len(), n_nodes);
        for (a, b) in vtu_vm.iter().zip(&result.nodal_von_mises) {
            assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
        }
        let types = vtu_data_array_after(&vtu_text, "Name=\"types\"");
        assert_eq!(
            types.len(),
            loaded_mesh.domain_cells().len(),
            "{name}: VTU cell count"
        );
        for type_code in types {
            assert_relative_eq!(
                type_code,
                vtk_type as f64,
                max_relative = 0.0,
                epsilon = 1e-12
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn cli_neo_hookean_invalid_det_f_writes_no_files() {
    let dir = common::temp_dir("neo-cli-invalid-detf");
    std::fs::write(dir.join("mesh.msh"), MSH_QUAD_STRIP).unwrap();
    let case_path = write_case_file(
        &dir,
        "case.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "NeoHookean",
                "youngs_modulus": 1000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain"
            },
            "dirichlet": [
                { "group": "left", "components": [0] },
                { "node": 0, "components": [1] },
                { "group": "right", "components": [0], "value": -4.0 }
            ],
            "nonlinear": { "initial_increment": 0.5, "min_increment": 0.5, "max_increment": 0.5 },
            "output_vtu": "out/result.vtu",
            "output_json": "out/result.json"
        }"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run rust-fem binary on invalid det F case");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("nonlinear solve failed"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("det F") || stderr.contains("NeoHookean"),
        "stderr: {stderr}"
    );
    assert!(!dir.join("out/result.vtu").exists());
    assert!(!dir.join("out/result.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_rejects_linear_material_with_nonlinear_block_and_writes_no_files() {
    let dir = common::temp_dir("linear-nonlinear-block");
    std::fs::write(dir.join("mesh.msh"), MSH_QUAD_STRIP).unwrap();
    let case_path = write_case_file(
        &dir,
        "case.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "LinearElastic",
                "youngs_modulus": 210000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain"
            },
            "dirichlet": [ { "group": "left", "components": [0, 1] } ],
            "surface_tractions": [ { "group": "right", "traction": [100.0, 0.0, 0.0] } ],
            "nonlinear": { "initial_increment": 0.25 },
            "output_vtu": "out/result.vtu",
            "output_json": "out/result.json"
        }"#,
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run rust-fem binary on linear case with nonlinear block");
    assert!(
        !output.status.success(),
        "linear case with nonlinear block must exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("nonlinear")
            && stderr.contains("not applicable")
            && stderr.contains("LinearElastic"),
        "stderr: {stderr}"
    );
    assert!(
        output.stdout.is_empty(),
        "stdout must not contain a report: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(!dir.join("out/result.vtu").exists());
    assert!(!dir.join("out/result.json").exists());

    let _ = std::fs::remove_dir_all(&dir);
}
