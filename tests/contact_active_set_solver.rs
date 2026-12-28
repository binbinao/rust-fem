//! Integration tests for Phase 4C active-set Newton contact solving:
//! linear-elastic and J2 contact load stepping, active-set open/close/reopen
//! behavior, cutback rollback, structured failure diagnostics, and
//! deterministic repeated runs.

use approx::{assert_abs_diff_eq, assert_relative_eq};

use rust_fem::analysis::{NonlinearAnalysisResult, NonlinearStaticAnalysis};
use rust_fem::contact::{ContactMaterial, PenaltyContactModel};
use rust_fem::error::FemError;
use rust_fem::io::{
    CaseConfig, ContactConfig, ContactPairConfig, DirichletSpec, MaterialSpec, NonlinearConfig,
};
use rust_fem::material::{ElasticityKind, J2Plasticity, LinearElastic, MaterialModel};
use rust_fem::mesh::{Cell, CellType, Mesh, PhysicalGroup};
use rust_fem::validation::validate;

const E: f64 = 1000.0;
const NU: f64 = 0.3;
const PENALTY: f64 = 2000.0;

/// Two stacked 2D Quad4 blocks with distinct interface nodes. The master top
/// edge has outward normal +y and the slave bottom edge is `gap` above it.
fn stacked_quad_2d(gap: f64) -> Mesh {
    Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0],       // 0
            [1.0, 0.0, 0.0],       // 1
            [1.0, 1.0, 0.0],       // 2 master top right
            [0.0, 1.0, 0.0],       // 3 master top left
            [0.0, 1.0 + gap, 0.0], // 4 slave bottom left
            [1.0, 1.0 + gap, 0.0], // 5 slave bottom right
            [1.0, 2.0 + gap, 0.0], // 6
            [0.0, 2.0 + gap, 0.0], // 7
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Quad4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Quad4,
                nodes: vec![4, 5, 6, 7],
                physical_tag: Some(20),
            },
            Cell {
                id: 3,
                cell_type: CellType::Line2,
                nodes: vec![2, 3],
                physical_tag: Some(2),
            },
            Cell {
                id: 4,
                cell_type: CellType::Line2,
                nodes: vec![4, 5],
                physical_tag: Some(1),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 1,
                tag: 1,
                name: Some("slave-bottom".into()),
            },
            PhysicalGroup {
                dimension: 1,
                tag: 2,
                name: Some("master-top".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 10,
                name: Some("master-domain".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 20,
                name: Some("slave-domain".into()),
            },
        ],
    }
}

/// Two stacked 3D Hex8 blocks with distinct interface nodes. The master top
/// Quad4 face has outward normal +z and the slave bottom face is coincident.
fn stacked_hex_3d() -> Mesh {
    let mut nodes = Vec::with_capacity(16);
    for &(x, y, z) in &[
        (0.0, 0.0, 0.0),
        (1.0, 0.0, 0.0),
        (1.0, 1.0, 0.0),
        (0.0, 1.0, 0.0),
        (0.0, 0.0, 1.0),
        (1.0, 0.0, 1.0),
        (1.0, 1.0, 1.0),
        (0.0, 1.0, 1.0),
    ] {
        nodes.push([x, y, z]);
    }
    for &(x, y, z) in &[
        (0.0, 0.0, 1.0),
        (1.0, 0.0, 1.0),
        (1.0, 1.0, 1.0),
        (0.0, 1.0, 1.0),
        (0.0, 0.0, 2.0),
        (1.0, 0.0, 2.0),
        (1.0, 1.0, 2.0),
        (0.0, 1.0, 2.0),
    ] {
        nodes.push([x, y, z]);
    }
    Mesh {
        dim: 3,
        nodes,
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Hex8,
                nodes: (0..8).collect(),
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Hex8,
                nodes: (8..16).collect(),
                physical_tag: Some(20),
            },
            Cell {
                id: 3,
                cell_type: CellType::Quad4,
                nodes: vec![4, 5, 6, 7],
                physical_tag: Some(2),
            },
            Cell {
                id: 4,
                cell_type: CellType::Quad4,
                nodes: vec![8, 9, 10, 11],
                physical_tag: Some(1),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 2,
                tag: 1,
                name: Some("slave-bottom".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 2,
                name: Some("master-top".into()),
            },
            PhysicalGroup {
                dimension: 3,
                tag: 10,
                name: Some("master-domain".into()),
            },
            PhysicalGroup {
                dimension: 3,
                tag: 20,
                name: Some("slave-domain".into()),
            },
        ],
    }
}

