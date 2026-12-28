//! Integration tests for Phase 4C contact configuration parsing, validation
//! codes, automatic penalty helpers, and nonlinear result serialization
//! compatibility.

use std::path::{Path, PathBuf};

use approx::assert_relative_eq;
use rust_fem::analysis::{
    AnalysisReport, ContactLoadStepSummary, ContactSummary, NonlinearAnalysisResult,
};
use rust_fem::contact::{
    AUTO_PENALTY_FACTOR, ContactMaterial, automatic_penalty_stiffness,
    harmonic_mean_youngs_modulus, min_master_characteristic_size, resolve_penalty_contact_pairs,
    resolve_penalty_stiffness, validate_penalty_stiffness,
};
use rust_fem::error::FemError;
use rust_fem::io::{
    CaseConfig, ContactConfig, ContactPairConfig, FractureConfig, FractureModel, MaterialSpec,
    ShellConfig, write_nonlinear_json_result,
};
use rust_fem::material::{ElasticityKind, LinearElastic, MaterialModel};
use rust_fem::mesh::{PhysicalGroup, structured_hex, structured_quad};
use rust_fem::validation::{ValidationCode, ValidationIssue, ValidationTarget, validate};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-contact-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_case(dir: &Path, name: &str, json: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, json).unwrap();
    path
}

fn pair(master: &str, slave: &str, penalty_stiffness: Option<f64>) -> ContactPairConfig {
    ContactPairConfig {
        master: master.into(),
        slave: slave.into(),
        penalty_stiffness,
    }
}

fn contact(pairs: Vec<ContactPairConfig>) -> Option<ContactConfig> {
    Some(ContactConfig { pairs })
}

fn case(model: MaterialModel, kind: ElasticityKind, contact: Option<ContactConfig>) -> CaseConfig {
    let is_j2 = model == MaterialModel::J2Plasticity;
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: MaterialSpec {
            model,
            youngs_modulus: 200.0e9,
            poisson_ratio: 0.3,
            kind,
            yield_stress: is_j2.then_some(250.0e6),
            hardening_modulus: is_j2.then_some(10.0e9),
        },
        dirichlet: Vec::new(),
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0; 3],
        output_vtu: None,
        output_json: None,
        nonlinear: None,
        fracture: None,
        shell: None,
        contact,
    }
}

fn has_code(issues: &[ValidationIssue], code: ValidationCode) -> bool {
    issues.iter().any(|issue| issue.code == code)
}

fn assert_code_only(issues: &[ValidationIssue], code: ValidationCode) {
    assert!(!issues.is_empty(), "expected {code}, got no issues");
    assert!(
        issues.iter().all(|issue| issue.code == code),
        "expected only {code}, got {issues:#?}"
    );
}

fn assert_target_field(issues: &[ValidationIssue], field: &str) {
    assert!(
        issues.iter().any(|issue| matches!(
            &issue.target,
            ValidationTarget::ConfigField(path) if path == field
        )),
        "missing target {field}: {issues:#?}"
    );
}

fn valid_fracture_config() -> FractureConfig {
    FractureConfig {
        model: FractureModel::PhaseFieldAT2,
        critical_energy_release_rate: 2.7,
        length_scale: 0.1,
        residual_stiffness: 1.0e-8,
        initial_crack_group: None,
        damage_tolerance: 1.0e-6,
    }
}

#[test]
fn contact_validation_code_strings_are_stable() {
    assert_eq!(
        ValidationCode::ContactConfigInvalid.as_str(),
        "CONTACT_CONFIG_INVALID"
    );
    assert_eq!(
        ValidationCode::ContactNotApplicable.as_str(),
        "CONTACT_NOT_APPLICABLE"
    );
    assert_eq!(
        ValidationCode::ContactPairInvalid.as_str(),
        "CONTACT_PAIR_INVALID"
    );
    assert_eq!(
        ValidationCode::ContactGroupInvalid.as_str(),
        "CONTACT_GROUP_INVALID"
    );
}

