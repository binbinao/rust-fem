use std::path::{Path, PathBuf};

use approx::{assert_abs_diff_eq, assert_relative_eq};
use rust_fem::analysis::{
    AnalysisReport, LinearStaticAnalysis, SHELL_DOF_PER_NODE, ShellAnalysisResult,
};
use rust_fem::error::FemError;
use rust_fem::io::{
    CaseConfig, ContactConfig, ContactPairConfig, DirichletSpec, FractureConfig, FractureModel,
    MaterialSpec, NodalForceSpec, NonlinearConfig, ShellConfig, SurfaceTractionSpec,
};
use rust_fem::material::{ElasticityKind, MaterialModel};
use rust_fem::mesh::{Cell, CellType, Mesh, PhysicalGroup, structured_hex};
use rust_fem::validation::{ValidationCode, ValidationIssue, ValidationTarget, validate};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-shell-{tag}-{}-{nanos}",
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

/// Flat 2x2 Quad4 shell mesh on the plane z = 1.0 (dim = 2 surface mesh with
/// full 3D reference coordinates), with a named `left` boundary edge group.
fn shell_quad_mesh() -> Mesh {
    let z = 1.0;
    let mut nodes = Vec::new();
    for j in 0..=2 {
        for i in 0..=2 {
            nodes.push([i as f64, j as f64, z]);
        }
    }
    let quad = |id, a, b, c, d| Cell {
        id,
        cell_type: CellType::Quad4,
        nodes: vec![a, b, c, d],
        physical_tag: Some(1),
    };
    let edge = |id, a, b| Cell {
        id,
        cell_type: CellType::Line2,
        nodes: vec![a, b],
        physical_tag: Some(2),
    };
    let cells = vec![
        quad(1, 0, 1, 4, 3),
        quad(2, 1, 2, 5, 4),
        quad(3, 3, 4, 7, 6),
        quad(4, 4, 5, 8, 7),
        edge(5, 0, 3),
        edge(6, 3, 6),
    ];
    let physical_groups = vec![
        PhysicalGroup {
            dimension: 2,
            tag: 1,
            name: Some("surface".into()),
        },
        PhysicalGroup {
            dimension: 1,
            tag: 2,
            name: Some("left".into()),
        },
    ];
    Mesh {
        dim: 2,
        nodes,
        cells,
        physical_groups,
    }
}

fn shell_material() -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::LinearElastic,
        youngs_modulus: 2.0e11,
        poisson_ratio: 0.3,
        kind: ElasticityKind::Shell,
        yield_stress: None,
        hardening_modulus: None,
    }
}

fn valid_shell_config() -> CaseConfig {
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
        nodal_forces: vec![NodalForceSpec {
            node: 8,
            force: [0.0, 0.0, -10.0],
        }],
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear: None,
        fracture: None,
        shell: Some(ShellConfig {
            thickness: 0.01,
            pressure: 100.0,
        }),
        contact: None,
    }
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

#[test]
fn shell_stable_validation_code_strings_are_exact() {
    assert_eq!(
        ValidationCode::ShellConfigInvalid.as_str(),
        "SHELL_CONFIG_INVALID"
    );
    assert_eq!(
        ValidationCode::ShellNotApplicable.as_str(),
        "SHELL_NOT_APPLICABLE"
    );
    assert_eq!(
        ValidationCode::ShellMeshUnsupported.as_str(),
        "SHELL_MESH_UNSUPPORTED"
    );
    assert_eq!(
        ValidationCode::ShellLoadUnsupported.as_str(),
        "SHELL_LOAD_UNSUPPORTED"
    );
}

