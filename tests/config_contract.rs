use std::path::{Path, PathBuf};

use rust_fem::io::CaseConfig;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-config-contract-{tag}-{}-{nanos}",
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
    let dir = temp_dir("roundtrip");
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
    // Original config is not mutated by saving.
    assert_eq!(cfg.mesh_path, dir.join("mesh.msh"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn config_defaults_optional_fields_and_ignores_unknown_fields() {
    let dir = temp_dir("defaults");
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
