mod common;

use approx::{assert_abs_diff_eq, assert_relative_eq};
use std::path::PathBuf;

use rust_fem::analysis::{LinearStaticAnalysis, NonlinearAnalysisResult, NonlinearStaticAnalysis};
use rust_fem::error::FemError;
use rust_fem::io::{
    CaseConfig, DirichletSpec, MaterialSpec, NodalForceSpec, NonlinearConfig, SurfaceTractionSpec,
    write_json_result, write_vtu_result,
};
use rust_fem::material::{ElasticityKind, J2Plasticity, J2State, MaterialModel, von_mises_stress};
use rust_fem::mesh::{Mesh, structured_quad};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;
const YIELD: f64 = 250.0;
const HARDENING: f64 = 10_000.0;

fn j2_material(yield_stress: f64) -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::J2Plasticity,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind: ElasticityKind::PlaneStrain,
        yield_stress: Some(yield_stress),
        hardening_modulus: Some(HARDENING),
    }
}

fn base_case(material: MaterialSpec, nonlinear: Option<NonlinearConfig>) -> CaseConfig {
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material,
        dirichlet: Vec::new(),
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear,
        fracture: None,
        shell: None,
        contact: None,
    }
}

fn assert_nonlinear_results_approx(
    actual: &NonlinearAnalysisResult,
    expected: &NonlinearAnalysisResult,
) {
    assert_eq!(actual.report.n_nodes, expected.report.n_nodes);
    assert_eq!(actual.report.n_elements, expected.report.n_elements);
    assert_eq!(actual.report.n_total_dof, expected.report.n_total_dof);
    assert_eq!(actual.report.n_free_dof, expected.report.n_free_dof);
    assert_abs_diff_eq!(
        actual.report.relative_residual,
        expected.report.relative_residual,
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(
        actual.report.equilibrium_rel_error,
        expected.report.equilibrium_rel_error,
        epsilon = 1e-15
    );
    assert_abs_diff_eq!(
        actual.report.max_displacement_norm,
        expected.report.max_displacement_norm,
        epsilon = 1e-15
    );
    for (got, want) in actual
        .report
        .reaction_sum
        .iter()
        .zip(&expected.report.reaction_sum)
    {
        assert_abs_diff_eq!(*got, *want, epsilon = 1e-12);
    }
    assert_eq!(actual.u_full.len(), expected.u_full.len());
    for (got, want) in actual.u_full.iter().zip(&expected.u_full) {
        assert_abs_diff_eq!(*got, *want, epsilon = 1e-14);
    }
    assert_eq!(actual.reaction_forces.len(), expected.reaction_forces.len());
    for (got, want) in actual.reaction_forces.iter().zip(&expected.reaction_forces) {
        assert_abs_diff_eq!(*got, *want, epsilon = 1e-14);
    }
    assert_eq!(actual.nodal_von_mises.len(), expected.nodal_von_mises.len());
    for (got, want) in actual.nodal_von_mises.iter().zip(&expected.nodal_von_mises) {
        assert_abs_diff_eq!(*got, *want, epsilon = 1e-14);
    }
    match (
        &actual.nodal_equivalent_plastic_strain,
        &expected.nodal_equivalent_plastic_strain,
    ) {
        (Some(got), Some(want)) => {
            assert_eq!(got.len(), want.len());
            for (a, b) in got.iter().zip(want) {
                assert_abs_diff_eq!(*a, *b, epsilon = 1e-14);
            }
        }
        (None, None) => {}
        other => panic!("nodal_equivalent_plastic_strain mismatch: {other:?}"),
    }
    assert_eq!(actual.load_steps.len(), expected.load_steps.len());
    for (got, want) in actual.load_steps.iter().zip(&expected.load_steps) {
        assert_eq!(got.iterations, want.iterations);
        assert_abs_diff_eq!(got.load_factor, want.load_factor, epsilon = 1e-15);
        assert_abs_diff_eq!(
            got.relative_residual,
            want.relative_residual,
            epsilon = 1e-15
        );
        assert_abs_diff_eq!(
            got.displacement_increment_norm,
            want.displacement_increment_norm,
            epsilon = 1e-15
        );
        assert_abs_diff_eq!(
            got.max_displacement_norm,
            want.max_displacement_norm,
            epsilon = 1e-15
        );
    }
    assert_eq!(actual.n_newton_iterations, expected.n_newton_iterations);
    assert_eq!(actual.n_cutbacks, expected.n_cutbacks);
}

fn uniform_benchmark_case(mesh: &Mesh, strain: [f64; 3]) -> CaseConfig {
    let lx = 2.0;
    let ly = 1.0;
    let mut dirichlet = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        let boundary = p[0].abs() < 1e-12
            || (p[0] - lx).abs() < 1e-12
            || p[1].abs() < 1e-12
            || (p[1] - ly).abs() < 1e-12;
        if !boundary {
            continue;
        }
        let ux = strain[0] * p[0] + 0.5 * strain[2] * p[1];
        let uy = strain[1] * p[1] + 0.5 * strain[2] * p[0];
        dirichlet.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![0],
            value: Some(ux),
        });
        dirichlet.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![1],
            value: Some(uy),
        });
    }
    let nonlinear = NonlinearConfig {
        initial_increment: 0.25,
        ..Default::default()
    };
    let mut cfg = base_case(j2_material(YIELD), Some(nonlinear));
    cfg.dirichlet = dirichlet;
    cfg
}

