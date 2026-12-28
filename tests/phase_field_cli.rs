mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use approx::assert_relative_eq;
use rust_fem::analysis::PhaseFieldStaticAnalysis;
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

fn phase_field_case_json(kind: &str, initial_crack_group: Option<&str>, nonlinear: &str) -> String {
    phase_field_case_json_with_components(kind, initial_crack_group, nonlinear, "[0, 1]")
}

fn phase_field_case_json_with_components(
    kind: &str,
    initial_crack_group: Option<&str>,
    nonlinear: &str,
    components: &str,
) -> String {
    let crack_line = match initial_crack_group {
        Some(group) => format!(",\n            \"initial_crack_group\": \"{group}\""),
        None => String::new(),
    };
    format!(
        r#"{{
            "mesh_path": "mesh.msh",
            "material": {{
                "youngs_modulus": 210000.0,
                "poisson_ratio": 0.3,
                "kind": "{kind}"
            }},
            "fracture": {{
                "model": "PhaseFieldAT2",
                "critical_energy_release_rate": 2.7,
                "length_scale": 0.015{crack_line}
            }},
            "dirichlet": [ {{ "group": "left", "components": {components} }} ],
            "surface_tractions": [ {{ "group": "right", "traction": [10.0, 0.0, 0.0] }} ],
            "nonlinear": {nonlinear},
            "output_vtu": "out/result.vtu",
            "output_json": "out/result.json"
        }}"#
    )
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