fn contact_config(penalty: Option<f64>) -> ContactConfig {
    ContactConfig {
        pairs: vec![ContactPairConfig {
            master: "master-top".into(),
            slave: "slave-bottom".into(),
            penalty_stiffness: penalty,
        }],
    }
}

fn material_spec(
    model: MaterialModel,
    kind: ElasticityKind,
    yield_stress: Option<f64>,
    hardening_modulus: Option<f64>,
) -> MaterialSpec {
    MaterialSpec {
        model,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind,
        yield_stress,
        hardening_modulus,
    }
}

fn nonlinear(initial_increment: f64) -> Option<NonlinearConfig> {
    Some(NonlinearConfig {
        initial_increment,
        ..NonlinearConfig::default()
    })
}

fn fixed_node(node: usize, dim: usize) -> Vec<DirichletSpec> {
    (0..dim)
        .map(|comp| DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![comp],
            value: Some(0.0),
        })
        .collect()
}

fn prescribed_component(node: usize, comp: usize, value: f64) -> DirichletSpec {
    DirichletSpec {
        group: None,
        node: Some(node),
        components: vec![comp],
        value: Some(value),
    }
}

/// 2D stacked compression: bottom edge nodes 0,1 fixed; top edge nodes 6,7
/// prescribed `ux = 0`, `uy = -delta`.
fn compression_2d_config(
    model: MaterialModel,
    kind: ElasticityKind,
    delta: f64,
    contact: ContactConfig,
    nonlinear_cfg: Option<NonlinearConfig>,
) -> CaseConfig {
    let is_j2 = model == MaterialModel::J2Plasticity;
    let mut dirichlet = Vec::new();
    for node in [0usize, 1] {
        dirichlet.extend(fixed_node(node, 2));
    }
    for node in [6usize, 7] {
        dirichlet.push(prescribed_component(node, 0, 0.0));
        dirichlet.push(prescribed_component(node, 1, -delta));
    }
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: material_spec(model, kind, is_j2.then_some(0.5), is_j2.then_some(10.0)),
        dirichlet,
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0; 3],
        output_vtu: None,
        output_json: None,
        nonlinear: nonlinear_cfg,
        fracture: None,
        shell: None,
        contact: Some(contact),
    }
}

fn compression_3d_config() -> CaseConfig {
    let delta = 0.02;
    let mut dirichlet = Vec::new();
    for node in 0..4 {
        dirichlet.extend(fixed_node(node, 3));
    }
    for node in 12..16 {
        dirichlet.push(prescribed_component(node, 0, 0.0));
        dirichlet.push(prescribed_component(node, 1, 0.0));
        dirichlet.push(prescribed_component(node, 2, -delta));
    }
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: material_spec(
            MaterialModel::LinearElastic,
            ElasticityKind::ThreeDimensional,
            None,
            None,
        ),
        dirichlet,
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0; 3],
        output_vtu: None,
        output_json: None,
        nonlinear: nonlinear(0.25),
        fracture: None,
        shell: None,
        contact: Some(contact_config(Some(PENALTY))),
    }
}

fn contact_model_for(
    mesh: &Mesh,
    kind: ElasticityKind,
    model: MaterialModel,
) -> PenaltyContactModel {
    let material = match model {
        MaterialModel::LinearElastic => {
            ContactMaterial::LinearElastic(LinearElastic::new(E, NU, kind).unwrap())
        }
        MaterialModel::J2Plasticity => {
            ContactMaterial::J2Plasticity(J2Plasticity::new(E, NU, kind, 0.5, 10.0).unwrap())
        }
        other => panic!("unsupported contact test material {other:?}"),
    };
    PenaltyContactModel::from_config(mesh, &contact_config(Some(PENALTY)), &material).unwrap()
}

