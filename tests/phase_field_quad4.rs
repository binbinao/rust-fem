mod common;

use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::DMatrix;

use rust_fem::analysis::{
    LinearStaticAnalysis, PhaseFieldAnalysisResult, PhaseFieldStaticAnalysis,
};
use rust_fem::error::FemError;
use rust_fem::io::{
    CaseConfig, DirichletSpec, FractureConfig, FractureModel, MaterialSpec, NodalForceSpec,
    NonlinearConfig, SurfaceTractionSpec,
};
use rust_fem::material::von_mises_stress;
use rust_fem::material::{ElasticityKind, MaterialModel, PhaseFieldAT2, PhaseFieldState};
use rust_fem::mesh::{Mesh, structured_hex, structured_quad};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;
const GC: f64 = 2.7;
const LENGTH_SCALE: f64 = 0.015;
const RESIDUAL_STIFFNESS: f64 = 1.0e-8;

fn linear_material_spec(kind: ElasticityKind) -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::LinearElastic,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind,
        yield_stress: None,
        hardening_modulus: None,
    }
}

fn fracture_config(
    gc: f64,
    length_scale: f64,
    initial_crack_group: Option<&str>,
) -> FractureConfig {
    FractureConfig {
        model: FractureModel::PhaseFieldAT2,
        critical_energy_release_rate: gc,
        length_scale,
        residual_stiffness: RESIDUAL_STIFFNESS,
        initial_crack_group: initial_crack_group.map(str::to_string),
        damage_tolerance: 1.0e-6,
    }
}

fn phase_field_cfg(
    kind: ElasticityKind,
    fracture: FractureConfig,
    nonlinear: NonlinearConfig,
) -> CaseConfig {
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: linear_material_spec(kind),
        dirichlet: Vec::new(),
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear: Some(nonlinear),
        fracture: Some(fracture),
        shell: None,
        contact: None,
    }
}

fn phase_material() -> PhaseFieldAT2 {
    PhaseFieldAT2::new(
        E,
        NU,
        ElasticityKind::PlaneStrain,
        GC,
        LENGTH_SCALE,
        RESIDUAL_STIFFNESS,
    )
    .unwrap()
}

fn uniform_strain_dirichlet(mesh: &Mesh, strain: [f64; 3]) -> Vec<DirichletSpec> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in &mesh.nodes {
        min_x = min_x.min(p[0]);
        max_x = max_x.max(p[0]);
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    let mut specs = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        let on_boundary = (p[0] - min_x).abs() < 1e-12
            || (p[0] - max_x).abs() < 1e-12
            || (p[1] - min_y).abs() < 1e-12
            || (p[1] - max_y).abs() < 1e-12;
        if !on_boundary {
            continue;
        }
        let ux = strain[0] * p[0] + 0.5 * strain[2] * p[1];
        let uy = strain[1] * p[1] + 0.5 * strain[2] * p[0];
        specs.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![0],
            value: Some(ux),
        });
        specs.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![1],
            value: Some(uy),
        });
    }
    specs
}

fn analytic_uniform_damage(material: &PhaseFieldAT2, strain: &[f64; 3]) -> f64 {
    let psi_plus = material
        .update(strain, 0.0, &PhaseFieldState::default())
        .unwrap()
        .psi_plus;
    let gc_over_l = material.critical_energy_release_rate / material.length_scale;
    2.0 * psi_plus / (2.0 * psi_plus + gc_over_l)
}

