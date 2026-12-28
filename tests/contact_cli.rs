//! Integration tests for Phase 4C contact CLI dispatch and result contract:
//! linear-elastic and J2 contact cases, extended CLI/VTU/JSON output fields,
//! deterministic serialization, and failure paths that leave no partial files.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use approx::assert_relative_eq;
use rust_fem::analysis::NonlinearStaticAnalysis;
use rust_fem::io::CaseConfig;
use rust_fem::mesh::read_gmsh_22;

/// Two stacked Quad4 blocks with distinct interface nodes. The master top edge
/// (physical tag 2, `master-top`) has outward normal +y; the slave bottom edge
/// (physical tag 1, `slave-bottom`) starts coincident with it.
const MSH_CONTACT_STACK_2D: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
4
1 1 "slave-bottom"
1 2 "master-top"
2 10 "master-domain"
2 20 "slave-domain"
$EndPhysicalNames
$Nodes
8
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 1.0 1.0 0.0
4 0.0 1.0 0.0
5 0.0 1.0 0.0
6 1.0 1.0 0.0
7 1.0 2.0 0.0
8 0.0 2.0 0.0
$EndNodes
$Elements
4
1 3 2 10 10 1 2 3 4
2 3 2 20 20 5 6 7 8
3 1 2 2 2 3 4
4 1 2 1 1 5 6
$EndElements
"#;

const LINEAR_MATERIAL: &str =
    r#"{ "youngs_modulus": 1000.0, "poisson_ratio": 0.3, "kind": "PlaneStrain" }"#;
const J2_MATERIAL: &str = r#"{
    "model": "J2Plasticity",
    "youngs_modulus": 1000.0,
    "poisson_ratio": 0.3,
    "kind": "PlaneStrain",
    "yield_stress": 0.5,
    "hardening_modulus": 10.0
}"#;

fn write_mesh(dir: &Path) {
    std::fs::write(dir.join("mesh.msh"), MSH_CONTACT_STACK_2D).unwrap();
}

fn write_case(dir: &Path, name: &str, json: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, json).unwrap();
    path
}

fn dirichlet_block(delta: f64) -> String {
    format!(
        r#"[
            {{ "node": 0, "components": [0, 1] }},
            {{ "node": 1, "components": [0, 1] }},
            {{ "node": 6, "components": [0], "value": 0.0 }},
            {{ "node": 6, "components": [1], "value": -{delta} }},
            {{ "node": 7, "components": [0], "value": 0.0 }},
            {{ "node": 7, "components": [1], "value": -{delta} }}
        ]"#
    )
}

fn contact_case_json(
    material: &str,
    delta: f64,
    contact: &str,
    nonlinear: &str,
    output_stem: &str,
) -> String {
    format!(
        r#"{{
            "mesh_path": "mesh.msh",
            "material": {material},
            "dirichlet": {},
            "contact": {contact},
            "nonlinear": {nonlinear},
            "output_vtu": "{output_stem}.vtu",
            "output_json": "{output_stem}.json"
        }}"#,
        dirichlet_block(delta)
    )
}

fn valid_contact_block() -> &'static str {
    r#"{ "pairs": [ { "master": "master-top", "slave": "slave-bottom", "penalty_stiffness": 2000.0 } ] }"#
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

fn json_f64_vec(value: &serde_json::Value) -> Vec<f64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect()
}