fn assert_finite_contact_result(result: &NonlinearAnalysisResult, n_nodes: usize) {
    let contact = result
        .contact
        .as_ref()
        .expect("contact result must include a summary");
    assert_eq!(contact.n_contact_pairs, 1);
    assert_eq!(contact.load_steps.len(), result.load_steps.len());
    let pressure = result
        .nodal_contact_pressure
        .as_ref()
        .expect("contact result must include nodal contact pressure");
    assert_eq!(pressure.len(), n_nodes);
    assert!(pressure.iter().all(|value| value.is_finite()));
    assert!(result.u_full.iter().all(|value| value.is_finite()));
    for step in &contact.load_steps {
        assert!(step.max_penetration >= 0.0 && step.max_penetration.is_finite());
    }
}

#[test]
fn linear_elastic_contact_2d_patch_converges_and_matches_model_state() {
    let mesh = stacked_quad_2d(0.0);
    let cfg = compression_2d_config(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        0.01,
        contact_config(Some(PENALTY)),
        nonlinear(0.25),
    );
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("linear contact solve failed");
    assert_eq!(result.n_cutbacks, 0);
    assert_finite_contact_result(&result, mesh.nodes.len());
    assert!(result.nodal_equivalent_plastic_strain.is_none());

    let summary = result.contact.as_ref().unwrap();
    assert_eq!(summary.n_active_contacts, 2);
    assert!(summary.max_penetration > 0.0);
    assert!(
        summary
            .load_steps
            .iter()
            .all(|step| step.n_active_contacts == 2 && step.max_penetration > 0.0)
    );

    let pressure = result.nodal_contact_pressure.as_ref().unwrap();
    for &value in pressure.iter().take(4) {
        assert_abs_diff_eq!(value, 0.0, epsilon = 0.0);
    }
    for node in [4usize, 5] {
        assert!(pressure[node] > 0.0);
    }

    // Result contact fields match a direct active-set evaluation at the final
    // converged displacement.
    let model = contact_model_for(
        &mesh,
        ElasticityKind::PlaneStrain,
        MaterialModel::LinearElastic,
    );
    let diagnostics = model.evaluate(&result.u_full).unwrap().diagnostics;
    assert_eq!(diagnostics.n_active_contacts, summary.n_active_contacts);
    assert_abs_diff_eq!(
        diagnostics.max_penetration,
        summary.max_penetration,
        epsilon = 1e-12
    );
    assert_eq!(diagnostics.nodal_contact_pressure.len(), pressure.len());
    for (expected, actual) in diagnostics
        .nodal_contact_pressure
        .iter()
        .zip(pressure.iter())
    {
        assert_abs_diff_eq!(*expected, *actual, epsilon = 1e-10);
    }
    for contact in diagnostics.contacts.iter().filter(|c| c.active) {
        assert_relative_eq!(
            pressure[contact.slave_node],
            PENALTY * contact.penetration,
            max_relative = 1e-10
        );
        assert_relative_eq!(
            contact.pressure,
            PENALTY * contact.penetration,
            max_relative = 1e-10
        );
        assert!(contact.penetration > 0.0);
    }

    // Prescribed top and fixed bottom reactions balance globally (contact and
    // material internal forces are self-equilibrated).
    let dim = 2;
    let top_reaction_y = result.reaction_forces[6 * dim + 1] + result.reaction_forces[7 * dim + 1];
    let bottom_reaction_y = result.reaction_forces[1] + result.reaction_forces[dim + 1];
    assert!(
        top_reaction_y.abs() > 1.0e-6,
        "expected nonzero top compression reaction"
    );
    assert_relative_eq!(top_reaction_y, -bottom_reaction_y, max_relative = 1.0e-9);
    assert_abs_diff_eq!(
        result.report.reaction_sum[0],
        0.0,
        epsilon = 1.0e-6 * top_reaction_y.abs().max(1.0)
    );
    assert_abs_diff_eq!(
        result.report.reaction_sum[1],
        0.0,
        epsilon = 1.0e-6 * top_reaction_y.abs().max(1.0)
    );
}