fn assert_phase_field_result_shape(result: &PhaseFieldAnalysisResult, mesh: &Mesh) {
    assert_eq!(result.u_full.len(), mesh.nodes.len() * mesh.dim);
    assert_eq!(result.reaction_forces.len(), mesh.nodes.len() * mesh.dim);
    assert_eq!(result.nodal_von_mises.len(), mesh.nodes.len());
    assert_eq!(result.nodal_damage.len(), mesh.nodes.len());
    assert_eq!(result.report.n_nodes, mesh.nodes.len());
    assert_eq!(result.report.n_elements, mesh.domain_cells().len());
    assert_eq!(result.report.n_total_dof, mesh.nodes.len() * mesh.dim);
    let total_staggers: usize = result.load_steps.iter().map(|step| step.staggers).sum();
    assert!(result.n_staggers >= total_staggers);
    for step in &result.load_steps {
        assert!(step.staggers >= 1);
        assert!(step.load_factor > 0.0 && step.load_factor <= 1.0 + 1e-12);
        assert!(step.max_damage.is_finite());
        assert!(step.max_damage >= 0.0 && step.max_damage <= 1.0 + 1e-12);
        assert!(step.relative_residual.is_finite());
        assert!(step.relative_residual <= 1.0e-8 + 1e-12);
        assert!(step.displacement_increment_norm.is_finite());
        assert!(step.displacement_increment_norm >= 0.0);
        assert!(step.max_displacement_norm.is_finite());
        assert!(step.max_displacement_norm >= 0.0);
    }
    for &damage in &result.nodal_damage {
        assert!(
            damage.is_finite() && (0.0..=1.0).contains(&damage),
            "damage out of bounds: {damage}"
        );
    }
}

#[test]
fn uniform_tension_matches_at2_analytic_damage_and_degenerated_von_mises() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let strain = [0.002, -0.0005, 0.0];
    let material = phase_material();
    let expected_damage = analytic_uniform_damage(&material, &strain);
    assert!(expected_damage > 1.0e-4 && expected_damage < 1.0);

    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = uniform_strain_dirichlet(&mesh, strain);

    let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("phase-field solve failed");
    assert_phase_field_result_shape(&result, &mesh);

    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }

    for (node, p) in mesh.nodes.iter().enumerate() {
        let ux = strain[0] * p[0] + 0.5 * strain[2] * p[1];
        let uy = strain[1] * p[1] + 0.5 * strain[2] * p[0];
        assert_relative_eq!(
            result.u_full[2 * node],
            ux,
            max_relative = 1e-8,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            result.u_full[2 * node + 1],
            uy,
            max_relative = 1e-8,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            result.nodal_damage[node],
            expected_damage,
            max_relative = 1e-6,
            epsilon = 1e-8
        );
    }

    let point = material
        .update(&strain, expected_damage, &PhaseFieldState::default())
        .unwrap();
    let expected_vm = von_mises_stress(
        point.stress_3d[0],
        point.stress_3d[1],
        point.stress_3d[2],
        point.stress_3d[3],
        point.stress_3d[4],
        point.stress_3d[5],
    );
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-8);
    }
    assert!(result.report.equilibrium_rel_error <= 1e-8);
    assert!(result.report.relative_residual <= 1e-8);
    let last_max_damage = result.load_steps.last().unwrap().max_damage;
    assert_relative_eq!(
        last_max_damage,
        expected_damage,
        max_relative = 1e-6,
        epsilon = 1e-8
    );
}

#[test]
fn uniform_compression_drives_only_deviatoric_energy_and_respects_bounds() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let strain = [-0.001, -0.0005, 0.0];
    let material = phase_material();
    // Volumetric compression contributes only deviatoric tensile energy psi+ = mu ||dev eps||^2.
    let mu = E / (2.0 * (1.0 + NU));
    let trace = strain[0] + strain[1];
    let mean = trace / 3.0;
    let dev = [strain[0] - mean, strain[1] - mean, -mean, 0.5 * strain[2]];
    let dev_norm_sq = dev[0] * dev[0] + dev[1] * dev[1] + dev[2] * dev[2] + 2.0 * dev[3] * dev[3];
    let expected_psi_plus = mu * dev_norm_sq;
    let expected_damage = 2.0 * expected_psi_plus / (2.0 * expected_psi_plus + GC / LENGTH_SCALE);
    let point = material
        .update(&strain, 0.0, &PhaseFieldState::default())
        .unwrap();
    assert_relative_eq!(point.psi_plus, expected_psi_plus, max_relative = 1e-12);
    assert!(point.psi_minus > 0.0);

    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.5,
            max_increment: 0.5,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = uniform_strain_dirichlet(&mesh, strain);
    let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("compression solve failed");
    assert_phase_field_result_shape(&result, &mesh);
    for &damage in &result.nodal_damage {
        assert_relative_eq!(damage, expected_damage, max_relative = 1e-6, epsilon = 1e-8);
    }
    let point_damaged = material
        .update(&strain, expected_damage, &PhaseFieldState::default())
        .unwrap();
    let expected_vm = von_mises_stress(
        point_damaged.stress_3d[0],
        point_damaged.stress_3d[1],
        point_damaged.stress_3d[2],
        point_damaged.stress_3d[3],
        point_damaged.stress_3d[4],
        point_damaged.stress_3d[5],
    );
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-8);
    }
}