#[test]
fn shell_material_and_config_parse_default_and_round_trip() {
    let dir = temp_dir("parse");
    let minimal_path = write_case(
        &dir,
        "shell.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "youngs_modulus": 2.0e11,
                "poisson_ratio": 0.3,
                "kind": "Shell"
            },
            "shell": { "thickness": 0.0125 }
        }"#,
    );
    let cfg = CaseConfig::from_file(&minimal_path).unwrap();
    assert_eq!(cfg.material.kind, ElasticityKind::Shell);
    assert_eq!(cfg.material.model, MaterialModel::LinearElastic);
    let shell = cfg.shell.expect("shell config");
    assert_relative_eq!(
        shell.thickness,
        0.0125,
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(shell.pressure, 0.0, epsilon = 1e-15);
    assert!(!has_code(
        &validate(&shell_quad_mesh(), &cfg),
        ValidationCode::ShellConfigInvalid
    ));

    let value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(value["material"]["kind"], "Shell");
    assert!(value["material"].get("model").is_none());
    assert_relative_eq!(
        value["shell"]["thickness"].as_f64().unwrap(),
        0.0125,
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(
        value["shell"]["pressure"].as_f64().unwrap(),
        0.0,
        epsilon = 1e-15
    );
    let reparsed: CaseConfig =
        serde_json::from_str(&serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    assert_eq!(reparsed, cfg);

    let pressure_path = write_case(
        &dir,
        "shell_pressure.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": {
                "model": "LinearElastic",
                "youngs_modulus": 2.0e11,
                "poisson_ratio": 0.3,
                "kind": "Shell"
            },
            "shell": { "thickness": 0.02, "pressure": 250.0 }
        }"#,
    );
    let pressure = CaseConfig::from_file(&pressure_path).unwrap();
    let shell = pressure.shell.expect("shell config");
    assert_relative_eq!(shell.thickness, 0.02, max_relative = 1e-12, epsilon = 1e-15);
    assert_relative_eq!(shell.pressure, 250.0, max_relative = 1e-12, epsilon = 1e-15);

    // Existing continuum configs keep their serialized shape (no shell/contact keys).
    let continuum_path = write_case(
        &dir,
        "continuum.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" }
        }"#,
    );
    let continuum = CaseConfig::from_file(&continuum_path).unwrap();
    let continuum_value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&continuum).unwrap()).unwrap();
    assert!(continuum_value.get("shell").is_none());
    assert!(continuum_value.get("contact").is_none());
    assert_eq!(continuum_value["material"].as_object().unwrap().len(), 3);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shell_missing_thickness_parses_for_validation_and_defaults_pressure() {
    let dir = temp_dir("missing-thickness");
    let path = write_case(
        &dir,
        "missing_thickness.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "Shell" },
            "shell": { "pressure": 5.0 }
        }"#,
    );
    let cfg = CaseConfig::from_file(&path).unwrap();
    let shell = cfg.shell.expect("shell config");
    assert_abs_diff_eq!(shell.thickness, 0.0, epsilon = 1e-15);
    assert_relative_eq!(shell.pressure, 5.0, max_relative = 1e-12, epsilon = 1e-15);
    let issues = validate(&shell_quad_mesh(), &cfg);
    assert!(
        has_code(&issues, ValidationCode::ShellConfigInvalid),
        "{issues:#?}"
    );
    assert!(issues.iter().any(|issue| matches!(
        &issue.target,
        ValidationTarget::ConfigField(field) if field == "shell.thickness"
    )));

    // Missing shell block entirely with `kind = "Shell"` parses and reports the same code.
    let missing_block_path = write_case(
        &dir,
        "missing_block.json",
        r#"{
            "mesh_path": "mesh.msh",
            "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "Shell" }
        }"#,
    );
    let missing_block = CaseConfig::from_file(&missing_block_path).unwrap();
    assert!(missing_block.shell.is_none());
    let issues = validate(&shell_quad_mesh(), &missing_block);
    assert_code_only(&issues, ValidationCode::ShellConfigInvalid);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::ConfigField(field) if field == "shell"
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shell_config_rejects_invalid_thickness_and_pressure_values() {
    let mesh = shell_quad_mesh();
    for thickness in [0.0, -0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut cfg = valid_shell_config();
        cfg.shell = Some(ShellConfig {
            thickness,
            pressure: 0.0,
        });
        let issues = validate(&mesh, &cfg);
        assert_code_only(&issues, ValidationCode::ShellConfigInvalid);
        assert!(
            issues.iter().any(|issue| matches!(
                &issue.target,
                ValidationTarget::ConfigField(field) if field == "shell.thickness"
            )),
            "missing shell.thickness target for {thickness}: {issues:#?}"
        );
    }

    for pressure in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut cfg = valid_shell_config();
        cfg.shell = Some(ShellConfig {
            thickness: 0.01,
            pressure,
        });
        let issues = validate(&mesh, &cfg);
        assert_code_only(&issues, ValidationCode::ShellConfigInvalid);
        assert!(
            issues.iter().any(|issue| matches!(
                &issue.target,
                ValidationTarget::ConfigField(field) if field == "shell.pressure"
            )),
            "missing shell.pressure target for {pressure}: {issues:#?}"
        );
    }

    // Negative finite pressure is allowed (reverses the local normal direction).
    let mut cfg = valid_shell_config();
    cfg.shell = Some(ShellConfig {
        thickness: 0.01,
        pressure: -25.0,
    });
    assert_eq!(validate(&mesh, &cfg), Vec::new());
}