#[test]
fn contact_config_parses_defaults_and_round_trips() {
    let dir = temp_dir("parse");
    let case_path = write_case(
        &dir,
        "contact.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "youngs_modulus": 200000000000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain"
            },
            "contact": {
                "pairs": [
                    { "master": "top", "slave": "bottom" },
                    { "master": "left", "slave": "right", "penalty_stiffness": 1500000000000.0 }
                ]
            }
        }"#,
    );
    let cfg = CaseConfig::from_file(&case_path).unwrap();
    let parsed = cfg.contact.as_ref().expect("contact config");
    assert_eq!(parsed.pairs.len(), 2);
    assert_eq!(parsed.pairs[0], pair("top", "bottom", None));
    assert_eq!(parsed.pairs[1].penalty_stiffness, Some(1_500_000_000_000.0));
    assert_relative_eq!(
        parsed.pairs[1].penalty_stiffness.unwrap(),
        1.5e12,
        max_relative = 1e-12
    );

    let serialized: serde_json::Value = serde_json::to_value(&cfg).unwrap();
    assert!(serialized["contact"]["pairs"].is_array());
    assert!(
        serialized["contact"]["pairs"][0]
            .get("penalty_stiffness")
            .is_none(),
        "omitted penalty_stiffness must stay omitted: {serialized}"
    );
    assert_relative_eq!(
        serialized["contact"]["pairs"][1]["penalty_stiffness"]
            .as_f64()
            .unwrap(),
        1.5e12,
        max_relative = 1e-12
    );

    let round_trip: CaseConfig =
        serde_json::from_str(&serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(round_trip, cfg);

    // Configurations without a contact block keep their existing serialized shape.
    let legacy_path = write_case(
        &dir,
        "legacy.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "youngs_modulus": 200000000000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain"
            }
        }"#,
    );
    let legacy = CaseConfig::from_file(&legacy_path).unwrap();
    assert!(legacy.contact.is_none());
    let legacy_value: serde_json::Value = serde_json::to_value(&legacy).unwrap();
    assert!(legacy_value.get("contact").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn contact_missing_pairs_and_fields_parse_for_stable_validation_errors() {
    let dir = temp_dir("missing");
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);

    let empty_block_path = write_case(
        &dir,
        "empty_block.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "youngs_modulus": 200000000000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain"
            },
            "contact": {}
        }"#,
    );
    let empty_block = CaseConfig::from_file(&empty_block_path).unwrap();
    assert_eq!(
        empty_block.contact,
        Some(ContactConfig { pairs: Vec::new() })
    );
    let issues = validate(&mesh, &empty_block);
    assert_code_only(&issues, ValidationCode::ContactConfigInvalid);
    assert_target_field(&issues, "contact.pairs");

    let missing_pair_fields_path = write_case(
        &dir,
        "missing_pair_fields.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "youngs_modulus": 200000000000.0,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain"
            },
            "contact": { "pairs": [ {} ] }
        }"#,
    );
    let missing_pair_fields = CaseConfig::from_file(&missing_pair_fields_path).unwrap();
    assert_eq!(
        missing_pair_fields.contact.as_ref().unwrap().pairs[0],
        pair("", "", None)
    );
    let issues = validate(&mesh, &missing_pair_fields);
    assert_code_only(&issues, ValidationCode::ContactPairInvalid);
    assert_target_field(&issues, "contact.pairs[0].master");
    assert_target_field(&issues, "contact.pairs[0].slave");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn penalty_helpers_follow_documented_formula_and_reject_invalid_inputs() {
    assert_eq!(AUTO_PENALTY_FACTOR, 10.0);

    let e_master = 200.0e9;
    let e_slave = 100.0e9;
    let expected_e_ref = 2.0 * e_master * e_slave / (e_master + e_slave);
    let e_ref = harmonic_mean_youngs_modulus(e_master, e_slave).unwrap();
    assert_relative_eq!(e_ref, expected_e_ref, max_relative = 1e-12);
    assert_relative_eq!(e_ref, 400.0e9 / 3.0, max_relative = 1e-12);

    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(harmonic_mean_youngs_modulus(bad, e_slave).is_err());
        assert!(harmonic_mean_youngs_modulus(e_master, bad).is_err());
    }

    let h_ref = 0.5;
    let expected_k = 10.0 * expected_e_ref / h_ref;
    let k = automatic_penalty_stiffness(e_master, e_slave, h_ref).unwrap();
    assert_relative_eq!(k, expected_k, max_relative = 1e-12);

    for bad_h in [0.0, -0.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(automatic_penalty_stiffness(e_master, e_slave, bad_h).is_err());
    }

    assert_relative_eq!(
        validate_penalty_stiffness(1.0e12).unwrap(),
        1.0e12,
        max_relative = 1e-12
    );
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(validate_penalty_stiffness(bad).is_err());
    }

    // Explicit penalty overrides the automatic formula and does not depend on
    // material moduli or reference size.
    assert_relative_eq!(
        resolve_penalty_stiffness(Some(5.0e9), 0.0, 0.0, 0.0).unwrap(),
        5.0e9,
        max_relative = 1e-12
    );
    assert_relative_eq!(
        resolve_penalty_stiffness(None, e_master, e_slave, h_ref).unwrap(),
        expected_k,
        max_relative = 1e-12
    );
    assert!(resolve_penalty_stiffness(Some(-1.0), e_master, e_slave, h_ref).is_err());
    assert!(resolve_penalty_stiffness(None, e_master, e_slave, 0.0).is_err());
}