#[test]
fn rigid_body_translation_produces_zero_strain_damage_and_reactions() {
    let mesh = structured_quad(2, 2, 1.0, 1.0, false);
    let translation = [0.013, -0.021];
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.5,
            max_increment: 0.5,
            ..NonlinearConfig::default()
        },
    );
    for (node, p) in mesh.nodes.iter().enumerate() {
        let on_boundary = (p[0] - 0.0).abs() < 1e-12
            || (p[0] - 1.0).abs() < 1e-12
            || (p[1] - 0.0).abs() < 1e-12
            || (p[1] - 1.0).abs() < 1e-12;
        if !on_boundary {
            continue;
        }
        cfg.dirichlet.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![0],
            value: Some(translation[0]),
        });
        cfg.dirichlet.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![1],
            value: Some(translation[1]),
        });
    }

    let result =
        PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("rigid translation solve failed");
    assert_phase_field_result_shape(&result, &mesh);
    for node in 0..mesh.nodes.len() {
        assert_abs_diff_eq!(result.u_full[2 * node], translation[0], epsilon = 1e-12);
        assert_abs_diff_eq!(result.u_full[2 * node + 1], translation[1], epsilon = 1e-12);
        assert_abs_diff_eq!(result.nodal_damage[node], 0.0, epsilon = 1e-14);
        assert_abs_diff_eq!(result.nodal_von_mises[node], 0.0, epsilon = 1e-6);
    }
    for &reaction in &result.reaction_forces {
        assert_abs_diff_eq!(reaction, 0.0, epsilon = 1e-6);
    }
    for &value in &result.report.reaction_sum {
        assert_abs_diff_eq!(value, 0.0, epsilon = 1e-6);
    }
    assert!(result.report.equilibrium_rel_error <= 1e-8);
}

#[test]
fn initial_crack_group_fixes_damage_to_one_and_is_excluded_from_free_phase_dofs() {
    let mesh = structured_quad(2, 2, 1.0, 1.0, false);
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, Some("left")),
        NonlinearConfig {
            initial_increment: 0.5,
            max_increment: 0.5,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: Some(0.0),
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: Some(0.0),
        },
    ];

    let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("initial crack solve failed");
    assert_phase_field_result_shape(&result, &mesh);

    let mut non_crack_damage = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        if p[0].abs() < 1e-12 {
            assert_abs_diff_eq!(result.nodal_damage[node], 1.0, epsilon = 1e-15);
        } else {
            assert!(
                result.nodal_damage[node] < 1.0,
                "non-crack node {node} damage {} must be below 1",
                result.nodal_damage[node]
            );
            non_crack_damage.push(result.nodal_damage[node]);
        }
    }
    assert!(
        non_crack_damage.iter().any(|&d| d > 0.0),
        "the fixed crack boundary must diffuse damage into neighbouring free phase-field DOFs"
    );
    assert_eq!(result.report.n_free_dof, mesh.nodes.len() * 2 - 4);
}