#[test]
fn shell_block_without_shell_material_is_not_applicable() {
    let mesh = shell_quad_mesh();
    let mut cfg = valid_shell_config();
    cfg.material.kind = ElasticityKind::PlaneStress;
    cfg.dirichlet = vec![DirichletSpec {
        group: Some("left".into()),
        node: None,
        components: vec![0],
        value: Some(0.0),
    }];
    cfg.nodal_forces.clear();
    let issues = validate(&mesh, &cfg);
    assert_code_only(&issues, ValidationCode::ShellNotApplicable);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::ConfigField(field) if field == "shell"
    ));
}

#[test]
fn shell_rejects_non_linear_elastic_materials() {
    let mesh = shell_quad_mesh();
    let mut j2 = valid_shell_config();
    j2.material.model = MaterialModel::J2Plasticity;
    j2.material.yield_stress = Some(250.0e6);
    j2.material.hardening_modulus = Some(1.0e9);
    let issues = validate(&mesh, &j2);
    assert!(
        has_code(&issues, ValidationCode::ShellNotApplicable),
        "{issues:#?}"
    );
    assert!(j2.resolved_material().is_err());

    let mut neo = valid_shell_config();
    neo.material.model = MaterialModel::NeoHookean;
    let issues = validate(&mesh, &neo);
    assert!(
        has_code(&issues, ValidationCode::ShellNotApplicable),
        "{issues:#?}"
    );
    assert!(neo.resolved_material().is_err());

    let mut unsupported = valid_shell_config();
    unsupported.material.model = MaterialModel::Unsupported;
    let issues = validate(&mesh, &unsupported);
    assert!(
        has_code(&issues, ValidationCode::ShellNotApplicable),
        "{issues:#?}"
    );
    assert!(
        has_code(&issues, ValidationCode::MaterialModelKindUnsupported),
        "{issues:#?}"
    );
}

#[test]
fn shell_rejects_fracture_contact_and_nonlinear_blocks() {
    let mesh = shell_quad_mesh();

    let mut fracture = valid_shell_config();
    fracture.fracture = Some(valid_fracture_config());
    let issues = validate(&mesh, &fracture);
    assert_code_only(&issues, ValidationCode::ShellNotApplicable);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::ConfigField(field) if field == "fracture"
    ));

    let mut contact = valid_shell_config();
    contact.contact = Some(ContactConfig {
        pairs: vec![ContactPairConfig {
            master: "top".into(),
            slave: "bottom".into(),
            penalty_stiffness: None,
        }],
    });
    let journal = contact.clone();
    let issues = validate(&mesh, &contact);
    assert_code_only(&issues, ValidationCode::ShellNotApplicable);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::ConfigField(field) if field == "contact"
    ));
    let value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&journal).unwrap()).unwrap();
    assert!(value["contact"]["pairs"].is_array());

    let mut nonlinear = valid_shell_config();
    nonlinear.nonlinear = Some(NonlinearConfig::default());
    let issues = validate(&mesh, &nonlinear);
    assert!(
        has_code(&issues, ValidationCode::NonlinearConfigNotApplicable),
        "{issues:#?}"
    );
}