#[test]
fn min_master_characteristic_size_uses_minimum_boundary_length() {
    // 2D: nx = 2, ny = 2 over 4 x 2 -> top edges length 2.0, left edges length 1.0.
    let mesh_2d = structured_quad(2, 2, 4.0, 2.0, false);
    assert_relative_eq!(
        min_master_characteristic_size(&mesh_2d, 3).unwrap(),
        2.0,
        max_relative = 1e-12
    );
    assert_relative_eq!(
        min_master_characteristic_size(&mesh_2d, 4).unwrap(),
        1.0,
        max_relative = 1e-12
    );

    // 3D: face characteristic length is sqrt(face area); a 2 x 1 face has
    // characteristic length sqrt(2).
    let mesh_3d = structured_hex(1, 1, 1, 2.0, 1.0, 1.0, false);
    assert_relative_eq!(
        min_master_characteristic_size(&mesh_3d, 6).unwrap(),
        2.0_f64.sqrt(),
        max_relative = 1e-12
    );

    assert!(min_master_characteristic_size(&mesh_2d, 999).is_err());

    let mut invalid_dim = mesh_2d.clone();
    invalid_dim.dim = 4;
    assert!(min_master_characteristic_size(&invalid_dim, 3).is_err());
}

#[test]
fn contact_validation_accepts_supported_material_and_dimension_combinations() {
    let mesh_2d = structured_quad(2, 2, 2.0, 1.0, false);
    let mesh_3d = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);

    let pairs_2d = || {
        contact(vec![
            pair("bottom", "top", Some(1.0e12)),
            pair("left", "right", None),
        ])
    };
    let pairs_3d = || {
        contact(vec![
            pair("bottom", "top", None),
            pair("left", "right", Some(2.0e12)),
        ])
    };

    for kind in [ElasticityKind::PlaneStress, ElasticityKind::PlaneStrain] {
        let cfg = case(MaterialModel::LinearElastic, kind, pairs_2d());
        assert_eq!(validate(&mesh_2d, &cfg), Vec::new(), "{kind:?}");
    }

    let cfg = case(
        MaterialModel::LinearElastic,
        ElasticityKind::ThreeDimensional,
        pairs_3d(),
    );
    assert_eq!(validate(&mesh_3d, &cfg), Vec::new());

    let cfg = case(
        MaterialModel::J2Plasticity,
        ElasticityKind::PlaneStrain,
        pairs_2d(),
    );
    assert_eq!(validate(&mesh_2d, &cfg), Vec::new());

    let cfg = case(
        MaterialModel::J2Plasticity,
        ElasticityKind::ThreeDimensional,
        pairs_3d(),
    );
    assert_eq!(validate(&mesh_3d, &cfg), Vec::new());

    // Numeric boundary tags resolve through the same physical-group rules.
    let cfg = case(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        contact(vec![pair("3", "1", None)]),
    );
    assert_eq!(validate(&mesh_2d, &cfg), Vec::new());
}