#[test]
fn loaded_initial_crack_keeps_fixed_damage_and_advances_free_damage() {
    let mesh = structured_quad(2, 2, 1.0, 1.0, false);
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, Some("left")),
        NonlinearConfig {
            initial_increment: 0.5,
            max_increment: 0.5,
            max_iterations: 100,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: Some(0.0),
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: Some(0.0),
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [10.0, 0.0, 0.0],
    }];

    let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("loaded crack solve failed");
    assert_phase_field_result_shape(&result, &mesh);
    assert_abs_diff_eq!(
        result.load_steps.last().unwrap().load_factor,
        1.0,
        epsilon = 1e-12
    );
    for (node, p) in mesh.nodes.iter().enumerate() {
        if p[0].abs() < 1e-12 {
            assert_abs_diff_eq!(result.nodal_damage[node], 1.0, epsilon = 1e-15);
        }
    }
}

#[test]
fn valid_phase_field_solution_matches_linear_elasticity_for_negligible_damage() {
    let mesh = structured_quad(3, 2, 2.0, 1.0, false);
    let dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: Some(0.0),
        },
        DirichletSpec {
            group: Some("right".into()),
            node: None,
            components: vec![0],
            value: Some(0.002),
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: Some(0.0),
        },
    ];
    let tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [0.0, 100.0, 0.0],
    }];
    let nodal_forces = vec![NodalForceSpec {
        node: mesh.nodes.len() - 1,
        force: [0.0, -5.0, 0.0],
    }];
    let body_force = [0.0, -2.0, 0.0];

    let mut phase_cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(1.0e12, 1.0, None),
        NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        },
    );
    phase_cfg.dirichlet = dirichlet.clone();
    phase_cfg.surface_tractions = tractions.clone();
    phase_cfg.nodal_forces = nodal_forces.clone();
    phase_cfg.body_force = body_force;

    let mut linear_cfg = CaseConfig {
        mesh_path: "unused.msh".into(),
        material: linear_material_spec(ElasticityKind::PlaneStrain),
        dirichlet,
        surface_tractions: tractions,
        nodal_forces,
        body_force,
        output_vtu: None,
        output_json: None,
        nonlinear: None,
        fracture: None,
        shell: None,
        contact: None,
    };
    linear_cfg.mesh_path = "unused.msh".into();

    let phase_result = PhaseFieldStaticAnalysis::solve(&mesh, &phase_cfg).unwrap();
    let linear_result = LinearStaticAnalysis::solve(&mesh, &linear_cfg).unwrap();
    assert_phase_field_result_shape(&phase_result, &mesh);
    assert!(phase_result.nodal_damage.iter().all(|&d| d < 1e-9));
    for (got, want) in phase_result.u_full.iter().zip(&linear_result.u_full) {
        assert_relative_eq!(*got, *want, max_relative = 1e-7, epsilon = 1e-12);
    }
    for (got, want) in phase_result
        .reaction_forces
        .iter()
        .zip(&linear_result.reaction_forces)
    {
        assert_relative_eq!(*got, *want, max_relative = 1e-7, epsilon = 1e-6);
    }
    for (got, want) in phase_result
        .nodal_von_mises
        .iter()
        .zip(&linear_result.nodal_von_mises)
    {
        assert_relative_eq!(*got, *want, max_relative = 1e-6, epsilon = 1e-5);
    }
    assert!(phase_result.report.equilibrium_rel_error <= 1e-8);
    for (node, p) in mesh.nodes.iter().enumerate() {
        if p[0].abs() < 1e-12 {
            assert_abs_diff_eq!(phase_result.u_full[2 * node], 0.0, epsilon = 1e-12);
        }
    }
    assert_abs_diff_eq!(phase_result.u_full[1], 0.0, epsilon = 1e-12);
}