#[test]
fn shell_rejects_unsupported_meshes_and_domain_cells() {
    // Shell material on a 3D continuum mesh.
    let mesh_3d = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, true);
    let mut cfg = valid_shell_config();
    cfg.dirichlet.clear();
    cfg.nodal_forces.clear();
    let issues = validate(&mesh_3d, &cfg);
    assert_code_only(&issues, ValidationCode::ShellMeshUnsupported);
    assert_eq!(issues[0].target, ValidationTarget::Mesh);

    // Mixed/non-Quad4 shell domain cell (Tri3).
    let tri_mesh = Mesh {
        dim: 2,
        nodes: vec![[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]],
        cells: vec![Cell {
            id: 7,
            cell_type: CellType::Tri3,
            nodes: vec![0, 1, 2],
            physical_tag: Some(1),
        }],
        physical_groups: Vec::new(),
    };
    let mut tri_cfg = valid_shell_config();
    tri_cfg.dirichlet.clear();
    tri_cfg.nodal_forces.clear();
    let issues = validate(&tri_mesh, &tri_cfg);
    assert_code_only(&issues, ValidationCode::ShellMeshUnsupported);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::Cell {
            cell_type: CellType::Tri3,
            cell_id: 7,
            ..
        }
    ));

    // Missing shell domain cells.
    let empty_domain_mesh = Mesh {
        dim: 2,
        nodes: vec![[0.0, 0.0, 1.0], [1.0, 0.0, 1.0]],
        cells: vec![Cell {
            id: 1,
            cell_type: CellType::Line2,
            nodes: vec![0, 1],
            physical_tag: Some(1),
        }],
        physical_groups: Vec::new(),
    };
    let mut empty_cfg = valid_shell_config();
    empty_cfg.dirichlet.clear();
    empty_cfg.nodal_forces.clear();
    let issues = validate(&empty_domain_mesh, &empty_cfg);
    assert!(
        has_code(&issues, ValidationCode::MeshNoDomainCells),
        "{issues:#?}"
    );
    assert!(
        has_code(&issues, ValidationCode::ShellMeshUnsupported),
        "{issues:#?}"
    );
}

#[test]
fn shell_rejects_nonzero_body_force_and_surface_tractions() {
    let mesh = shell_quad_mesh();

    let mut body = valid_shell_config();
    body.body_force = [0.0, 0.0, -9.81];
    let issues = validate(&mesh, &body);
    assert_code_only(&issues, ValidationCode::ShellLoadUnsupported);
    assert_eq!(issues[0].target, ValidationTarget::BodyForce);

    let mut traction = valid_shell_config();
    traction.surface_tractions = vec![SurfaceTractionSpec {
        group: "left".into(),
        traction: [0.0, 0.0, 1.0],
    }];
    let issues = validate(&mesh, &traction);
    assert_code_only(&issues, ValidationCode::ShellLoadUnsupported);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::SurfaceTraction { index: 0, group } if group == "left"
    ));
}