#[test]
fn linear_elastic_contact_plane_stress_and_3d_compress_converge() {
    let mesh_2d = stacked_quad_2d(0.0);
    let cfg_2d = compression_2d_config(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStress,
        0.01,
        contact_config(None),
        nonlinear(0.25),
    );
    let result_2d =
        NonlinearStaticAnalysis::solve(&mesh_2d, &cfg_2d).expect("plane-stress contact failed");
    assert_finite_contact_result(&result_2d, mesh_2d.nodes.len());
    assert_eq!(result_2d.contact.as_ref().unwrap().n_active_contacts, 2);
    assert!(result_2d.contact.as_ref().unwrap().max_penetration > 0.0);

    let mesh_3d = stacked_hex_3d();
    let cfg_3d = compression_3d_config();
    let result_3d = NonlinearStaticAnalysis::solve(&mesh_3d, &cfg_3d).expect("3D contact failed");
    assert_finite_contact_result(&result_3d, mesh_3d.nodes.len());
    let summary = result_3d.contact.as_ref().unwrap();
    assert_eq!(summary.n_active_contacts, 4);
    assert!(summary.max_penetration > 0.0);
    let pressure = result_3d.nodal_contact_pressure.as_ref().unwrap();
    assert!(pressure.iter().all(|value| *value >= 0.0));
    for &value in pressure.iter().take(12).skip(8) {
        assert!(value > 0.0);
    }
    for &value in pressure.iter().take(8) {
        assert_abs_diff_eq!(value, 0.0, epsilon = 0.0);
    }
}

#[test]
fn contact_opens_without_tensile_penalty_and_recloses_deterministically() {
    let mesh = stacked_quad_2d(0.0);
    let compression = compression_2d_config(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        0.01,
        contact_config(Some(PENALTY)),
        nonlinear(0.25),
    );
    let opening = compression_2d_config(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        -0.01,
        contact_config(Some(PENALTY)),
        nonlinear(0.25),
    );

    let first = NonlinearStaticAnalysis::solve(&mesh, &compression).unwrap();
    assert_eq!(first.contact.as_ref().unwrap().n_active_contacts, 2);
    assert!(first.contact.as_ref().unwrap().max_penetration > 0.0);
    assert!(
        first
            .nodal_contact_pressure
            .as_ref()
            .unwrap()
            .iter()
            .any(|&value| value > 0.0)
    );

    let opened = NonlinearStaticAnalysis::solve(&mesh, &opening).unwrap();
    let opened_contact = opened.contact.as_ref().unwrap();
    assert_eq!(opened_contact.n_active_contacts, 0);
    assert_abs_diff_eq!(opened_contact.max_penetration, 0.0, epsilon = 0.0);
    assert!(
        opened_contact
            .load_steps
            .iter()
            .all(|step| step.n_active_contacts == 0 && step.max_penetration == 0.0)
    );
    assert!(
        opened
            .nodal_contact_pressure
            .as_ref()
            .unwrap()
            .iter()
            .all(|&value| value == 0.0)
    );

    // Re-closing produces the same deterministic state as the first solve;
    // contact stores no history between separate solves.
    let reclosed = NonlinearStaticAnalysis::solve(&mesh, &compression).unwrap();
    assert_eq!(reclosed.contact, first.contact);
    assert_eq!(reclosed.load_steps, first.load_steps);
    for (a, b) in reclosed.u_full.iter().zip(&first.u_full) {
        assert_abs_diff_eq!(*a, *b, epsilon = 1e-14);
    }
    let p1 = first.nodal_contact_pressure.as_ref().unwrap();
    let p2 = reclosed.nodal_contact_pressure.as_ref().unwrap();
    for (a, b) in p1.iter().zip(p2) {
        assert_abs_diff_eq!(*a, *b, epsilon = 1e-12);
    }
}