#[test]
fn j2_plane_strain_quad4_uniform_deformation_matches_material_point() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let strain = [0.012, -0.002, 0.003];
    let cfg = uniform_benchmark_case(&mesh, strain);

    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("uniform J2 solve failed");

    assert_eq!(result.u_full.len(), mesh.nodes.len() * 2);
    assert_eq!(result.reaction_forces.len(), mesh.nodes.len() * 2);
    assert_eq!(result.nodal_von_mises.len(), mesh.nodes.len());
    let peeq = result
        .nodal_equivalent_plastic_strain
        .as_ref()
        .expect("J2 result must include nodal equivalent plastic strain");
    assert_eq!(peeq.len(), mesh.nodes.len());

    assert_eq!(result.load_steps.len(), 4);
    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }
    assert_eq!(result.n_cutbacks, 0);
    let total_iterations: usize = result.load_steps.iter().map(|s| s.iterations).sum();
    assert_eq!(result.n_newton_iterations, total_iterations);
    assert!(total_iterations >= result.load_steps.len());
    for step in &result.load_steps {
        assert!(step.relative_residual <= 1e-8 + 1e-12);
        assert!(step.displacement_increment_norm.is_finite());
        assert!(step.displacement_increment_norm >= 0.0);
        assert!(step.max_displacement_norm.is_finite());
        assert!(step.max_displacement_norm > 0.0);
    }

    assert_eq!(result.report.n_nodes, mesh.nodes.len());
    assert_eq!(result.report.n_elements, mesh.domain_cells().len());
    assert_eq!(result.report.n_total_dof, mesh.nodes.len() * 2);
    assert_eq!(result.report.n_free_dof, 2);
    assert!(result.report.relative_residual <= 1e-8);
    assert!(
        result.report.equilibrium_rel_error <= 1e-8,
        "equilibrium_rel_error = {}",
        result.report.equilibrium_rel_error
    );
    for (k, &value) in result.report.reaction_sum.iter().enumerate() {
        assert!(
            value.abs() < 1e-6,
            "reaction_sum[{k}] = {value} should vanish for self-equilibrated uniform stress"
        );
    }

    // Exact linear displacement field is reproduced on every node.
    let mut center_node = None;
    let mut max_disp_norm: f64 = 0.0;
    for (node, p) in mesh.nodes.iter().enumerate() {
        let ux = strain[0] * p[0] + 0.5 * strain[2] * p[1];
        let uy = strain[1] * p[1] + 0.5 * strain[2] * p[0];
        assert_abs_diff_eq!(result.u_full[2 * node], ux, epsilon = 1e-10);
        assert_abs_diff_eq!(result.u_full[2 * node + 1], uy, epsilon = 1e-10);
        max_disp_norm = max_disp_norm.max((ux * ux + uy * uy).sqrt());
        if (p[0] - 1.0).abs() < 1e-12 && (p[1] - 0.5).abs() < 1e-12 {
            center_node = Some(node);
        }
    }
    assert_relative_eq!(
        result.report.max_displacement_norm,
        max_disp_norm,
        max_relative = 1e-10,
        epsilon = 1e-14
    );
    let center_node = center_node.expect("2x2 structured quad has a center node");
    assert_abs_diff_eq!(
        result.reaction_forces[2 * center_node],
        0.0,
        epsilon = 1e-12
    );
    assert_abs_diff_eq!(
        result.reaction_forces[2 * center_node + 1],
        0.0,
        epsilon = 1e-12
    );

    // Independent material-point oracle at the uniform strain state.
    let material = J2Plasticity::new(E, NU, ElasticityKind::PlaneStrain, YIELD, HARDENING).unwrap();
    let expected_point = material.update(&strain, &J2State::default()).unwrap();
    let expected_peeq = expected_point.state.equivalent_plastic_strain;
    assert!(
        expected_peeq > 0.0,
        "benchmark strain must exceed yield, got PEEQ={expected_peeq}"
    );
    let expected_vm = von_mises_stress(
        expected_point.stress_3d[0],
        expected_point.stress_3d[1],
        expected_point.stress_3d[2],
        expected_point.stress_3d[3],
        expected_point.stress_3d[4],
        expected_point.stress_3d[5],
    );
    assert!(expected_vm > YIELD);
    for (node, &vm) in result.nodal_von_mises.iter().enumerate() {
        assert!(
            (vm - expected_vm).abs() <= 1e-8 * expected_vm.abs().max(1.0),
            "node {node} nodal von Mises mismatch: {vm} vs {expected_vm}"
        );
        assert!(
            (peeq[node] - expected_peeq).abs() <= 1e-8 * expected_peeq.abs().max(1e-10),
            "node {node} PEEQ mismatch: {} vs {expected_peeq}",
            peeq[node]
        );
    }
}