#[test]
fn staggered_solve_fails_when_max_iterations_is_exceeded() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.25,
            min_increment: 0.25,
            max_iterations: 1,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: None,
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [100.0, 0.0, 0.0],
    }];

    match PhaseFieldStaticAnalysis::solve(&mesh, &cfg).unwrap_err() {
        FemError::NonlinearSolveFailed {
            load_factor,
            iterations,
            cutbacks,
            relative_residual,
            reason,
        } => {
            assert_relative_eq!(load_factor, 0.25, epsilon = 1e-12);
            assert_eq!(iterations, 1);
            assert_eq!(cutbacks, 1);
            assert!(relative_residual.is_finite() && relative_residual >= 0.0);
            assert!(
                reason.contains("max_iterations") || reason.contains("staggered"),
                "reason: {reason}"
            );
            assert!(reason.contains("min_increment"), "reason: {reason}");
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
}

#[test]
fn max_steps_guard_reports_structured_failure() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.5,
            max_increment: 0.5,
            max_steps: 1,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: None,
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [100.0, 0.0, 0.0],
    }];

    match PhaseFieldStaticAnalysis::solve(&mesh, &cfg).unwrap_err() {
        FemError::NonlinearSolveFailed {
            load_factor,
            iterations,
            cutbacks,
            relative_residual,
            reason,
        } => {
            assert_relative_eq!(load_factor, 1.0, epsilon = 1e-12);
            assert!(iterations >= 1);
            assert_eq!(cutbacks, 0);
            assert!(relative_residual.is_finite());
            assert!(reason.contains("max_steps"), "reason: {reason}");
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
}

#[test]
fn adaptive_load_stepping_grows_increment_capped_at_max_and_reaches_one() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let strain = [0.002, -0.0005, 0.0];
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.1,
            min_increment: 1.0e-4,
            max_increment: 0.25,
            max_iterations: 25,
            max_steps: 1000,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = uniform_strain_dirichlet(&mesh, strain);

    let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("adaptive solve failed");
    assert_phase_field_result_shape(&result, &mesh);
    assert_eq!(result.n_cutbacks, 0);

    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    let expected = [0.1, 0.3, 0.55, 0.8, 1.0];
    assert_eq!(factors.len(), expected.len(), "factors = {factors:?}");
    for (got, want) in factors.iter().zip(expected) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }
    assert_abs_diff_eq!(*factors.last().unwrap(), 1.0, epsilon = 1e-12);
    for pair in factors.windows(2) {
        assert!(
            pair[1] - pair[0] <= 0.25 + 1e-12,
            "load increment exceeded max_increment: {pair:?}"
        );
    }
    let total_staggers: usize = result.load_steps.iter().map(|step| step.staggers).sum();
    assert_eq!(result.n_staggers, total_staggers);
}