/// Assert the full CLI/VTU/JSON contact result contract for one successful run
/// and return the raw serialized texts to check determinism.
fn assert_contact_outputs(dir: &Path, case_path: &Path, output_stem: &str, is_j2: bool) {
    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(case_path)
        .output()
        .unwrap_or_else(|err| panic!("failed to run contact CLI case: {err}"));
    assert!(
        output.status.success(),
        "contact CLI failed: {}",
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
            "contact CLI report missing key {key}: {stdout}"
        );
    }
    let contact = stdout
        .get("contact")
        .expect("contact CLI report must include contact summary");
    assert_eq!(contact["n_contact_pairs"].as_u64().unwrap(), 1);
    assert_eq!(contact["n_active_contacts"].as_u64().unwrap(), 2);
    assert!(
        contact["max_penetration"].as_f64().unwrap() > 0.0,
        "contact compression must report positive penetration: {contact}"
    );
    let load_steps = stdout["load_steps"].as_array().unwrap();
    let contact_steps = contact["load_steps"].as_array().unwrap();
    assert!(!contact_steps.is_empty());
    assert_eq!(contact_steps.len(), load_steps.len());
    for (step, contact_step) in load_steps.iter().zip(contact_steps) {
        assert!(step["load_factor"].as_f64().unwrap() > 0.0);
        assert_eq!(
            contact_step["n_active_contacts"].as_u64().unwrap() as usize,
            2
        );
        assert!(contact_step["max_penetration"].as_f64().unwrap() > 0.0);
    }

    let cfg = CaseConfig::from_file(case_path).unwrap();
    let mesh = read_gmsh_22(&cfg.mesh_path).unwrap();
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap();
    let lib_contact = result.contact.as_ref().expect("library contact summary");
    let lib_pressure = result
        .nodal_contact_pressure
        .as_ref()
        .expect("library nodal contact pressure");
    assert_eq!(lib_contact.n_contact_pairs, 1);
    assert_eq!(lib_contact.n_active_contacts, 2);
    assert_eq!(lib_contact.load_steps.len(), result.load_steps.len());
    assert_relative_eq!(
        lib_contact.max_penetration,
        contact["max_penetration"].as_f64().unwrap(),
        max_relative = 1e-14,
        epsilon = 1e-30
    );
    for (lib_step, contact_step) in lib_contact.load_steps.iter().zip(contact_steps) {
        assert_eq!(
            contact_step["n_active_contacts"].as_u64().unwrap() as usize,
            lib_step.n_active_contacts
        );
        assert_relative_eq!(
            lib_step.max_penetration,
            contact_step["max_penetration"].as_f64().unwrap(),
            max_relative = 1e-14,
            epsilon = 1e-30
        );
    }
    assert_eq!(lib_pressure.len(), mesh.nodes.len());
    assert!(lib_pressure[4] > 0.0 && lib_pressure[5] > 0.0);
    for &value in lib_pressure.iter().take(4) {
        assert_relative_eq!(value, 0.0, epsilon = 0.0);
    }

    // JSON export contract.
    let json_path = dir.join(format!("{output_stem}.json"));
    let json_text = std::fs::read_to_string(&json_path).unwrap();
    let exported: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    for key in [
        "u_full",
        "reaction_sum",
        "n_free_dof",
        "nodal_contact_pressure",
        "contact",
    ] {
        assert!(
            exported.get(key).is_some(),
            "contact JSON export missing key {key}: {exported}"
        );
    }
    assert_eq!(exported["contact"], *contact);
    assert_eq!(
        exported["n_free_dof"].as_u64().unwrap() as usize,
        result.report.n_free_dof
    );
    let u_json = json_f64_vec(&exported["u_full"]);
    assert_eq!(u_json.len(), result.u_full.len());
    for (a, b) in u_json.iter().zip(&result.u_full) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    for (a, b) in json_f64_vec(&exported["reaction_sum"])
        .iter()
        .zip(result.report.reaction_sum.iter())
    {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-6);
    }
    let pressure_json = json_f64_vec(&exported["nodal_contact_pressure"]);
    assert_eq!(pressure_json.len(), lib_pressure.len());
    for (a, b) in pressure_json.iter().zip(lib_pressure) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    if is_j2 {
        let peeq = result
            .nodal_equivalent_plastic_strain
            .as_ref()
            .expect("J2 contact result must report PEEQ");
        assert!(peeq.iter().any(|&value| value > 0.0));
        let peeq_json = json_f64_vec(
            exported
                .get("nodal_equivalent_plastic_strain")
                .expect("J2 contact JSON must include PEEQ"),
        );
        assert_eq!(peeq_json.len(), peeq.len());
        for (a, b) in peeq_json.iter().zip(peeq) {
            assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
        }
    } else {
        assert!(result.nodal_equivalent_plastic_strain.is_none());
        assert!(
            exported.get("nodal_equivalent_plastic_strain").is_none(),
            "LinearElastic contact JSON must omit PEEQ: {exported}"
        );
    }

    // VTU final-step point data contract and deterministic field order.
    let vtu_path = dir.join(format!("{output_stem}.vtu"));
    let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
    let disp_pos = vtu_text.find("Name=\"Displacement\"").unwrap();
    let vm_pos = vtu_text.find("Name=\"NodalVonMises\"").unwrap();
    let pressure_pos = vtu_text.find("Name=\"ContactPressure\"").unwrap();
    assert!(disp_pos < vm_pos);
    assert!(vm_pos < pressure_pos);
    if is_j2 {
        let peeq_pos = vtu_text
            .find("Name=\"EquivalentPlasticStrain\"")
            .expect("J2 contact VTU must include PEEQ");
        assert!(vm_pos < peeq_pos);
        assert!(peeq_pos < pressure_pos);
        let peeq = result.nodal_equivalent_plastic_strain.as_ref().unwrap();
        let vtu_peeq = vtu_data_array(&vtu_text, "EquivalentPlasticStrain");
        assert_eq!(vtu_peeq.len(), peeq.len());
        for (a, b) in vtu_peeq.iter().zip(peeq) {
            assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
        }
    } else {
        assert!(
            !vtu_text.contains("EquivalentPlasticStrain"),
            "LinearElastic contact VTU must omit PEEQ"
        );
    }
    let displacement = vtu_data_array(&vtu_text, "Displacement");
    assert_eq!(displacement.len(), mesh.nodes.len() * 3);
    for node in 0..mesh.nodes.len() {
        for comp in 0..mesh.dim {
            assert_relative_eq!(
                displacement[node * 3 + comp],
                result.u_full[node * mesh.dim + comp],
                max_relative = 1e-14,
                epsilon = 1e-30
            );
        }
    }
    let vtu_vm = vtu_data_array(&vtu_text, "NodalVonMises");
    assert_eq!(vtu_vm.len(), result.nodal_von_mises.len());
    for (a, b) in vtu_vm.iter().zip(&result.nodal_von_mises) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    let vtu_pressure = vtu_data_array(&vtu_text, "ContactPressure");
    assert_eq!(vtu_pressure.len(), lib_pressure.len());
    for (a, b) in vtu_pressure.iter().zip(lib_pressure) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }

    // Repeated runs produce byte-identical stdout, JSON, and VTU output.
    let second = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(case_path)
        .output()
        .expect("run contact CLI case a second time");
    assert!(second.status.success());
    assert_eq!(
        second.stdout, output.stdout,
        "CLI stdout must be deterministic"
    );
    assert_eq!(
        std::fs::read_to_string(&json_path).unwrap(),
        json_text,
        "contact JSON export must be deterministic"
    );
    assert_eq!(
        std::fs::read_to_string(&vtu_path).unwrap(),
        vtu_text,
        "contact VTU export must be deterministic"
    );
}