#[test]
fn j2_dead_loads_constraints_and_reactions_match_linear_elastic_solution() {
    let mesh = structured_quad(3, 2, 2.0, 1.0, false);
    let dirichlet = vec![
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
    let tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [100.0, 0.0, 0.0],
    }];
    let nodal_forces = vec![NodalForceSpec {
        node: mesh.nodes.len() - 1,
        force: [0.0, -20.0, 0.0],
    }];
    let body_force = [0.0, -0.5, 0.0];

    let nonlinear = NonlinearConfig {
        initial_increment: 0.25,
        ..Default::default()
    };
    let mut cfg = base_case(j2_material(1.0e9), Some(nonlinear));
    cfg.dirichlet = dirichlet.clone();
    cfg.surface_tractions = tractions.clone();
    cfg.nodal_forces = nodal_forces.clone();
    cfg.body_force = body_force;

    let mut linear_cfg = base_case(
        MaterialSpec {
            model: MaterialModel::LinearElastic,
            youngs_modulus: E,
            poisson_ratio: NU,
            kind: ElasticityKind::PlaneStrain,
            yield_stress: None,
            hardening_modulus: None,
        },
        None,
    );
    linear_cfg.dirichlet = dirichlet;
    linear_cfg.surface_tractions = tractions;
    linear_cfg.nodal_forces = nodal_forces;
    linear_cfg.body_force = body_force;

    let linear = LinearStaticAnalysis::solve(&mesh, &linear_cfg).unwrap();
    let nonlinear_result =
        NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("elastic-regime J2 solve failed");

    assert_eq!(nonlinear_result.u_full.len(), linear.u_full.len());
    for (got, want) in nonlinear_result.u_full.iter().zip(&linear.u_full) {
        assert_relative_eq!(*got, *want, max_relative = 1e-9, epsilon = 1e-12);
    }
    for (got, want) in nonlinear_result
        .reaction_forces
        .iter()
        .zip(&linear.reaction_forces)
    {
        assert_relative_eq!(*got, *want, max_relative = 1e-9, epsilon = 1e-8);
    }
    for (got, want) in nonlinear_result
        .nodal_von_mises
        .iter()
        .zip(&linear.nodal_von_mises)
    {
        assert_relative_eq!(*got, *want, max_relative = 1e-8, epsilon = 1e-8);
    }
    for (got, want) in nonlinear_result
        .report
        .reaction_sum
        .iter()
        .zip(&linear.report.reaction_sum)
    {
        assert_relative_eq!(*got, *want, max_relative = 1e-9, epsilon = 1e-6);
    }
    assert!(nonlinear_result.report.equilibrium_rel_error <= 1e-8);
    assert!(nonlinear_result.report.relative_residual <= 1e-8);

    let peeq = nonlinear_result
        .nodal_equivalent_plastic_strain
        .as_ref()
        .expect("J2 always reports nodal PEEQ");
    for &value in peeq {
        assert_abs_diff_eq!(value, 0.0, epsilon = 1e-15);
    }

    // Homogeneous zero constraints remain exactly zero.
    for (node, p) in mesh.nodes.iter().enumerate() {
        if p[0].abs() < 1e-12 {
            assert_abs_diff_eq!(nonlinear_result.u_full[2 * node], 0.0, epsilon = 1e-12);
        }
    }
    assert_abs_diff_eq!(nonlinear_result.u_full[1], 0.0, epsilon = 1e-12);

    let factors: Vec<f64> = nonlinear_result
        .load_steps
        .iter()
        .map(|s| s.load_factor)
        .collect();
    for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }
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