#[test]
fn contact_validation_rejects_unsupported_material_and_fracture_combinations() {
    let mesh_2d = structured_quad(2, 2, 2.0, 1.0, false);
    let valid_contact = || contact(vec![pair("top", "bottom", None)]);

    let cfg = case(
        MaterialModel::NeoHookean,
        ElasticityKind::PlaneStrain,
        valid_contact(),
    );
    let issues = validate(&mesh_2d, &cfg);
    assert!(
        has_code(&issues, ValidationCode::ContactNotApplicable),
        "{issues:#?}"
    );

    let cfg = case(
        MaterialModel::J2Plasticity,
        ElasticityKind::PlaneStress,
        valid_contact(),
    );
    let issues = validate(&mesh_2d, &cfg);
    assert!(
        has_code(&issues, ValidationCode::ContactNotApplicable),
        "{issues:#?}"
    );

    let mut cfg = case(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        valid_contact(),
    );
    cfg.fracture = Some(valid_fracture_config());
    let issues = validate(&mesh_2d, &cfg);
    assert!(
        has_code(&issues, ValidationCode::ContactNotApplicable),
        "{issues:#?}"
    );

    // Shell + contact rejection remains owned by the Phase 4B shell contract.
    let mut cfg = case(
        MaterialModel::LinearElastic,
        ElasticityKind::Shell,
        valid_contact(),
    );
    cfg.shell = Some(ShellConfig {
        thickness: 0.01,
        pressure: 0.0,
    });
    let issues = validate(&mesh_2d, &cfg);
    assert_code_only(&issues, ValidationCode::ShellNotApplicable);
}

#[test]
fn contact_validation_rejects_invalid_pairs_groups_and_penalties() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);

    let cfg = case(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        contact(Vec::new()),
    );
    let issues = validate(&mesh, &cfg);
    assert_code_only(&issues, ValidationCode::ContactConfigInvalid);
    assert_target_field(&issues, "contact.pairs");

    for penalty in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let cfg = case(
            MaterialModel::LinearElastic,
            ElasticityKind::PlaneStrain,
            contact(vec![pair("top", "bottom", Some(penalty))]),
        );
        let issues = validate(&mesh, &cfg);
        assert_code_only(&issues, ValidationCode::ContactConfigInvalid);
        assert_target_field(&issues, "contact.pairs[0].penalty_stiffness");
    }

    // Same group by name or via numeric tag alias.
    for (master, slave) in [("top", "top"), ("top", "3")] {
        let cfg = case(
            MaterialModel::LinearElastic,
            ElasticityKind::PlaneStrain,
            contact(vec![pair(master, slave, None)]),
        );
        let issues = validate(&mesh, &cfg);
        assert_code_only(&issues, ValidationCode::ContactPairInvalid);
        assert_target_field(&issues, "contact.pairs[0]");
    }

    // Empty or whitespace-only group names.
    for (master, slave, field) in [
        ("", "bottom", "contact.pairs[0].master"),
        ("top", "   ", "contact.pairs[0].slave"),
    ] {
        let cfg = case(
            MaterialModel::LinearElastic,
            ElasticityKind::PlaneStrain,
            contact(vec![pair(master, slave, None)]),
        );
        let issues = validate(&mesh, &cfg);
        assert_code_only(&issues, ValidationCode::ContactPairInvalid);
        assert_target_field(&issues, field);
    }

    // Unknown, non-boundary, numeric non-boundary, and empty declared groups.
    for (master, slave, field) in [
        ("nope", "bottom", "contact.pairs[0].master"),
        ("top", "nope", "contact.pairs[0].slave"),
        ("domain", "bottom", "contact.pairs[0].master"),
        ("10", "bottom", "contact.pairs[0].master"),
        ("999", "top", "contact.pairs[0].master"),
    ] {
        let cfg = case(
            MaterialModel::LinearElastic,
            ElasticityKind::PlaneStrain,
            contact(vec![pair(master, slave, None)]),
        );
        let issues = validate(&mesh, &cfg);
        assert_code_only(&issues, ValidationCode::ContactGroupInvalid);
        assert_target_field(&issues, field);
    }

    let mut ghost_mesh = mesh.clone();
    ghost_mesh.physical_groups.push(PhysicalGroup {
        dimension: 1,
        tag: 99,
        name: Some("ghost".into()),
    });
    let cfg = case(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        contact(vec![pair("ghost", "bottom", None)]),
    );
    let issues = validate(&ghost_mesh, &cfg);
    assert_code_only(&issues, ValidationCode::ContactGroupInvalid);
    assert_target_field(&issues, "contact.pairs[0].master");
}