#[test]
fn contact_gap_closes_and_reopens_across_active_set_iterations() {
    // Reference gap (inside the broad-phase search margin) is open initially
    // and closes as the load path advances.
    let mesh = stacked_quad_2d(0.0005);
    let cfg = compression_2d_config(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        0.02,
        contact_config(Some(PENALTY)),
        nonlinear(0.01),
    );
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap();
    let summary = result.contact.as_ref().unwrap();
    assert_eq!(summary.n_active_contacts, 2);
    assert!(summary.max_penetration > 0.0);
    assert!(
        summary
            .load_steps
            .iter()
            .any(|step| step.n_active_contacts == 0 && step.max_penetration == 0.0),
        "load path should include an open contact step"
    );
    assert!(
        summary
            .load_steps
            .iter()
            .any(|step| step.n_active_contacts == 2 && step.max_penetration > 0.0),
        "load path should include an active contact step"
    );
    // Last step is closed.
    assert_eq!(summary.load_steps.last().unwrap().n_active_contacts, 2);
    // Every active-step pressure is compressive only.
    let pressure = result.nodal_contact_pressure.as_ref().unwrap();
    assert!(pressure.iter().all(|&value| value >= 0.0));
}

#[test]
fn j2_contact_converges_with_plastic_state_and_contact_summary() {
    let mesh = stacked_quad_2d(0.0);
    let cfg = compression_2d_config(
        MaterialModel::J2Plasticity,
        ElasticityKind::PlaneStrain,
        0.02,
        contact_config(Some(PENALTY)),
        nonlinear(0.25),
    );
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("J2 contact solve failed");
    assert_finite_contact_result(&result, mesh.nodes.len());
    let summary = result.contact.as_ref().unwrap();
    assert_eq!(summary.n_active_contacts, 2);
    assert!(summary.max_penetration > 0.0);
    let peeq = result
        .nodal_equivalent_plastic_strain
        .as_ref()
        .expect("J2 contact result must report PEEQ");
    assert_eq!(peeq.len(), mesh.nodes.len());
    assert!(
        peeq.iter().any(|&value| value > 0.0),
        "compression fixture should yield plastic strain"
    );
    let model = contact_model_for(
        &mesh,
        ElasticityKind::PlaneStrain,
        MaterialModel::J2Plasticity,
    );
    let diagnostics = model.evaluate(&result.u_full).unwrap().diagnostics;
    assert_eq!(diagnostics.n_active_contacts, summary.n_active_contacts);
    assert_abs_diff_eq!(
        diagnostics.max_penetration,
        summary.max_penetration,
        epsilon = 1e-12
    );
}

