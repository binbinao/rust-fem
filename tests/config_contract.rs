mod common;

use std::path::{Path, PathBuf};

use approx::{assert_abs_diff_eq, assert_relative_eq};
use rust_fem::io::{CaseConfig, FractureConfig, FractureModel, MaterialSpec, NonlinearConfig};

fn assert_optional_f64_approx(actual: Option<f64>, expected: Option<f64>) {
    match (actual, expected) {
        (Some(got), Some(want)) => {
            assert_relative_eq!(got, want, max_relative = 1e-12, epsilon = 1e-12);
        }
        (None, None) => {}
        other => panic!("optional float mismatch: {other:?}"),
    }
}

fn assert_nonlinear_config_values_approx(actual: &NonlinearConfig, expected: &NonlinearConfig) {
    assert_relative_eq!(
        actual.initial_increment,
        expected.initial_increment,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        actual.min_increment,
        expected.min_increment,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        actual.max_increment,
        expected.max_increment,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_eq!(actual.max_iterations, expected.max_iterations);
    assert_relative_eq!(
        actual.residual_tolerance,
        expected.residual_tolerance,
        max_relative = 1e-12,
        epsilon = 1e-20
    );
    assert_relative_eq!(
        actual.displacement_tolerance,
        expected.displacement_tolerance,
        max_relative = 1e-12,
        epsilon = 1e-20
    );
    assert_eq!(actual.max_steps, expected.max_steps);
}

fn assert_nonlinear_config_optional_approx(
    actual: Option<NonlinearConfig>,
    expected: Option<NonlinearConfig>,
) {
    match (actual, expected) {
        (Some(got), Some(want)) => assert_nonlinear_config_values_approx(&got, &want),
        (None, None) => {}
        other => panic!("nonlinear config mismatch: {other:?}"),
    }
}

fn assert_material_spec_approx(actual: &MaterialSpec, expected: &MaterialSpec) {
    assert_eq!(actual.model, expected.model);
    assert_eq!(actual.kind, expected.kind);
    assert_relative_eq!(
        actual.youngs_modulus,
        expected.youngs_modulus,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        actual.poisson_ratio,
        expected.poisson_ratio,
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    assert_optional_f64_approx(actual.yield_stress, expected.yield_stress);
    assert_optional_f64_approx(actual.hardening_modulus, expected.hardening_modulus);
}

fn assert_fracture_config_approx(actual: &FractureConfig, expected: &FractureConfig) {
    assert_eq!(actual.model, expected.model);
    assert_relative_eq!(
        actual.critical_energy_release_rate,
        expected.critical_energy_release_rate,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        actual.length_scale,
        expected.length_scale,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        actual.residual_stiffness,
        expected.residual_stiffness,
        max_relative = 1e-12,
        epsilon = 1e-20
    );
    assert_eq!(actual.initial_crack_group, expected.initial_crack_group);
    assert_relative_eq!(
        actual.damage_tolerance,
        expected.damage_tolerance,
        max_relative = 1e-12,
        epsilon = 1e-20
    );
}

fn assert_fracture_config_optional_approx(
    actual: Option<&FractureConfig>,
    expected: Option<&FractureConfig>,
) {
    match (actual, expected) {
        (Some(got), Some(want)) => assert_fracture_config_approx(got, want),
        (None, None) => {}
        other => panic!("fracture config mismatch: {other:?}"),
    }
}

fn assert_case_config_approx(actual: &CaseConfig, expected: &CaseConfig) {
    assert_eq!(actual.mesh_path, expected.mesh_path);
    assert_material_spec_approx(&actual.material, &expected.material);
    assert_nonlinear_config_optional_approx(actual.nonlinear, expected.nonlinear);
    assert_fracture_config_optional_approx(actual.fracture.as_ref(), expected.fracture.as_ref());
    assert_eq!(actual.dirichlet.len(), expected.dirichlet.len());
    for (got, want) in actual.dirichlet.iter().zip(&expected.dirichlet) {
        assert_eq!(got.group, want.group);
        assert_eq!(got.node, want.node);
        assert_eq!(got.components, want.components);
        assert_optional_f64_approx(got.value, want.value);
    }
    assert_eq!(
        actual.surface_tractions.len(),
        expected.surface_tractions.len()
    );
    for (got, want) in actual
        .surface_tractions
        .iter()
        .zip(&expected.surface_tractions)
    {
        assert_eq!(got.group, want.group);
        for (a, b) in got.traction.iter().zip(&want.traction) {
            assert_relative_eq!(*a, *b, max_relative = 1e-12, epsilon = 1e-12);
        }
    }
    assert_eq!(actual.nodal_forces.len(), expected.nodal_forces.len());
    for (got, want) in actual.nodal_forces.iter().zip(&expected.nodal_forces) {
        assert_eq!(got.node, want.node);
        for (a, b) in got.force.iter().zip(&want.force) {
            assert_relative_eq!(*a, *b, max_relative = 1e-12, epsilon = 1e-12);
        }
    }
    for (a, b) in actual.body_force.iter().zip(&expected.body_force) {
        assert_relative_eq!(*a, *b, max_relative = 1e-12, epsilon = 1e-12);
    }
    assert_eq!(actual.output_vtu, expected.output_vtu);
    assert_eq!(actual.output_json, expected.output_json);
}

fn write_case(dir: &Path, name: &str, json: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, json).unwrap();
    path
}

const FULL_CASE: &str = r#"{
    "mesh_path": "mesh.msh",
    "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
    "dirichlet": [
        { "group": "left", "components": [0, 1] },
        { "node": 2, "components": [0], "value": 0.001 }
    ],
    "surface_tractions": [ { "group": "right", "traction": [1000000.0, 0.0, 0.0] } ],
    "nodal_forces": [ { "node": 3, "force": [10.0, 0.0, 0.0] } ],
    "body_force": [0.0, -9.81, 0.0],
    "output_vtu": "out/result.vtu",
    "output_json": "out/result.json"
}"#;