#[test]
fn validation_and_solver_share_contact_group_resolution_errors() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let mut ghost_mesh = mesh.clone();
    ghost_mesh.physical_groups.push(PhysicalGroup {
        dimension: 1,
        tag: 99,
        name: Some("ghost".into()),
    });
    let material = ContactMaterial::LinearElastic(
        LinearElastic::new(200.0e9, 0.3, ElasticityKind::PlaneStrain).unwrap(),
    );
    let cases: [(&rust_fem::mesh::Mesh, &str, &str, ValidationCode, &str); 7] = [
        (
            &mesh,
            "",
            "bottom",
            ValidationCode::ContactPairInvalid,
            "contact.pairs[0].master",
        ),
        (
            &mesh,
            "top",
            "   ",
            ValidationCode::ContactPairInvalid,
            "contact.pairs[0].slave",
        ),
        (
            &mesh,
            "nope",
            "bottom",
            ValidationCode::ContactGroupInvalid,
            "contact.pairs[0].master",
        ),
        (
            &mesh,
            "top",
            "nope",
            ValidationCode::ContactGroupInvalid,
            "contact.pairs[0].slave",
        ),
        (
            &mesh,
            "domain",
            "bottom",
            ValidationCode::ContactGroupInvalid,
            "contact.pairs[0].master",
        ),
        (
            &mesh,
            "10",
            "bottom",
            ValidationCode::ContactGroupInvalid,
            "contact.pairs[0].master",
        ),
        (
            &ghost_mesh,
            "ghost",
            "bottom",
            ValidationCode::ContactGroupInvalid,
            "contact.pairs[0].master",
        ),
    ];

    for (case_mesh, master, slave, expected_code, expected_field) in cases {
        let cfg = case(
            MaterialModel::LinearElastic,
            ElasticityKind::PlaneStrain,
            contact(vec![pair(master, slave, None)]),
        );
        let issues = validate(case_mesh, &cfg);
        let issue = issues
            .iter()
            .find(|issue| {
                matches!(
                    &issue.target,
                    ValidationTarget::ConfigField(path) if path == expected_field
                )
            })
            .unwrap_or_else(|| panic!("missing {expected_field} issue: {issues:#?}"));
        assert_eq!(issue.code, expected_code);

        let error =
            resolve_penalty_contact_pairs(case_mesh, cfg.contact.as_ref().unwrap(), &material)
                .expect_err("invalid contact group must fail solver resolution");
        match error {
            FemError::Config(message) => assert_eq!(
                message, issue.message,
                "validation and solver resolution messages drifted for {master:?}/{slave:?}"
            ),
            other => panic!("expected FemError::Config, got {other:?}"),
        }
    }
}