#[test]
fn contact_failure_reports_structured_diagnostics_after_cutbacks() {
    let mesh = stacked_quad_2d(0.0005);
    let cfg = compression_2d_config(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        0.02,
        contact_config(Some(PENALTY)),
        Some(NonlinearConfig {
            initial_increment: 0.01,
            min_increment: 0.002,
            max_increment: 0.01,
            max_iterations: 1,
            // A stable active set can converge in one Newton update; a set
            // change must still force another iteration/cutback.
            displacement_tolerance: 1.0,
            ..NonlinearConfig::default()
        }),
    );
    let err = NonlinearStaticAnalysis::solve(&mesh, &cfg)
        .expect_err("one-iteration active-set changes must fail below min increment");
    match err {
        FemError::NonlinearSolveFailed {
            load_factor,
            iterations,
            cutbacks,
            relative_residual,
            reason,
        } => {
            assert!(load_factor.is_finite());
            assert!(load_factor > 0.0 && load_factor <= 1.0);
            assert!(iterations > 0);
            assert!(cutbacks > 0);
            assert!(relative_residual.is_finite());
            assert!(
                reason.contains("contact active set"),
                "expected contact active-set reason, got: {reason}"
            );
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
}

#[test]
fn linear_elastic_contact_accepts_nonlinear_solver_block_in_validation() {
    let mesh = stacked_quad_2d(0.0);
    let cfg = compression_2d_config(
        MaterialModel::LinearElastic,
        ElasticityKind::PlaneStrain,
        0.01,
        contact_config(Some(PENALTY)),
        nonlinear(0.25),
    );
    let issues = validate(&mesh, &cfg);
    assert!(
        issues.is_empty(),
        "unexpected validation issues: {issues:#?}"
    );
}

#[test]
fn contact_solver_is_deterministic_across_repeated_runs() {
    let mesh = stacked_quad_2d(0.0005);
    let cfg = compression_2d_config(
        MaterialModel::J2Plasticity,
        ElasticityKind::PlaneStrain,
        0.03,
        contact_config(Some(PENALTY)),
        nonlinear(0.1),
    );
    let first = NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap();
    let second = NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap();
    assert_eq!(first.n_newton_iterations, second.n_newton_iterations);
    assert_eq!(first.n_cutbacks, second.n_cutbacks);
    assert_eq!(first.load_steps, second.load_steps);
    assert_eq!(first.contact, second.contact);
    for (a, b) in first.u_full.iter().zip(&second.u_full) {
        assert_abs_diff_eq!(*a, *b, epsilon = 1e-14);
    }
    for (a, b) in first.reaction_forces.iter().zip(&second.reaction_forces) {
        assert_abs_diff_eq!(*a, *b, epsilon = 1e-12);
    }
    for (a, b) in first
        .nodal_contact_pressure
        .as_ref()
        .unwrap()
        .iter()
        .zip(second.nodal_contact_pressure.as_ref().unwrap())
    {
        assert_abs_diff_eq!(*a, *b, epsilon = 1e-12);
    }
}

#[test]
fn j2_contact_cutback_rolls_back_plastic_state_and_converges() {
    let mesh = stacked_quad_2d(0.0);
    let cutback_cfg = compression_2d_config(
        MaterialModel::J2Plasticity,
        ElasticityKind::PlaneStrain,
        0.05,
        contact_config(Some(PENALTY)),
        Some(NonlinearConfig {
            initial_increment: 0.8,
            min_increment: 0.05,
            max_increment: 1.0,
            max_iterations: 5,
            ..NonlinearConfig::default()
        }),
    );
    let reference_cfg = compression_2d_config(
        MaterialModel::J2Plasticity,
        ElasticityKind::PlaneStrain,
        0.05,
        contact_config(Some(PENALTY)),
        Some(NonlinearConfig {
            initial_increment: 0.8,
            min_increment: 0.05,
            max_increment: 1.0,
            max_iterations: 25,
            ..NonlinearConfig::default()
        }),
    );

    let result = NonlinearStaticAnalysis::solve(&mesh, &cutback_cfg)
        .expect("J2 contact cutback solve must recover");
    assert!(
        result.n_cutbacks > 0,
        "fixture must exercise at least one cutback"
    );
    assert_eq!(result.load_steps.first().unwrap().load_factor, 0.8);
    assert!(
        result.load_steps.len() > 2,
        "cutback path should advance with reduced increments"
    );
    assert_finite_contact_result(&result, mesh.nodes.len());
    let summary = result.contact.as_ref().unwrap();
    assert_eq!(summary.n_active_contacts, 2);
    assert!(summary.max_penetration > 0.0);
    let peeq = result
        .nodal_equivalent_plastic_strain
        .as_ref()
        .expect("J2 cutback result must report PEEQ");
    assert!(peeq.iter().any(|&value| value > 0.0));

    // The failed large step must not leak plastic state: the recovered final
    // state must be close to the same proportional load path solved without
    // cutbacks (only load-discretization difference remains).
    let reference = NonlinearStaticAnalysis::solve(&mesh, &reference_cfg).unwrap();
    let ref_peeq = reference.nodal_equivalent_plastic_strain.as_ref().unwrap();
    let max_du = result
        .u_full
        .iter()
        .zip(&reference.u_full)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    let max_dp = peeq
        .iter()
        .zip(ref_peeq)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_du < 1.0e-5,
        "cutback displacement differs from reference by {max_du:e}"
    );
    assert!(
        max_dp < 5.0e-4,
        "cutback PEEQ differs from reference by {max_dp:e} (possible leaked trial state)"
    );

    // Repeating the cutback solve is deterministic.
    let repeated = NonlinearStaticAnalysis::solve(&mesh, &cutback_cfg).unwrap();
    assert_eq!(repeated.n_cutbacks, result.n_cutbacks);
    assert_eq!(repeated.load_steps, result.load_steps);
    assert_eq!(repeated.contact, result.contact);
    for (a, b) in repeated.u_full.iter().zip(&result.u_full) {
        assert_abs_diff_eq!(*a, *b, epsilon = 1e-14);
    }
}