#[test]
fn nonlinear_run_writes_final_vtu_json_and_cross_validates_with_result() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let strain = [0.012, -0.002, 0.003];
    let dir = common::temp_dir("nonlinear-output");
    let vtu_path: PathBuf = dir.join("out/final.vtu");
    let json_path: PathBuf = dir.join("out/final.json");
    let mut cfg = uniform_benchmark_case(&mesh, strain);
    cfg.output_vtu = Some(vtu_path.clone());
    cfg.output_json = Some(json_path.clone());

    let pure = NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap();
    assert!(!vtu_path.exists(), "solve must not write VTU");
    assert!(!json_path.exists(), "solve must not write JSON");

    let result = NonlinearStaticAnalysis::run(&mesh, &cfg).unwrap();
    assert_nonlinear_results_approx(&result, &pure);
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
    for (a, b) in exported["reaction_sum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .zip(result.report.reaction_sum.iter())
    {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-6);
    }
    assert_eq!(
        exported["n_free_dof"].as_u64().unwrap() as usize,
        result.report.n_free_dof
    );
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

    let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
    assert!(vtu_text.contains("Name=\"EquivalentPlasticStrain\""));
    let points = vtu_points(&vtu_text);
    assert_eq!(points.len(), mesh.nodes.len() * 3);
    for (node, p) in mesh.nodes.iter().enumerate() {
        for comp in 0..3 {
            assert_abs_diff_eq!(points[node * 3 + comp], p[comp], epsilon = 1e-12);
        }
    }
    let displacement = vtu_data_array_after(&vtu_text, "Name=\"Displacement\"");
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
        assert_abs_diff_eq!(displacement[node * 3 + 2], 0.0, epsilon = 1e-30);
    }
    let von_mises = vtu_data_array_after(&vtu_text, "Name=\"NodalVonMises\"");
    assert_eq!(von_mises.len(), result.nodal_von_mises.len());
    for (a, b) in von_mises.iter().zip(&result.nodal_von_mises) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    let vtu_peeq = vtu_data_array_after(&vtu_text, "Name=\"EquivalentPlasticStrain\"");
    assert_eq!(vtu_peeq.len(), peeq.len());
    for (a, b) in vtu_peeq.iter().zip(peeq) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }

    // Linear output helpers keep the legacy field set with no plastic fields.
    let linear_mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let mut linear_cfg = base_case(
        MaterialSpec {
            model: MaterialModel::LinearElastic,
            youngs_modulus: E,
            poisson_ratio: NU,
            kind: ElasticityKind::PlaneStrain,
            yield_stress: None,
            hardening_modulus: None,
        },
        None,
    );
    linear_cfg.dirichlet = vec![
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
    linear_cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [100.0, 0.0, 0.0],
    }];
    let linear_result = LinearStaticAnalysis::solve(&linear_mesh, &linear_cfg).unwrap();
    let linear_vtu = dir.join("linear.vtu");
    let linear_json = dir.join("linear.json");
    write_vtu_result(&linear_vtu, &linear_mesh, &linear_result).unwrap();
    write_json_result(&linear_json, &linear_result).unwrap();
    let linear_vtu_text = std::fs::read_to_string(&linear_vtu).unwrap();
    assert!(!linear_vtu_text.contains("EquivalentPlasticStrain"));
    let linear_json_value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&linear_json).unwrap()).unwrap();
    assert!(
        linear_json_value
            .get("nodal_equivalent_plastic_strain")
            .is_none()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn j2_newton_and_load_step_failures_are_structured() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let mut cfg = base_case(
        j2_material(YIELD),
        Some(NonlinearConfig {
            initial_increment: 0.25,
            min_increment: 0.25,
            max_iterations: 1,
            ..Default::default()
        }),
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
        traction: [300.0, 0.0, 0.0],
    }];
    let dir = common::temp_dir("nonlinear-failure");
    cfg.output_vtu = Some(dir.join("must_not_exist.vtu"));
    cfg.output_json = Some(dir.join("must_not_exist.json"));

    match NonlinearStaticAnalysis::run(&mesh, &cfg).unwrap_err() {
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
            assert!(reason.contains("max_iterations"), "reason: {reason}");
            assert!(reason.contains("min_increment"), "reason: {reason}");
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
    assert!(!cfg.output_vtu.as_ref().unwrap().exists());
    assert!(!cfg.output_json.as_ref().unwrap().exists());
    let _ = std::fs::remove_dir_all(&dir);

    let mut max_steps_cfg = cfg.clone();
    max_steps_cfg.nonlinear = Some(NonlinearConfig {
        initial_increment: 0.5,
        max_increment: 0.5,
        max_iterations: 25,
        max_steps: 1,
        ..Default::default()
    });
    match NonlinearStaticAnalysis::solve(&mesh, &max_steps_cfg).unwrap_err() {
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
            assert!(
                reason.contains("max_steps"),
                "reason should mention max_steps, got: {reason}"
            );
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
}

fn tension_case(nonlinear: NonlinearConfig) -> CaseConfig {
    let mut cfg = base_case(j2_material(YIELD), Some(nonlinear));
    cfg.dirichlet = vec![DirichletSpec {
        group: Some("left".into()),
        node: None,
        components: vec![0, 1],
        value: None,
    }];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [300.0, 0.0, 0.0],
    }];
    cfg
}