#[test]
fn cli_dispatches_linear_elastic_contact_and_outputs_contract() {
    let dir = common::temp_dir("contact-cli-linear");
    write_mesh(&dir);
    let case_path = write_case(
        &dir,
        "case.json",
        &contact_case_json(
            LINEAR_MATERIAL,
            0.01,
            valid_contact_block(),
            r#"{ "initial_increment": 0.25 }"#,
            "out/result",
        ),
    );

    assert_contact_outputs(&dir, &case_path, "out/result", false);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_dispatches_j2_contact_and_outputs_contract() {
    let dir = common::temp_dir("contact-cli-j2");
    write_mesh(&dir);
    let case_path = write_case(
        &dir,
        "case.json",
        &contact_case_json(
            J2_MATERIAL,
            0.02,
            valid_contact_block(),
            r#"{ "initial_increment": 0.25 }"#,
            "out/result",
        ),
    );

    assert_contact_outputs(&dir, &case_path, "out/result", true);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_contact_validation_rejects_invalid_configs_and_materials_without_outputs() {
    let dir = common::temp_dir("contact-cli-invalid");
    write_mesh(&dir);

    let cases = [
        (
            "empty-pairs",
            LINEAR_MATERIAL,
            r#"{ "pairs": [] }"#,
            "CONTACT_CONFIG_INVALID",
        ),
        (
            "negative-penalty",
            LINEAR_MATERIAL,
            r#"{ "pairs": [ { "master": "master-top", "slave": "slave-bottom", "penalty_stiffness": -1.0 } ] }"#,
            "CONTACT_CONFIG_INVALID",
        ),
        (
            "same-group",
            LINEAR_MATERIAL,
            r#"{ "pairs": [ { "master": "master-top", "slave": "master-top" } ] }"#,
            "CONTACT_PAIR_INVALID",
        ),
        (
            "missing-group",
            LINEAR_MATERIAL,
            r#"{ "pairs": [ { "master": "ghost", "slave": "slave-bottom" } ] }"#,
            "CONTACT_GROUP_INVALID",
        ),
        (
            "neo-hookean",
            r#"{ "model": "NeoHookean", "youngs_modulus": 1000.0, "poisson_ratio": 0.3, "kind": "PlaneStrain" }"#,
            valid_contact_block(),
            "CONTACT_NOT_APPLICABLE",
        ),
        (
            "j2-plane-stress",
            r#"{
                "model": "J2Plasticity",
                "youngs_modulus": 1000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStress",
                "yield_stress": 0.5,
                "hardening_modulus": 10.0
            }"#,
            valid_contact_block(),
            "CONTACT_NOT_APPLICABLE",
        ),
    ];

    for (tag, material, contact, expected_code) in cases {
        let stem = format!("{tag}-out");
        let case_path = write_case(
            &dir,
            &format!("{tag}.json"),
            &contact_case_json(
                material,
                0.01,
                contact,
                r#"{ "initial_increment": 0.25 }"#,
                &stem,
            ),
        );
        let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
            .arg(&case_path)
            .output()
            .unwrap_or_else(|err| panic!("failed to run CLI for {tag}: {err}"));
        assert!(
            !output.status.success(),
            "{tag}: invalid contact case must exit non-zero"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(expected_code),
            "{tag}: expected {expected_code} in stderr, got: {stderr}"
        );
        assert!(
            output.stdout.is_empty(),
            "{tag}: failed case must not print a report"
        );
        assert!(
            !dir.join(format!("{stem}.vtu")).exists(),
            "{tag}: failed case must not write VTU"
        );
        assert!(
            !dir.join(format!("{stem}.json")).exists(),
            "{tag}: failed case must not write JSON"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_contact_solver_failure_exits_nonzero_and_writes_no_outputs() {
    let dir = common::temp_dir("contact-cli-solver-failure");
    write_mesh(&dir);
    let case_path = write_case(
        &dir,
        "case.json",
        &contact_case_json(
            LINEAR_MATERIAL,
            0.01,
            valid_contact_block(),
            r#"{ "initial_increment": 0.25, "max_steps": 1 }"#,
            "fail/result",
        ),
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run failing contact CLI case");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("nonlinear solve failed"),
        "expected structured solver failure, got: {stderr}"
    );
    assert!(output.stdout.is_empty());
    assert!(!dir.join("fail/result.vtu").exists());
    assert!(!dir.join("fail/result.json").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_non_contact_outputs_preserve_existing_contract() {
    let dir = common::temp_dir("contact-cli-non-contact");
    write_mesh(&dir);
    let case_path = write_case(
        &dir,
        "linear.json",
        &format!(
            r#"{{
                "mesh_path": "mesh.msh",
                "material": {LINEAR_MATERIAL},
                "dirichlet": [
                    {{ "node": 0, "components": [0, 1] }},
                    {{ "node": 1, "components": [0, 1] }},
                    {{ "node": 4, "components": [0, 1] }},
                    {{ "node": 6, "components": [0], "value": 0.0 }},
                    {{ "node": 6, "components": [1], "value": -0.01 }},
                    {{ "node": 7, "components": [0], "value": 0.0 }},
                    {{ "node": 7, "components": [1], "value": -0.01 }}
                ],
                "body_force": [0.0, -1.0, 0.0],
                "output_vtu": "linear.vtu",
                "output_json": "linear.json"
            }}"#
        ),
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rust-fem"))
        .arg(&case_path)
        .output()
        .expect("run non-contact linear CLI case");
    assert!(
        output.status.success(),
        "non-contact linear CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(stdout.get("contact").is_none());
    assert!(stdout.get("load_steps").is_none());

    let exported: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("linear.json")).unwrap()).unwrap();
    assert!(exported.get("contact").is_none());
    assert!(exported.get("nodal_contact_pressure").is_none());
    assert!(exported.get("u_full").is_some());
    assert!(exported.get("reaction_sum").is_some());
    assert!(exported.get("n_free_dof").is_some());

    let vtu_text = std::fs::read_to_string(dir.join("linear.vtu")).unwrap();
    assert!(vtu_text.contains("Name=\"Displacement\""));
    assert!(vtu_text.contains("Name=\"NodalVonMises\""));
    assert!(!vtu_text.contains("ContactPressure"));

    let _ = std::fs::remove_dir_all(&dir);
}