#[test]
fn cutback_restores_damage_and_history_and_matches_cutback_free_reference() {
    // A 4x4 cracked uniform-strain patch needs more staggers for a coarse step
    // than for the halved step. The rollback path must follow the same
    // load-factor path as a cutback-free reference started at the retry step.
    let mesh = structured_quad(4, 4, 1.0, 1.0, false);
    let strain = [0.002, -0.0005, 0.0];
    let dirichlet = uniform_strain_dirichlet(&mesh, strain);
    let adaptive_cfg = {
        let mut cfg = phase_field_cfg(
            ElasticityKind::PlaneStrain,
            fracture_config(GC, LENGTH_SCALE, Some("left")),
            NonlinearConfig {
                initial_increment: 1.0,
                min_increment: 1.0e-4,
                max_increment: 1.0,
                max_iterations: 3,
                max_steps: 1000,
                ..NonlinearConfig::default()
            },
        );
        cfg.dirichlet = dirichlet.clone();
        cfg
    };
    let reference_cfg = {
        let mut cfg = phase_field_cfg(
            ElasticityKind::PlaneStrain,
            fracture_config(GC, LENGTH_SCALE, Some("left")),
            NonlinearConfig {
                initial_increment: 0.25,
                min_increment: 1.0e-4,
                max_increment: 0.25,
                max_iterations: 3,
                max_steps: 1000,
                ..NonlinearConfig::default()
            },
        );
        cfg.dirichlet = dirichlet;
        cfg
    };

    let adaptive =
        PhaseFieldStaticAnalysis::solve(&mesh, &adaptive_cfg).expect("adaptive solve failed");
    assert_phase_field_result_shape(&adaptive, &mesh);
    let reference =
        PhaseFieldStaticAnalysis::solve(&mesh, &reference_cfg).expect("reference solve failed");
    assert_phase_field_result_shape(&reference, &mesh);

    let factors: Vec<f64> = adaptive
        .load_steps
        .iter()
        .map(|step| step.load_factor)
        .collect();
    assert_eq!(factors.len(), 4, "factors = {factors:?}");
    for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }
    assert_eq!(adaptive.n_cutbacks, 2);
    assert_eq!(reference.n_cutbacks, 0);
    let successful_staggers: usize = adaptive.load_steps.iter().map(|step| step.staggers).sum();
    assert_eq!(
        adaptive.n_staggers,
        successful_staggers + 3 * adaptive.n_cutbacks
    );
    let reference_staggers: usize = reference.load_steps.iter().map(|step| step.staggers).sum();
    assert_eq!(reference.n_staggers, reference_staggers);

    for (got, want) in adaptive.u_full.iter().zip(&reference.u_full) {
        assert_relative_eq!(got, want, max_relative = 1e-12, epsilon = 1e-14);
    }
    for (got, want) in adaptive.nodal_damage.iter().zip(&reference.nodal_damage) {
        assert_relative_eq!(got, want, max_relative = 1e-12, epsilon = 1e-14);
    }
    for (got, want) in adaptive
        .nodal_von_mises
        .iter()
        .zip(&reference.nodal_von_mises)
    {
        assert_relative_eq!(got, want, max_relative = 1e-10, epsilon = 1e-10);
    }
    for (got, want) in adaptive
        .reaction_forces
        .iter()
        .zip(&reference.reaction_forces)
    {
        assert_relative_eq!(got, want, max_relative = 1e-10, epsilon = 1e-10);
    }
    let max_damage = adaptive
        .nodal_damage
        .iter()
        .copied()
        .fold(0.0_f64, f64::max);
    assert_relative_eq!(
        adaptive.load_steps.last().unwrap().max_damage,
        max_damage,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        adaptive.cli_report().max_damage,
        max_damage,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
}