#[test]
fn config_serializes_round_trips_and_saves_relative_paths() {
    let dir = common::temp_dir("config-contract-roundtrip");
    let case_path = write_case(&dir, "case.json", FULL_CASE);

    let cfg = CaseConfig::from_file(&case_path).unwrap();
    let serialized = serde_json::to_string_pretty(&cfg).unwrap();
    let reparsed: CaseConfig = serde_json::from_str(&serialized).unwrap();
    assert_eq!(reparsed, cfg);

    // Saving beside the original case keeps project-relative paths.
    let same_dir_save = dir.join("case_saved.json");
    cfg.save_to_file(&same_dir_save).unwrap();
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&same_dir_save).unwrap()).unwrap();
    assert_eq!(saved["mesh_path"], "mesh.msh");
    assert_eq!(saved["output_vtu"], "out/result.vtu");
    assert_eq!(saved["output_json"], "out/result.json");
    assert_eq!(saved["body_force"], serde_json::json!([0.0, -9.81, 0.0]));
    let reloaded = CaseConfig::from_file(&same_dir_save).unwrap();
    assert_eq!(reloaded, cfg);

    // Saving into a nested directory rebases paths relative to the new case.json.
    let nested_save = dir.join("nested/deeper/case.json");
    cfg.save_to_file(&nested_save).unwrap();
    let saved_nested: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&nested_save).unwrap()).unwrap();
    assert_eq!(saved_nested["mesh_path"], "../../mesh.msh");
    assert_eq!(saved_nested["output_vtu"], "../../out/result.vtu");
    assert_eq!(saved_nested["output_json"], "../../out/result.json");
    let nested_reloaded = CaseConfig::from_file(&nested_save).unwrap();
    assert_eq!(nested_reloaded, cfg);
    // Original config is not mutated by saving.
    assert_eq!(cfg.mesh_path, dir.join("mesh.msh"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn config_defaults_optional_fields_and_ignores_unknown_fields() {
    let dir = common::temp_dir("config-contract-defaults");
    let case_path = write_case(
        &dir,
        "minimal.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 1.0e9, "poisson_ratio": 0.25, "kind": "PlaneStrain" },
            "unknown_future_field": { "ignored": true }
        }"#,
    );

    let cfg = CaseConfig::from_file(&case_path).unwrap();
    assert!(cfg.dirichlet.is_empty());
    assert!(cfg.surface_tractions.is_empty());
    assert!(cfg.nodal_forces.is_empty());
    assert_eq!(cfg.body_force, [0.0, 0.0, 0.0]);
    assert!(cfg.output_vtu.is_none());
    assert!(cfg.output_json.is_none());

    let serialized = serde_json::to_string(&cfg).unwrap();
    assert!(!serialized.contains("unknown_future_field"));
    let reparsed: CaseConfig = serde_json::from_str(&serialized).unwrap();
    assert_eq!(reparsed, cfg);

    // Optional per-spec fields also default when omitted.
    let optional_case = write_case(
        &dir,
        "optional.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 1.0e9, "poisson_ratio": 0.25, "kind": "PlaneStress" },
            "dirichlet": [ { "node": 1, "components": [0] } ],
            "surface_tractions": [ { "group": "right", "traction": [0.0, 1.0, 0.0] } ],
            "nodal_forces": [ { "node": 0, "force": [0.0, 0.0, 1.0] } ]
        }"#,
    );
    let optional = CaseConfig::from_file(&optional_case).unwrap();
    assert_eq!(optional.dirichlet[0].group, None);
    assert_eq!(optional.dirichlet[0].node, Some(1));
    assert_eq!(optional.dirichlet[0].value, None);
    assert_eq!(optional.dirichlet[0].components, vec![0]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn linear_material_serialization_keeps_legacy_field_shape() {
    use rust_fem::material::MaterialModel;

    let dir = common::temp_dir("config-contract-linear-shape");
    let case_path = write_case(&dir, "case.json", FULL_CASE);
    let cfg = CaseConfig::from_file(&case_path).unwrap();
    assert_eq!(cfg.material.model, MaterialModel::LinearElastic);
    assert!(cfg.material.yield_stress.is_none());
    assert!(cfg.material.hardening_modulus.is_none());
    assert!(cfg.nonlinear.is_none());
    assert!(cfg.fracture.is_none());

    let serialized = serde_json::to_string(&cfg).unwrap();
    let value: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    let material = value["material"].as_object().unwrap();
    assert_eq!(material.len(), 3, "unexpected material keys: {material:?}");
    assert!(material.contains_key("youngs_modulus"));
    assert!(material.contains_key("poisson_ratio"));
    assert!(material.contains_key("kind"));
    assert!(value.get("nonlinear").is_none());
    assert!(value.get("fracture").is_none());

    // Explicit LinearElastic is equivalent to omitting `model` and the model is omitted on save.
    let explicit_path = write_case(
        &dir,
        "explicit.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "LinearElastic",
                "youngs_modulus": 2.0e11,
                "poisson_ratio": 0.3,
                "kind": "PlaneStress"
            }
        }"#,
    );
    let explicit = CaseConfig::from_file(&explicit_path).unwrap();
    assert_material_spec_approx(&explicit.material, &cfg.material);
    let explicit_json: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&explicit).unwrap()).unwrap();
    assert!(explicit_json["material"].get("model").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn j2_and_neo_hookean_materials_round_trip() {
    use rust_fem::material::{ElasticityKind, MaterialModel};

    let dir = common::temp_dir("config-contract-nonlinear-materials");
    let j2_text = r#"{
        "mesh_path": "mesh.msh",
        "material": {
            "model": "J2Plasticity",
            "youngs_modulus": 2.0e11,
            "poisson_ratio": 0.3,
            "kind": "PlaneStrain",
            "yield_stress": 2.5e8,
            "hardening_modulus": 1.0e9
        },
        "nonlinear": {
            "initial_increment": 0.1,
            "min_increment": 0.0001,
            "max_increment": 0.25,
            "max_iterations": 25,
            "residual_tolerance": 1e-8,
            "displacement_tolerance": 1e-8,
            "max_steps": 1000
        }
    }"#;
    let j2_path = write_case(&dir, "j2.json", j2_text);
    let j2 = CaseConfig::from_file(&j2_path).unwrap();
    assert_eq!(j2.material.model, MaterialModel::J2Plasticity);
    assert_eq!(j2.material.kind, ElasticityKind::PlaneStrain);
    assert_optional_f64_approx(j2.material.yield_stress, Some(2.5e8));
    assert_optional_f64_approx(j2.material.hardening_modulus, Some(1.0e9));
    assert_nonlinear_config_optional_approx(j2.nonlinear, Some(NonlinearConfig::default()));

    let j2_value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&j2).unwrap()).unwrap();
    assert_eq!(j2_value["material"]["model"], "J2Plasticity");
    assert_relative_eq!(
        j2_value["material"]["yield_stress"].as_f64().unwrap(),
        2.5e8,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        j2_value["material"]["hardening_modulus"].as_f64().unwrap(),
        1.0e9,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_eq!(j2_value["nonlinear"]["max_iterations"], 25);
    let j2_reparsed: CaseConfig =
        serde_json::from_str(&serde_json::to_string(&j2).unwrap()).unwrap();
    assert_case_config_approx(&j2_reparsed, &j2);

    let neo_text = r#"{
        "mesh_path": "mesh.msh",
        "material": {
            "model": "NeoHookean",
            "youngs_modulus": 1.0e6,
            "poisson_ratio": 0.45,
            "kind": "ThreeDimensional"
        }
    }"#;
    let neo_path = write_case(&dir, "neo.json", neo_text);
    let neo = CaseConfig::from_file(&neo_path).unwrap();
    assert_eq!(neo.material.model, MaterialModel::NeoHookean);
    assert_eq!(neo.material.kind, ElasticityKind::ThreeDimensional);
    assert!(neo.material.yield_stress.is_none());
    assert!(neo.material.hardening_modulus.is_none());
    let neo_value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&neo).unwrap()).unwrap();
    assert_eq!(neo_value["material"]["model"], "NeoHookean");
    assert!(neo_value["material"].get("yield_stress").is_none());
    assert!(neo_value["material"].get("hardening_modulus").is_none());
    let neo_reparsed: CaseConfig =
        serde_json::from_str(&serde_json::to_string(&neo).unwrap()).unwrap();
    assert_case_config_approx(&neo_reparsed, &neo);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nonlinear_config_defaults_and_partial_overrides() {
    let dir = common::temp_dir("config-contract-nonlinear-defaults");
    let base = r#"{
        "mesh_path": "mesh.msh",
        "material": {
            "model": "J2Plasticity",
            "youngs_modulus": 2.0e11,
            "poisson_ratio": 0.3,
            "kind": "PlaneStrain",
            "yield_stress": 2.5e8,
            "hardening_modulus": 0.0
        }
        %NONLINEAR%
    }"#;

    let omitted_path = write_case(&dir, "omitted.json", &base.replace("%NONLINEAR%", ""));
    let omitted = CaseConfig::from_file(&omitted_path).unwrap();
    assert!(omitted.nonlinear.is_none());
    let defaults = omitted.nonlinear_config();
    assert_relative_eq!(defaults.initial_increment, 0.1, epsilon = 1e-15);
    assert_relative_eq!(defaults.min_increment, 1e-4, epsilon = 1e-15);
    assert_relative_eq!(defaults.max_increment, 0.25, epsilon = 1e-15);
    assert_eq!(defaults.max_iterations, 25);
    assert_relative_eq!(defaults.residual_tolerance, 1e-8, epsilon = 1e-20);
    assert_relative_eq!(defaults.displacement_tolerance, 1e-8, epsilon = 1e-20);
    assert_eq!(defaults.max_steps, 1000);

    let partial_path = write_case(
        &dir,
        "partial.json",
        &base.replace(
            "%NONLINEAR%",
            r#", "nonlinear": { "initial_increment": 0.2, "max_iterations": 40 }"#,
        ),
    );
    let partial = CaseConfig::from_file(&partial_path).unwrap();
    let cfg = partial.nonlinear_config();
    assert_relative_eq!(cfg.initial_increment, 0.2, epsilon = 1e-15);
    assert_relative_eq!(cfg.min_increment, 1e-4, epsilon = 1e-15);
    assert_relative_eq!(cfg.max_increment, 0.25, epsilon = 1e-15);
    assert_eq!(cfg.max_iterations, 40);
    assert_abs_diff_eq!(cfg.residual_tolerance, 1e-8, epsilon = 1e-20);
    assert_abs_diff_eq!(cfg.displacement_tolerance, 1e-8, epsilon = 1e-20);
    assert_eq!(cfg.max_steps, 1000);

    let empty_path = write_case(
        &dir,
        "empty.json",
        &base.replace("%NONLINEAR%", r#", "nonlinear": {}"#),
    );
    let empty = CaseConfig::from_file(&empty_path).unwrap();
    assert_nonlinear_config_optional_approx(empty.nonlinear, Some(NonlinearConfig::default()));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn j2_missing_parameters_still_parse_for_validation() {
    let dir = common::temp_dir("config-contract-j2-missing");
    let path = write_case(
        &dir,
        "missing.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "J2Plasticity",
                "youngs_modulus": 2.0e11,
                "poisson_ratio": 0.3,
                "kind": "PlaneStrain"
            }
        }"#,
    );
    let cfg = CaseConfig::from_file(&path).unwrap();
    assert!(cfg.material.yield_stress.is_none());
    assert!(cfg.material.hardening_modulus.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn case_config_resolves_material_models_from_model_field() {
    use rust_fem::material::{MaterialModel, ResolvedMaterial};

    let dir = common::temp_dir("config-contract-resolve-materials");
    let linear_path = write_case(&dir, "linear.json", FULL_CASE);
    let linear = CaseConfig::from_file(&linear_path).unwrap();
    assert!(matches!(
        linear.resolved_material().unwrap(),
        ResolvedMaterial::LinearElastic(_)
    ));
    assert!(linear.material().is_ok());

    let j2_path = write_case(
        &dir,
        "j2.json",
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
    let j2 = CaseConfig::from_file(&j2_path).unwrap();
    let resolved = j2.resolved_material().unwrap();
    match resolved {
        ResolvedMaterial::J2Plasticity(material) => {
            assert_eq!(
                material.kind,
                rust_fem::material::ElasticityKind::PlaneStrain
            );
            assert_relative_eq!(
                material.yield_stress,
                2.5e8,
                max_relative = 1e-12,
                epsilon = 1e-12
            );
            assert_relative_eq!(
                material.hardening_modulus,
                1.0e9,
                max_relative = 1e-12,
                epsilon = 1e-12
            );
        }
        other => panic!("unexpected resolved material: {other:?}"),
    }
    assert!(
        j2.material().is_err(),
        "linear material entry must reject non-linear models"
    );

    let neo_path = write_case(
        &dir,
        "neo.json",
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
    let neo = CaseConfig::from_file(&neo_path).unwrap();
    assert!(matches!(
        neo.resolved_material().unwrap(),
        ResolvedMaterial::NeoHookean(_)
    ));
    assert!(neo.material().is_err());

    let unknown_path = write_case(
        &dir,
        "unknown.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "MooneyRivlin",
                "youngs_modulus": 1.0e6,
                "poisson_ratio": 0.45,
                "kind": "ThreeDimensional"
            }
        }"#,
    );
    let unknown = CaseConfig::from_file(&unknown_path).unwrap();
    assert_eq!(unknown.material.model, MaterialModel::Unsupported);
    assert!(unknown.resolved_material().is_err());
    assert!(unknown.material().is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fracture_config_round_trips_with_defaults_and_overrides() {
    let dir = common::temp_dir("config-contract-fracture");
    let minimal_path = write_case(
        &dir,
        "minimal.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStrain" },
            "fracture": {
                "model": "PhaseFieldAT2",
                "critical_energy_release_rate": 2.7,
                "length_scale": 0.015
            }
        }"#,
    );
    let minimal = CaseConfig::from_file(&minimal_path).unwrap();
    let fracture = minimal.fracture.as_ref().expect("fracture config");
    assert_eq!(fracture.model, FractureModel::PhaseFieldAT2);
    assert_relative_eq!(
        fracture.critical_energy_release_rate,
        2.7,
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    assert_relative_eq!(
        fracture.length_scale,
        0.015,
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    assert_relative_eq!(fracture.residual_stiffness, 1.0e-8, epsilon = 1e-20);
    assert_eq!(fracture.initial_crack_group, None);
    assert_relative_eq!(fracture.damage_tolerance, 1.0e-6, epsilon = 1e-20);

    let minimal_value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&minimal).unwrap()).unwrap();
    assert_eq!(minimal_value["fracture"]["model"], "PhaseFieldAT2");
    assert!(
        minimal_value["fracture"]
            .get("initial_crack_group")
            .is_none()
    );
    let minimal_reparsed: CaseConfig =
        serde_json::from_str(&serde_json::to_string(&minimal).unwrap()).unwrap();
    assert_case_config_approx(&minimal_reparsed, &minimal);

    let full_path = write_case(
        &dir,
        "full.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStrain" },
            "fracture": {
                "model": "PhaseFieldAT2",
                "critical_energy_release_rate": 2.7,
                "length_scale": 0.015,
                "residual_stiffness": 1.0e-5,
                "initial_crack_group": "crack",
                "damage_tolerance": 1.0e-4
            },
            "nonlinear": { "max_iterations": 100 }
        }"#,
    );
    let full = CaseConfig::from_file(&full_path).unwrap();
    let full_fracture = full.fracture.as_ref().expect("fracture config");
    assert_eq!(full_fracture.model, FractureModel::PhaseFieldAT2);
    assert_relative_eq!(full_fracture.residual_stiffness, 1.0e-5, epsilon = 1e-20);
    assert_eq!(full_fracture.initial_crack_group.as_deref(), Some("crack"));
    assert_relative_eq!(full_fracture.damage_tolerance, 1.0e-4, epsilon = 1e-20);
    assert_eq!(full.nonlinear.unwrap().max_iterations, 100);

    let full_value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&full).unwrap()).unwrap();
    assert_eq!(full_value["fracture"]["initial_crack_group"], "crack");
    assert_relative_eq!(
        full_value["fracture"]["residual_stiffness"]
            .as_f64()
            .unwrap(),
        1.0e-5,
        max_relative = 1e-12,
        epsilon = 1e-20
    );
    assert_relative_eq!(
        full_value["fracture"]["damage_tolerance"].as_f64().unwrap(),
        1.0e-4,
        max_relative = 1e-12,
        epsilon = 1e-20
    );
    let full_reparsed: CaseConfig =
        serde_json::from_str(&serde_json::to_string(&full).unwrap()).unwrap();
    assert_case_config_approx(&full_reparsed, &full);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fracture_unknown_or_missing_model_parses_for_validation() {
    let dir = common::temp_dir("config-contract-fracture-model");
    let unknown_path = write_case(
        &dir,
        "unknown.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStrain" },
            "fracture": {
                "model": "AT1",
                "critical_energy_release_rate": 2.7,
                "length_scale": 0.015
            }
        }"#,
    );
    let unknown = CaseConfig::from_file(&unknown_path).unwrap();
    assert_eq!(unknown.fracture.unwrap().model, FractureModel::Unsupported);

    let missing_model_path = write_case(
        &dir,
        "missing_model.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStrain" },
            "fracture": {
                "critical_energy_release_rate": 2.7,
                "length_scale": 0.015
            }
        }"#,
    );
    let missing_model = CaseConfig::from_file(&missing_model_path).unwrap();
    assert_eq!(
        missing_model.fracture.unwrap().model,
        FractureModel::Unsupported
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fracture_config_defaults_when_subfields_are_omitted() {
    let dir = common::temp_dir("config-contract-fracture-defaults");
    let path = write_case(
        &dir,
        "case.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStrain" },
            "fracture": {
                "model": "PhaseFieldAT2",
                "critical_energy_release_rate": 2.7,
                "length_scale": 0.015
            }
        }"#,
    );
    let cfg = CaseConfig::from_file(&path).unwrap();
    let expected = FractureConfig {
        model: FractureModel::PhaseFieldAT2,
        critical_energy_release_rate: 2.7,
        length_scale: 0.015,
        residual_stiffness: 1.0e-8,
        initial_crack_group: None,
        damage_tolerance: 1.0e-6,
    };
    let actual = cfg.fracture.expect("fracture config");
    assert_eq!(actual.model, expected.model);
    assert_relative_eq!(
        actual.residual_stiffness,
        expected.residual_stiffness,
        epsilon = 1e-20
    );
    assert_relative_eq!(
        actual.damage_tolerance,
        expected.damage_tolerance,
        epsilon = 1e-20
    );
    let _ = std::fs::remove_dir_all(&dir);
}