#[test]
fn shell_dirichlet_accepts_components_zero_through_five_and_rejects_six() {
    let mesh = shell_quad_mesh();
    let valid = valid_shell_config();
    assert_eq!(validate(&mesh, &valid), Vec::new());

    // Node-targeted rotation components 3..5 are valid on a shell case.
    let mut rotations = valid_shell_config();
    rotations.dirichlet = vec![DirichletSpec {
        group: None,
        node: Some(4),
        components: vec![3, 4, 5],
        value: Some(0.0),
    }];
    assert_eq!(validate(&mesh, &rotations), Vec::new());

    let mut out_of_range = valid_shell_config();
    out_of_range.dirichlet = vec![DirichletSpec {
        group: None,
        node: Some(0),
        components: vec![0, 6],
        value: Some(0.0),
    }];
    let issues = validate(&mesh, &out_of_range);
    assert_code_only(&issues, ValidationCode::DirichletComponentOutOfBounds);
    assert!(matches!(
        &issues[0].target,
        ValidationTarget::Dirichlet { index: 0, .. }
    ));

    // Continuum 2D behavior is unchanged: component 2 is still out of bounds.
    let mut continuum = valid_shell_config();
    continuum.material.kind = ElasticityKind::PlaneStress;
    continuum.shell = None;
    continuum.dirichlet = vec![DirichletSpec {
        group: None,
        node: Some(0),
        components: vec![2],
        value: Some(0.0),
    }];
    continuum.nodal_forces.clear();
    let issues = validate(&mesh, &continuum);
    assert!(
        has_code(&issues, ValidationCode::DirichletComponentOutOfBounds),
        "{issues:#?}"
    );
}

#[test]
fn shell_validation_does_not_write_partial_outputs_on_solver_rejection() {
    let dir = temp_dir("no-partial");
    let vtu = dir.join("result.vtu");
    let json = dir.join("result.json");
    let mut cfg = valid_shell_config();
    cfg.dirichlet = vec![DirichletSpec {
        group: None,
        node: Some(0),
        components: vec![0, 1],
        value: Some(0.0),
    }];
    cfg.nodal_forces.clear();
    cfg.output_vtu = Some(vtu.clone());
    cfg.output_json = Some(json.clone());

    let error = LinearStaticAnalysis::run(&shell_quad_mesh(), &cfg).unwrap_err();
    assert!(
        matches!(error, FemError::Config(_)),
        "unexpected error: {error:?}"
    );
    assert!(!vtu.exists(), "failed shell case must not write VTU output");
    assert!(
        !json.exists(),
        "failed shell case must not write JSON output"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn sample_analysis_report(n_nodes: usize) -> AnalysisReport {
    AnalysisReport {
        n_nodes,
        n_elements: 1,
        n_total_dof: n_nodes * SHELL_DOF_PER_NODE,
        n_free_dof: n_nodes * SHELL_DOF_PER_NODE - 4,
        relative_residual: 0.0,
        equilibrium_rel_error: 0.0,
        max_displacement_norm: 1.0e-3,
        reaction_sum: [0.0; 3],
    }
}

#[test]
fn shell_analysis_result_contract_enforces_six_dof_per_node() {
    assert_eq!(SHELL_DOF_PER_NODE, 6);
    assert_eq!(ShellAnalysisResult::DOF_PER_NODE, 6);

    let n_nodes = 4;
    let n_dof = n_nodes * ShellAnalysisResult::DOF_PER_NODE;
    let result = ShellAnalysisResult {
        report: sample_analysis_report(n_nodes),
        u_full: vec![0.25; n_dof],
        reaction_forces: vec![0.0; n_dof],
    };
    assert!(result.validate_contract().is_ok());

    let mut bad_u = result.clone();
    bad_u.u_full.pop();
    assert!(matches!(
        bad_u.validate_contract(),
        Err(FemError::Config(_))
    ));

    let mut bad_r = result.clone();
    bad_r.reaction_forces.push(0.0);
    assert!(matches!(
        bad_r.validate_contract(),
        Err(FemError::Config(_))
    ));

    let mut bad_total = result.clone();
    bad_total.report.n_total_dof = n_nodes * 2;
    assert!(matches!(
        bad_total.validate_contract(),
        Err(FemError::Config(_))
    ));

    let mut bad_free = result.clone();
    bad_free.report.n_free_dof = n_dof + 1;
    assert!(matches!(
        bad_free.validate_contract(),
        Err(FemError::Config(_))
    ));
}