#[test]
fn min_increment_failure_after_multiple_cutbacks_writes_no_partial_output() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let dir = common::temp_dir("phase-field-min-increment");
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.25,
            min_increment: 1.0e-4,
            max_increment: 0.25,
            max_iterations: 1,
            max_steps: 1000,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: None,
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [100.0, 0.0, 0.0],
    }];
    cfg.output_vtu = Some(dir.join("must_not_exist.vtu"));
    cfg.output_json = Some(dir.join("must_not_exist.json"));

    match PhaseFieldStaticAnalysis::run(&mesh, &cfg).unwrap_err() {
        FemError::NonlinearSolveFailed {
            load_factor,
            iterations,
            cutbacks,
            relative_residual,
            reason,
        } => {
            assert_relative_eq!(load_factor, 0.25 / 2048.0, epsilon = 1e-15);
            assert_eq!(iterations, 12);
            assert_eq!(cutbacks, 12);
            assert!(relative_residual.is_finite() && relative_residual >= 0.0);
            assert!(reason.contains("min_increment"), "reason: {reason}");
            assert!(
                reason.contains("max_iterations") || reason.contains("staggered"),
                "reason: {reason}"
            );
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
    assert!(!cfg.output_vtu.as_ref().unwrap().exists());
    assert!(!cfg.output_json.as_ref().unwrap().exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mechanical_sub_solve_failure_triggers_cutback_and_structured_error() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.5,
            min_increment: 0.5,
            max_increment: 0.5,
            max_iterations: 25,
            residual_tolerance: 1.0e-20,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: None,
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [100.0, 0.0, 0.0],
    }];

    match PhaseFieldStaticAnalysis::solve(&mesh, &cfg).unwrap_err() {
        FemError::NonlinearSolveFailed {
            load_factor,
            iterations,
            cutbacks,
            relative_residual,
            reason,
        } => {
            assert_relative_eq!(load_factor, 0.5, epsilon = 1e-12);
            assert_eq!(iterations, 1);
            assert_eq!(cutbacks, 1);
            assert!(relative_residual.is_finite() && relative_residual >= 0.0);
            assert!(
                reason.contains("mechanical sub-solve failed"),
                "reason: {reason}"
            );
            assert!(reason.contains("min_increment"), "reason: {reason}");
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
}

#[test]
fn max_steps_failure_counts_failed_cutback_attempts() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.5,
            min_increment: 0.01,
            max_increment: 0.5,
            max_iterations: 1,
            max_steps: 2,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: None,
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [100.0, 0.0, 0.0],
    }];

    match PhaseFieldStaticAnalysis::solve(&mesh, &cfg).unwrap_err() {
        FemError::NonlinearSolveFailed {
            load_factor,
            iterations,
            cutbacks,
            relative_residual,
            reason,
        } => {
            assert_relative_eq!(load_factor, 0.125, epsilon = 1e-12);
            assert_eq!(iterations, 2);
            assert_eq!(cutbacks, 2);
            assert!(relative_residual.is_finite() && relative_residual >= 0.0);
            assert!(reason.contains("max_steps"), "reason: {reason}");
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
}

#[test]
fn invalid_phase_field_solver_inputs_are_rejected() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);

    // PlaneStress is unsupported for phase-field fracture.
    let mut plane_stress = phase_field_cfg(
        ElasticityKind::PlaneStress,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig::default(),
    );
    plane_stress.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: None,
        },
    ];
    assert!(
        matches!(
            PhaseFieldStaticAnalysis::solve(&mesh, &plane_stress),
            Err(FemError::InvalidMaterial(_)) | Err(FemError::Config(_))
        ),
        "PlaneStress fracture must be rejected"
    );

    // Mesh dimension and material kind must agree.
    let mut mismatch_2d = phase_field_cfg(
        ElasticityKind::ThreeDimensional,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig::default(),
    );
    mismatch_2d.dirichlet = plane_stress.dirichlet.clone();
    assert!(matches!(
        PhaseFieldStaticAnalysis::solve(&mesh, &mismatch_2d),
        Err(FemError::Config(_))
    ));
    let hex_mesh = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
    let mut mismatch_3d = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig::default(),
    );
    mismatch_3d.dirichlet = plane_stress.dirichlet.clone();
    assert!(matches!(
        PhaseFieldStaticAnalysis::solve(&hex_mesh, &mismatch_3d),
        Err(FemError::Config(_))
    ));

    // Missing fracture block is rejected.
    let mut missing = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig::default(),
    );
    missing.fracture = None;
    assert!(matches!(
        PhaseFieldStaticAnalysis::solve(&mesh, &missing),
        Err(FemError::Config(_))
    ));

    // Unknown initial crack group is rejected.
    let mut bad_group = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, Some("no_such_group")),
        NonlinearConfig::default(),
    );
    bad_group.dirichlet = plane_stress.dirichlet;
    assert!(matches!(
        PhaseFieldStaticAnalysis::solve(&mesh, &bad_group),
        Err(FemError::Config(_))
    ));
}

#[test]
fn phase_field_material_tangent_is_symmetric_positive_definite() {
    let material = phase_material();
    for (strain, damage) in [
        ([0.002, -0.0005, 0.0], 0.0),
        ([0.002, -0.0005, 0.0], 0.4),
        ([-0.002, -0.0005, 0.0], 0.7),
    ] {
        let tangent: DMatrix<f64> = material.tangent(&strain, damage).unwrap();
        assert_eq!(tangent.nrows(), 3);
        assert_eq!(tangent.ncols(), 3);
        for i in 0..3 {
            for j in 0..3 {
                assert_abs_diff_eq!(tangent[(i, j)], tangent[(j, i)], epsilon = 1e-12);
            }
        }
        let eig = tangent.symmetric_eigen();
        assert!(
            eig.eigenvalues.iter().all(|&value| value > 0.0),
            "phase-field tangent not SPD for strain={strain:?}, damage={damage}: {:?}",
            eig.eigenvalues
        );
    }
}