fn vtu_data_array(text: &str, name: &str) -> Vec<f64> {
    let marker = format!("Name=\"{name}\"");
    let array_start = text.find(&marker).expect("VTU array present");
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

fn json_f64_array(value: &serde_json::Value, key: &str) -> Vec<f64> {
    value[key]
        .as_array()
        .unwrap_or_else(|| panic!("JSON key {key} must be an array"))
        .iter()
        .map(|item| item.as_f64().unwrap())
        .collect()
}

#[test]
fn cli_dispatches_phase_field_case_and_writes_final_results() {
    let dir = common::temp_dir("phase-field-cli");
    std::fs::write(dir.join("mesh.msh"), MSH_QUAD_STRIP).unwrap();
    let case_path = write_case_file(
        &dir,
        "case.json",
        &phase_field_case_json(
            "PlaneStrain",
            Some("left"),
            r#"{ "initial_increment": 0.5, "max_increment": 0.5, "max_iterations": 100 }"#,
        ),
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run rust-fem binary on phase-field case");
    assert!(
        output.status.success(),
        "phase-field CLI failed: {}",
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
        "n_staggers",
        "n_cutbacks",
        "final_load_factor",
        "max_damage",
        "load_steps",
    ] {
        assert!(
            stdout.get(key).is_some(),
            "phase-field CLI report missing key {key}: {stdout}"
        );
    }
    let load_steps = stdout["load_steps"].as_array().unwrap();
    assert!(
        !load_steps.is_empty(),
        "phase-field report has no load steps"
    );
    assert_eq!(
        stdout["n_load_steps"].as_u64().unwrap() as usize,
        load_steps.len()
    );
    let total_staggers: u64 = load_steps
        .iter()
        .map(|step| step["staggers"].as_u64().unwrap())
        .sum();
    assert_eq!(
        stdout["n_staggers"].as_u64().unwrap(),
        total_staggers,
        "n_staggers must equal the sum of per-step staggers"
    );
    assert_eq!(stdout["n_cutbacks"].as_u64().unwrap(), 0);
    assert_relative_eq!(
        stdout["final_load_factor"].as_f64().unwrap(),
        1.0,
        epsilon = 1e-12
    );
    let max_damage = stdout["max_damage"].as_f64().unwrap();
    assert!(
        max_damage.is_finite() && (0.0..=1.0).contains(&max_damage),
        "max_damage out of bounds: {max_damage}"
    );
    for step in load_steps {
        assert!(step["load_factor"].as_f64().unwrap() > 0.0);
        assert!(step["staggers"].as_u64().unwrap() >= 1);
        assert!(step["max_damage"].as_f64().unwrap() >= 0.0);
        assert!(step["relative_residual"].as_f64().unwrap() <= 1.0e-8);
        assert!(step["displacement_increment_norm"].as_f64().unwrap() >= 0.0);
        assert!(step["max_displacement_norm"].as_f64().unwrap() >= 0.0);
    }

    // Cross-validate CLI stdout and written files against the public solver API.
    let cfg = CaseConfig::from_file(&case_path).unwrap();
    let mesh = read_gmsh_22(&cfg.mesh_path).unwrap();
    let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg).unwrap();
    let dim = mesh.dim;
    let n_nodes = mesh.nodes.len();
    assert_eq!(
        stdout["n_free_dof"].as_u64().unwrap() as usize,
        result.report.n_free_dof
    );
    assert_eq!(
        stdout["n_staggers"].as_u64().unwrap() as usize,
        result.n_staggers
    );
    assert_eq!(
        stdout["n_load_steps"].as_u64().unwrap() as usize,
        result.load_steps.len()
    );
    assert_relative_eq!(
        stdout["relative_residual"].as_f64().unwrap(),
        result.report.relative_residual,
        max_relative = 0.0,
        epsilon = 1e-15
    );
    let result_max_damage = result.nodal_damage.iter().copied().fold(0.0_f64, f64::max);
    assert_relative_eq!(
        max_damage,
        result_max_damage,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        result.load_steps.last().unwrap().max_damage,
        result_max_damage,
        max_relative = 1e-12,
        epsilon = 1e-12
    );

    let json_path = dir.join("out/result.json");
    let exported: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    let u_json = json_f64_array(&exported, "u_full");
    assert_eq!(u_json.len(), n_nodes * dim);
    for (got, want) in u_json.iter().zip(&result.u_full) {
        assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-30);
    }
    let reaction_json = json_f64_array(&exported, "reaction_sum");
    for (got, want) in reaction_json.iter().zip(result.report.reaction_sum.iter()) {
        assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-6);
    }
    assert_eq!(
        exported["n_free_dof"].as_u64().unwrap() as usize,
        result.report.n_free_dof
    );
    let damage_json = json_f64_array(&exported, "nodal_damage");
    assert_eq!(damage_json.len(), n_nodes);
    for (got, want) in damage_json.iter().zip(&result.nodal_damage) {
        assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-30);
    }
    assert!(
        exported.get("nodal_equivalent_plastic_strain").is_none(),
        "phase-field JSON must not include PEEQ"
    );
    let json_text = std::fs::read_to_string(&json_path).unwrap();
    assert!(!json_text.contains("History"));

    let vtu_path = dir.join("out/result.vtu");
    let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
    assert!(vtu_text.contains("Name=\"Displacement\""));
    assert!(vtu_text.contains("Name=\"NodalVonMises\""));
    assert!(vtu_text.contains("Name=\"Damage\""));
    assert!(!vtu_text.contains("History"));
    let displacement = vtu_data_array(&vtu_text, "Displacement");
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
    }
    let vtu_vm = vtu_data_array(&vtu_text, "NodalVonMises");
    assert_eq!(vtu_vm.len(), n_nodes);
    for (got, want) in vtu_vm.iter().zip(&result.nodal_von_mises) {
        assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-30);
    }
    let vtu_damage = vtu_data_array(&vtu_text, "Damage");
    assert_eq!(vtu_damage.len(), n_nodes);
    for (got, want) in vtu_damage.iter().zip(&result.nodal_damage) {
        assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-30);
    }
    // The initial crack group nodes stay fixed at d = 1 in both files.
    for (node, point) in mesh.nodes.iter().enumerate() {
        if point[0].abs() < 1e-12 {
            assert_relative_eq!(vtu_damage[node], 1.0, epsilon = 1e-15);
            assert_relative_eq!(damage_json[node], 1.0, epsilon = 1e-15);
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_phase_field_solve_failure_exits_nonzero_without_output_files() {
    let dir = common::temp_dir("phase-field-cli-solve-fail");
    std::fs::write(dir.join("mesh.msh"), MSH_QUAD_STRIP).unwrap();
    let case_path = write_case_file(
        &dir,
        "case.json",
        &phase_field_case_json(
            "PlaneStrain",
            Some("left"),
            r#"{ "initial_increment": 0.5, "max_increment": 0.5, "max_iterations": 1 }"#,
        ),
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run rust-fem binary on failing phase-field case");
    assert!(
        !output.status.success(),
        "phase-field case with max_iterations = 1 must exit non-zero"
    );
    assert!(
        !output.stderr.is_empty(),
        "failing phase-field CLI must report an error"
    );
    assert!(
        output.stdout.is_empty(),
        "failing CLI must not print a report"
    );
    assert!(!dir.join("out/result.vtu").exists());
    assert!(!dir.join("out/result.json").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_phase_field_validation_failure_exits_nonzero_without_output_files() {
    let dir = common::temp_dir("phase-field-cli-validation-fail");
    std::fs::write(dir.join("mesh.msh"), MSH_QUAD_STRIP).unwrap();
    let plane_stress_case = write_case_file(
        &dir,
        "plane_stress.json",
        &phase_field_case_json(
            "PlaneStress",
            None,
            r#"{ "initial_increment": 0.5, "max_increment": 0.5 }"#,
        ),
    );
    let missing_crack_case = write_case_file(
        &dir,
        "missing_crack.json",
        &phase_field_case_json(
            "PlaneStrain",
            Some("no_such_group"),
            r#"{ "initial_increment": 0.5, "max_increment": 0.5 }"#,
        ),
    );

    for (name, case_path) in [
        ("plane stress", plane_stress_case),
        ("missing crack group", missing_crack_case),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
            .arg(&case_path)
            .output()
            .unwrap_or_else(|err| panic!("failed to run phase-field CLI for {name}: {err}"));
        assert!(
            !output.status.success(),
            "{name}: invalid phase-field case must exit non-zero"
        );
        assert!(
            !output.stderr.is_empty(),
            "{name}: invalid phase-field case must report an error"
        );
        assert!(output.stdout.is_empty(), "{name}: no report on failure");
        assert!(
            !dir.join("out/result.vtu").exists(),
            "{name}: no partial VTU"
        );
        assert!(
            !dir.join("out/result.json").exists(),
            "{name}: no partial JSON"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_linear_dispatch_remains_unchanged_without_fracture_fields() {
    let dir = common::temp_dir("phase-field-cli-linear-compat");
    std::fs::write(dir.join("mesh.msh"), MSH_QUAD_STRIP).unwrap();
    let case_path = write_case_file(
        &dir,
        "linear.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 210000.0, "poisson_ratio": 0.3, "kind": "PlaneStrain" },
            "dirichlet": [ { "group": "left", "components": [0, 1] } ],
            "surface_tractions": [ { "group": "right", "traction": [100.0, 0.0, 0.0] } ],
            "output_vtu": "out/result.vtu",
            "output_json": "out/result.json"
        }"#,
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run rust-fem binary on linear case");
    assert!(
        output.status.success(),
        "linear CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for key in [
        "n_load_steps",
        "n_staggers",
        "n_cutbacks",
        "final_load_factor",
        "max_damage",
        "load_steps",
    ] {
        assert!(
            stdout.get(key).is_none(),
            "linear CLI report must not include {key}"
        );
    }
    let vtu_text = std::fs::read_to_string(dir.join("out/result.vtu")).unwrap();
    assert!(vtu_text.contains("Name=\"Displacement\""));
    assert!(vtu_text.contains("Name=\"NodalVonMises\""));
    assert!(!vtu_text.contains("Name=\"Damage\""));
    assert!(!vtu_text.contains("History"));
    let exported: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("out/result.json")).unwrap())
            .unwrap();
    assert!(exported.get("u_full").is_some());
    assert!(exported.get("reaction_sum").is_some());
    assert!(exported.get("n_free_dof").is_some());
    assert!(exported.get("nodal_damage").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_dispatches_phase_field_tri3_tet4_hex8_and_outputs_damage() {
    let cases = [
        (
            "tri3",
            structured_quad(2, 1, 2.0, 1.0, true),
            false,
            "PlaneStrain",
            "[0, 1]",
            5.0_f64,
            "left",
        ),
        (
            "tet4",
            structured_hex(1, 1, 1, 2.0, 1.0, 1.0, true),
            true,
            "ThreeDimensional",
            "[0, 1, 2]",
            10.0_f64,
            "front",
        ),
        (
            "hex8",
            structured_hex(1, 1, 1, 2.0, 1.0, 1.0, false),
            false,
            "ThreeDimensional",
            "[0, 1, 2]",
            12.0_f64,
            "front",
        ),
    ];

    for (name, mesh, triangulate, kind, components, vtk_type, crack_group) in cases {
        let dir = common::temp_dir(&format!("phase-field-cli-{name}"));
        std::fs::write(dir.join("mesh.msh"), mesh_to_gmsh_22(&mesh, triangulate)).unwrap();
        let case_path = write_case_file(
            &dir,
            "case.json",
            &phase_field_case_json_with_components(
                kind,
                Some(crack_group),
                r#"{ "initial_increment": 0.5, "max_increment": 0.5, "max_iterations": 100 }"#,
                components,
            ),
        );

        let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
            .arg(&case_path)
            .output()
            .unwrap_or_else(|err| panic!("failed to run CLI for {name}: {err}"));
        assert!(
            output.status.success(),
            "{name} phase-field CLI failed: {}",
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
            "n_staggers",
            "n_cutbacks",
            "final_load_factor",
            "max_damage",
            "load_steps",
        ] {
            assert!(
                stdout.get(key).is_some(),
                "{name}: phase-field CLI report missing key {key}: {stdout}"
            );
        }
        assert_relative_eq!(
            stdout["final_load_factor"].as_f64().unwrap(),
            1.0,
            epsilon = 1e-12
        );

        let cfg = CaseConfig::from_file(&case_path).unwrap();
        let parsed_mesh = read_gmsh_22(&cfg.mesh_path).unwrap();
        let result = PhaseFieldStaticAnalysis::solve(&parsed_mesh, &cfg).unwrap();
        let dim = parsed_mesh.dim;
        let n_nodes = parsed_mesh.nodes.len();
        assert_eq!(
            stdout["n_nodes"].as_u64().unwrap() as usize,
            n_nodes,
            "{name}"
        );
        assert_eq!(
            stdout["n_elements"].as_u64().unwrap() as usize,
            parsed_mesh.domain_cells().len(),
            "{name}"
        );
        assert_eq!(
            stdout["n_free_dof"].as_u64().unwrap() as usize,
            result.report.n_free_dof,
            "{name}"
        );
        assert_eq!(
            stdout["n_staggers"].as_u64().unwrap() as usize,
            result.n_staggers,
            "{name}"
        );
        assert_eq!(
            stdout["n_load_steps"].as_u64().unwrap() as usize,
            result.load_steps.len(),
            "{name}"
        );
        let stdout_max_damage = stdout["max_damage"].as_f64().unwrap();
        let result_max_damage = result.nodal_damage.iter().copied().fold(0.0_f64, f64::max);
        assert_relative_eq!(
            stdout_max_damage,
            result_max_damage,
            max_relative = 1e-12,
            epsilon = 1e-12
        );

        let json_text = std::fs::read_to_string(dir.join("out/result.json")).unwrap();
        assert!(
            !json_text.contains("History"),
            "{name}: JSON must not write history"
        );
        let exported: serde_json::Value = serde_json::from_str(&json_text).unwrap();
        let u_json = json_f64_array(&exported, "u_full");
        assert_eq!(u_json.len(), n_nodes * dim, "{name}");
        for (got, want) in u_json.iter().zip(&result.u_full) {
            assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-30);
        }
        let reaction_json = json_f64_array(&exported, "reaction_sum");
        for (got, want) in reaction_json.iter().zip(result.report.reaction_sum.iter()) {
            assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-6);
        }
        assert_eq!(
            exported["n_free_dof"].as_u64().unwrap() as usize,
            result.report.n_free_dof,
            "{name}"
        );
        let damage_json = json_f64_array(&exported, "nodal_damage");
        assert_eq!(damage_json.len(), n_nodes, "{name}");
        for (got, want) in damage_json.iter().zip(&result.nodal_damage) {
            assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-30);
        }
        assert!(
            exported.get("nodal_equivalent_plastic_strain").is_none(),
            "{name}: phase-field JSON must not include PEEQ"
        );

        let vtu_text = std::fs::read_to_string(dir.join("out/result.vtu")).unwrap();
        assert!(vtu_text.contains("Name=\"Displacement\""), "{name}");
        assert!(vtu_text.contains("Name=\"NodalVonMises\""), "{name}");
        assert!(vtu_text.contains("Name=\"Damage\""), "{name}");
        assert!(!vtu_text.contains("History"), "{name}");
        assert!(
            vtu_text.contains(&format!(
                "NumberOfCells=\"{}\"",
                parsed_mesh.domain_cells().len()
            )),
            "{name}"
        );
        let vtu_types = vtu_data_array(&vtu_text, "types");
        assert_eq!(vtu_types.len(), parsed_mesh.domain_cells().len(), "{name}");
        for value in vtu_types {
            assert_relative_eq!(value, vtk_type, epsilon = 0.0);
        }
        let displacement = vtu_data_array(&vtu_text, "Displacement");
        assert_eq!(displacement.len(), n_nodes * 3, "{name}");
        for node in 0..n_nodes {
            for comp in 0..3 {
                let expected = if comp < dim {
                    result.u_full[node * dim + comp]
                } else {
                    0.0
                };
                assert_relative_eq!(
                    displacement[node * 3 + comp],
                    expected,
                    max_relative = 1e-14,
                    epsilon = 1e-30
                );
            }
        }
        let vtu_vm = vtu_data_array(&vtu_text, "NodalVonMises");
        assert_eq!(vtu_vm.len(), n_nodes, "{name}");
        for (got, want) in vtu_vm.iter().zip(&result.nodal_von_mises) {
            assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-30);
        }
        let vtu_damage = vtu_data_array(&vtu_text, "Damage");
        assert_eq!(vtu_damage.len(), n_nodes, "{name}");
        for (got, want) in vtu_damage.iter().zip(&result.nodal_damage) {
            assert_relative_eq!(got, want, max_relative = 1e-14, epsilon = 1e-30);
        }
        let mut crack_node_count = 0usize;
        for (node, p) in parsed_mesh.nodes.iter().enumerate() {
            let on_crack = if crack_group == "left" {
                p[0].abs() < 1e-12
            } else {
                p[1].abs() < 1e-12
            };
            if on_crack {
                crack_node_count += 1;
                assert_relative_eq!(result.nodal_damage[node], 1.0, epsilon = 1e-15);
                assert_relative_eq!(vtu_damage[node], 1.0, epsilon = 1e-15);
                assert_relative_eq!(damage_json[node], 1.0, epsilon = 1e-15);
            }
        }
        assert!(
            crack_node_count > 0,
            "{name}: crack group resolved no nodes"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