#[test]
fn invalid_contact_validation_does_not_create_partial_outputs() {
    let dir = temp_dir("no-partial");
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let mut cfg = case(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        contact(vec![pair("top", "top", Some(-1.0))]),
    );
    cfg.output_vtu = Some(dir.join("must_not_exist.vtu"));
    cfg.output_json = Some(dir.join("must_not_exist.json"));

    let issues = validate(&mesh, &cfg);
    assert!(has_code(&issues, ValidationCode::ContactConfigInvalid));
    assert!(has_code(&issues, ValidationCode::ContactPairInvalid));
    assert!(!cfg.output_vtu.as_ref().unwrap().exists());
    assert!(!cfg.output_json.as_ref().unwrap().exists());

    let _ = std::fs::remove_dir_all(&dir);
}

fn sample_result(
    contact: Option<ContactSummary>,
    nodal_contact_pressure: Option<Vec<f64>>,
) -> NonlinearAnalysisResult {
    NonlinearAnalysisResult {
        report: AnalysisReport {
            n_nodes: 2,
            n_elements: 1,
            n_total_dof: 4,
            n_free_dof: 4,
            relative_residual: 0.0,
            equilibrium_rel_error: 0.0,
            max_displacement_norm: 0.5,
            reaction_sum: [0.0; 3],
        },
        u_full: vec![0.25; 4],
        reaction_forces: vec![0.0; 4],
        nodal_von_mises: vec![1.0; 2],
        nodal_equivalent_plastic_strain: None,
        load_steps: Vec::new(),
        n_newton_iterations: 0,
        n_cutbacks: 0,
        contact,
        nodal_contact_pressure,
    }
}

#[test]
fn nonlinear_result_contact_fields_serialize_and_skip_compatibly() {
    let legacy = sample_result(None, None);
    let value = serde_json::to_value(&legacy).unwrap();
    assert!(value.get("contact").is_none(), "{value}");
    assert!(value.get("nodal_contact_pressure").is_none(), "{value}");
    let report = serde_json::to_value(legacy.cli_report()).unwrap();
    assert!(report.get("contact").is_none(), "{report}");

    let summary = ContactSummary {
        n_contact_pairs: 2,
        n_active_contacts: 3,
        max_penetration: 0.0025,
        load_steps: vec![ContactLoadStepSummary {
            n_active_contacts: 3,
            max_penetration: 0.0025,
        }],
    };
    let with_contact = sample_result(Some(summary.clone()), Some(vec![0.0, 12.5]));
    let value = serde_json::to_value(&with_contact).unwrap();
    assert_eq!(value["contact"]["n_contact_pairs"], 2);
    assert_eq!(value["contact"]["n_active_contacts"], 3);
    assert_relative_eq!(
        value["contact"]["max_penetration"].as_f64().unwrap(),
        0.0025,
        max_relative = 1e-12
    );
    assert_eq!(value["contact"]["load_steps"][0]["n_active_contacts"], 3);
    assert_eq!(value["nodal_contact_pressure"].as_array().unwrap().len(), 2);
    let report = serde_json::to_value(with_contact.cli_report()).unwrap();
    assert_eq!(report["contact"], value["contact"]);

    // JSON export stays byte/semantically compatible without contact fields and
    // includes them when present.
    let dir = temp_dir("json-export");
    let legacy_path = dir.join("legacy.json");
    write_nonlinear_json_result(&legacy_path, &legacy).unwrap();
    let legacy_export: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&legacy_path).unwrap()).unwrap();
    assert!(legacy_export.get("contact").is_none());
    assert!(legacy_export.get("nodal_contact_pressure").is_none());
    assert!(legacy_export.get("u_full").is_some());
    assert!(legacy_export.get("reaction_sum").is_some());
    assert!(legacy_export.get("n_free_dof").is_some());

    let contact_path = dir.join("contact.json");
    write_nonlinear_json_result(&contact_path, &with_contact).unwrap();
    let contact_export: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&contact_path).unwrap()).unwrap();
    assert_eq!(contact_export["contact"], value["contact"]);
    assert_eq!(
        contact_export["nodal_contact_pressure"],
        value["nodal_contact_pressure"]
    );

    let _ = std::fs::remove_dir_all(&dir);
}