#[test]
fn adaptive_load_stepping_grows_increment_capped_at_max_and_clamps_target_to_one() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let cfg = tension_case(NonlinearConfig {
        initial_increment: 0.1,
        min_increment: 1e-4,
        max_increment: 0.25,
        max_iterations: 25,
        max_steps: 1000,
        ..Default::default()
    });

    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("adaptive solve failed");
    assert_eq!(result.n_cutbacks, 0);
    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    let expected = [0.1, 0.3, 0.55, 0.8, 1.0];
    assert_eq!(factors.len(), expected.len(), "factors = {factors:?}");
    for (got, want) in factors.iter().zip(expected) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }
    assert_abs_diff_eq!(*factors.last().unwrap(), 1.0, epsilon = 1e-12);
    let converged_iterations: usize = result.load_steps.iter().map(|s| s.iterations).sum();
    assert_eq!(result.n_newton_iterations, converged_iterations);
    assert!(result.load_steps.iter().all(|step| step.iterations >= 1));
}

#[test]
fn cutback_restores_state_and_converges_to_reference_result() {
    // Single-element uniaxial tension reproduces a uniform strain field, so the
    // cutback path can be replayed independently through the J2 material point.
    let mesh = structured_quad(1, 1, 2.0, 1.0, false);
    let traction = 300.0;
    let mut cfg = base_case(
        j2_material(YIELD),
        Some(NonlinearConfig {
            initial_increment: 0.25,
            min_increment: 1e-4,
            max_increment: 0.25,
            max_iterations: 5,
            max_steps: 1000,
            ..Default::default()
        }),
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
        traction: [traction, 0.0, 0.0],
    }];

    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("cutback solve failed");

    assert_eq!(result.n_cutbacks, 5);
    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    let expected_prefix = [0.25, 0.5, 0.75, 0.875, 0.9375];
    assert!(
        factors.len() > expected_prefix.len(),
        "factors = {factors:?}"
    );
    for (got, want) in factors.iter().zip(expected_prefix) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }
    assert_abs_diff_eq!(*factors.last().unwrap(), 1.0, epsilon = 1e-12);
    let converged_iterations: usize = result.load_steps.iter().map(|s| s.iterations).sum();
    // Every rolled-back attempt exhausted max_iterations = 5 before halving.
    assert_eq!(
        result.n_newton_iterations,
        converged_iterations + 5 * result.n_cutbacks
    );

    // Independent material-point replay over the converged load-factor path.
    let material = J2Plasticity::new(E, NU, ElasticityKind::PlaneStrain, YIELD, HARDENING).unwrap();
    let mut state = J2State::default();
    let mut strain = [0.0_f64; 3];
    for &factor in &factors {
        let target_stress = [traction * factor, 0.0];
        for _ in 0..30 {
            let point = material.update(&strain, &state).unwrap();
            let residual = [
                point.stress[0] - target_stress[0],
                point.stress[1] - target_stress[1],
            ];
            if (residual[0] * residual[0] + residual[1] * residual[1]).sqrt() < 1e-12 {
                break;
            }
            let a = point.tangent[(0, 0)];
            let b = point.tangent[(0, 1)];
            let c = point.tangent[(1, 0)];
            let d = point.tangent[(1, 1)];
            let det = a * d - b * c;
            let dex = (-d * residual[0] + b * residual[1]) / det;
            let dey = (c * residual[0] - a * residual[1]) / det;
            strain[0] += dex;
            strain[1] += dey;
        }
        state = material.update(&strain, &state).unwrap().state;
    }
    let final_point = material.update(&strain, &state).unwrap();
    let expected_vm = von_mises_stress(
        final_point.stress_3d[0],
        final_point.stress_3d[1],
        final_point.stress_3d[2],
        final_point.stress_3d[3],
        final_point.stress_3d[4],
        final_point.stress_3d[5],
    );
    let expected_peeq = state.equivalent_plastic_strain;
    assert!(expected_peeq > 0.0);

    for (node, p) in mesh.nodes.iter().enumerate() {
        assert_relative_eq!(
            result.u_full[2 * node],
            strain[0] * p[0],
            max_relative = 1e-9,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            result.u_full[2 * node + 1],
            strain[1] * p[1],
            max_relative = 1e-9,
            epsilon = 1e-12
        );
    }
    let peeq = result.nodal_equivalent_plastic_strain.as_ref().unwrap();
    for &value in peeq {
        assert_relative_eq!(value, expected_peeq, max_relative = 1e-9, epsilon = 1e-12);
    }
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-9, epsilon = 1e-9);
    }
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);
}

#[test]
fn min_increment_failure_reports_counts_and_writes_no_partial_output() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let dir = common::temp_dir("nonlinear-min-increment");
    let mut cfg = tension_case(NonlinearConfig {
        initial_increment: 0.25,
        min_increment: 1e-4,
        max_increment: 0.25,
        max_iterations: 1,
        max_steps: 1000,
        ..Default::default()
    });
    cfg.output_vtu = Some(dir.join("cutback_fail.vtu"));
    cfg.output_json = Some(dir.join("cutback_fail.json"));

    match NonlinearStaticAnalysis::run(&mesh, &cfg).unwrap_err() {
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
            assert!(reason.contains("max_iterations"), "reason: {reason}");
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
    assert!(!cfg.output_vtu.as_ref().unwrap().exists());
    assert!(!cfg.output_json.as_ref().unwrap().exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn max_steps_failure_counts_failed_cutback_attempts() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let cfg = tension_case(NonlinearConfig {
        initial_increment: 0.5,
        min_increment: 0.01,
        max_increment: 0.5,
        max_iterations: 1,
        max_steps: 2,
        ..Default::default()
    });

    match NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap_err() {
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
