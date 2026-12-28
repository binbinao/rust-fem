//! Contract and patch tests for Phase 4C active normal penalty contact:
//! NTS kinematics, compressive-only penalty forces, symmetric PSD tangent,
//! explicit/automatic penalty resolution, and small-strain material coupling.

use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::{DMatrix, DVector};

use rust_fem::contact::{
    ContactMaterial, PenaltyContactModel, assemble_penalty_contact,
    evaluate_small_strain_with_contact, resolve_penalty_contact_pairs,
};
use rust_fem::dof::DofMap;
use rust_fem::error::FemError;
use rust_fem::io::{ContactConfig, ContactPairConfig};
use rust_fem::material::{
    ElasticityKind, J2Plasticity, J2State, LinearElastic, NeoHookean, ResolvedMaterial,
};
use rust_fem::mesh::{Cell, CellType, Mesh, PhysicalGroup};
use rust_fem::workspace::FemWorkspace;

/// Two stacked 2D Quad4 blocks with distinct interface nodes. The master top
/// edge has outward normal +y and the slave bottom edge is coincident with it.
fn stacked_quad_2d() -> Mesh {
    Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0], // 0
            [1.0, 0.0, 0.0], // 1
            [1.0, 1.0, 0.0], // 2 master top right
            [0.0, 1.0, 0.0], // 3 master top left
            [0.0, 1.0, 0.0], // 4 slave bottom left
            [1.0, 1.0, 0.0], // 5 slave bottom right
            [1.0, 2.0, 0.0], // 6
            [0.0, 2.0, 0.0], // 7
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
/// Quad4 face has outward normal +z and the slave bottom Quad4 face is
/// coincident with it.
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

fn linear_material(kind: ElasticityKind, e: f64) -> ContactMaterial {
    ContactMaterial::LinearElastic(LinearElastic::new(e, 0.3, kind).unwrap())
}

fn j2_material(kind: ElasticityKind, e: f64) -> ContactMaterial {
    ContactMaterial::J2Plasticity(J2Plasticity::new(e, 0.3, kind, 2.0, 10.0).unwrap())
}

fn assert_symmetric_psd(matrix: &DMatrix<f64>, tolerance: f64) {
    let n = matrix.nrows();
    assert_eq!(n, matrix.ncols());
    for i in 0..n {
        for j in 0..n {
            assert_abs_diff_eq!(matrix[(i, j)], matrix[(j, i)], epsilon = tolerance);
        }
    }
    let eigenvalues = matrix.clone().symmetric_eigen().eigenvalues;
    let scale = eigenvalues
        .iter()
        .map(|value| value.abs())
        .fold(0.0_f64, f64::max)
        .max(1.0);
    assert!(
        eigenvalues.iter().all(|&value| value >= -tolerance * scale),
        "expected positive semidefinite tangent, got eigenvalues {eigenvalues:?}"
    );
}

fn assert_force_equilibrium(residual: &[f64], dim: usize, tolerance: f64) {
    let n_nodes = residual.len() / dim;
    for component in 0..dim {
        let sum: f64 = (0..n_nodes)
            .map(|node| residual[node * dim + component])
            .sum();
        assert_abs_diff_eq!(sum, 0.0, epsilon = tolerance);
    }
}

#[test]
fn resolves_explicit_and_automatic_penalty_for_linear_and_j2() {
    let mesh_2d = stacked_quad_2d();
    for material in [
        linear_material(ElasticityKind::PlaneStrain, 1000.0),
        j2_material(ElasticityKind::PlaneStrain, 1000.0),
    ] {
        let explicit_cfg = contact_config(Some(500.0));
        let pairs = resolve_penalty_contact_pairs(&mesh_2d, &explicit_cfg, &material).unwrap();
        assert_eq!(pairs.len(), 1);
        assert_relative_eq!(pairs[0].penalty_stiffness, 500.0, max_relative = 1e-12);
        assert_eq!(pairs[0].geometry.master_facets.len(), 1);
        assert_eq!(pairs[0].geometry.slave_nodes, vec![4, 5]);

        let auto_cfg = contact_config(None);
        let pairs = resolve_penalty_contact_pairs(&mesh_2d, &auto_cfg, &material).unwrap();
        // E_ref = E, h_ref = 1 => k_n = 10 * E / h = 10000.
        assert_relative_eq!(pairs[0].penalty_stiffness, 10_000.0, max_relative = 1e-12);

        let model = PenaltyContactModel::from_config(&mesh_2d, &auto_cfg, &material).unwrap();
        assert_eq!(model.n_contact_pairs(), 1);
        assert_eq!(model.constraints().len(), 2);
        assert_eq!(model.constraints()[0].slave_node, 4);
        assert_eq!(model.constraints()[1].slave_node, 5);
        for constraint in model.constraints() {
            assert_abs_diff_eq!(constraint.reference_gap, 0.0, epsilon = 1e-12);
        }
    }

    let mesh_3d = stacked_hex_3d();
    for material in [
        linear_material(ElasticityKind::ThreeDimensional, 1200.0),
        j2_material(ElasticityKind::ThreeDimensional, 1200.0),
    ] {
        let model =
            PenaltyContactModel::from_config(&mesh_3d, &contact_config(None), &material).unwrap();
        assert_eq!(model.constraints().len(), 4);
        let pairs =
            resolve_penalty_contact_pairs(&mesh_3d, &contact_config(None), &material).unwrap();
        assert_relative_eq!(pairs[0].penalty_stiffness, 12_000.0, max_relative = 1e-12);
    }

    // Explicit invalid penalty values are rejected by the shared resolver.
    let bad_cfg = contact_config(Some(-1.0));
    assert!(
        resolve_penalty_contact_pairs(
            &mesh_2d,
            &bad_cfg,
            &linear_material(ElasticityKind::PlaneStrain, 1000.0),
        )
        .is_err()
    );

    // NeoHookean is not a supported contact material.
    let neo = NeoHookean::new(1000.0, 0.3, ElasticityKind::PlaneStrain).unwrap();
    assert!(ContactMaterial::from_resolved(ResolvedMaterial::NeoHookean(neo)).is_err());
}

#[test]
fn two_d_separated_zero_and_penetration_matches_penalty_force_and_tangent() {
    let mesh = stacked_quad_2d();
    let material = linear_material(ElasticityKind::PlaneStrain, 1000.0);
    let k_n = 1000.0;
    let model =
        PenaltyContactModel::from_config(&mesh, &contact_config(Some(k_n)), &material).unwrap();

    // Opening the gap moves the slave block upward; no contact contribution.
    let mut u_open = vec![0.0_f64; mesh.nodes.len() * 2];
    for node in 4..8 {
        u_open[node * 2 + 1] = 0.05;
    }
    let opened = model.evaluate(&u_open).unwrap();
    assert_eq!(opened.diagnostics.n_active_contacts, 0);
    assert_abs_diff_eq!(opened.diagnostics.max_penetration, 0.0, epsilon = 0.0);
    assert_eq!(opened.diagnostics.nodal_contact_pressure.len(), 8);
    assert!(
        opened
            .diagnostics
            .nodal_contact_pressure
            .iter()
            .all(|&pressure| pressure == 0.0)
    );
    assert!(opened.residual.iter().all(|&value| value == 0.0));
    assert!(opened.tangent.iter().all(|&value| value == 0.0));

    // Penetration: slave interface nodes move down by delta.
    let delta = 0.02_f64;
    let pressure = k_n * delta;
    let mut u_closed = vec![0.0_f64; mesh.nodes.len() * 2];
    for node in 4..8 {
        u_closed[node * 2 + 1] = -delta;
    }
    let closed = model.evaluate(&u_closed).unwrap();
    assert_eq!(closed.diagnostics.n_contact_points, 2);
    assert_eq!(closed.diagnostics.n_active_contacts, 2);
    assert_relative_eq!(
        closed.diagnostics.max_penetration,
        delta,
        max_relative = 1e-12
    );
    for contact in &closed.diagnostics.contacts {
        assert!(contact.active);
        assert_abs_diff_eq!(contact.gap, -delta, epsilon = 1e-12);
        assert_relative_eq!(contact.penetration, delta, max_relative = 1e-12);
        assert_relative_eq!(contact.pressure, pressure, max_relative = 1e-12);
        assert_eq!(contact.normal, [0.0, 1.0, 0.0]);
    }

    // Slave residual is -pressure * n; master residual is +pressure * N_a * n.
    for slave in [4usize, 5] {
        assert_abs_diff_eq!(closed.residual[slave * 2], 0.0, epsilon = 1e-12);
        assert_abs_diff_eq!(closed.residual[slave * 2 + 1], -pressure, epsilon = 1e-10);
        assert_abs_diff_eq!(
            closed.diagnostics.nodal_contact_pressure[slave],
            pressure,
            epsilon = 1e-10
        );
    }
    // Slave 4 (x=0) projects to master node 3; slave 5 (x=1) to master node 2.
    for master in [2usize, 3] {
        assert_abs_diff_eq!(closed.residual[master * 2], 0.0, epsilon = 1e-12);
        assert_abs_diff_eq!(closed.residual[master * 2 + 1], pressure, epsilon = 1e-10);
    }
    assert_force_equilibrium(&closed.residual, 2, 1e-9);

    assert_eq!(closed.tangent.nrows(), 16);
    assert_symmetric_psd(&closed.tangent, 1e-9);
    for slave in [4usize, 5] {
        assert_relative_eq!(
            closed.tangent[(slave * 2 + 1, slave * 2 + 1)],
            k_n,
            max_relative = 1e-12
        );
    }
    assert_relative_eq!(
        closed.tangent[(4 * 2 + 1, 3 * 2 + 1)],
        -k_n,
        max_relative = 1e-12
    );
    assert_relative_eq!(
        closed.tangent[(5 * 2 + 1, 2 * 2 + 1)],
        -k_n,
        max_relative = 1e-12
    );

    // No contact history: reloading from the open state re-engages contact.
    let reopened = model.evaluate(&u_open).unwrap();
    assert_eq!(reopened.diagnostics.n_active_contacts, 0);
    assert!(reopened.residual.iter().all(|&value| value == 0.0));
    assert!(reopened.tangent.iter().all(|&value| value == 0.0));

    // Free-DOF projection keeps the free residual/tangent consistent.
    let mut dof_map = DofMap::new(mesh.nodes.len(), 2);
    for comp in 0..2 {
        dof_map.add_dirichlet(0, comp, 0.0).unwrap();
        dof_map.add_dirichlet(1, comp, 0.0).unwrap();
    }
    dof_map.finalize();
    let free_residual = closed.free_residual(&dof_map).unwrap();
    let free_tangent = closed.free_tangent(&dof_map).unwrap();
    assert_eq!(free_residual.len(), dof_map.n_free);
    assert_eq!(free_tangent.nrows(), dof_map.n_free);
    for (global, free) in dof_map.free_index.iter().enumerate() {
        if let Some(index) = free {
            assert_abs_diff_eq!(
                free_residual[*index],
                closed.residual[global],
                epsilon = 1e-12
            );
        }
    }
    assert_symmetric_psd(&free_tangent, 1e-9);
    let residual_sum: f64 = free_residual.iter().sum::<f64>()
        + dof_map
            .free_index
            .iter()
            .enumerate()
            .filter_map(|(global, free)| free.is_none().then_some(closed.residual[global]))
            .sum::<f64>();
    assert_abs_diff_eq!(residual_sum, 0.0, epsilon = 1e-9);
}

#[test]
fn three_d_penetration_and_tangent_are_compressive_symmetric_psd() {
    let mesh = stacked_hex_3d();
    let material = j2_material(ElasticityKind::ThreeDimensional, 2000.0);
    let k_n = 500.0;
    let model =
        PenaltyContactModel::from_config(&mesh, &contact_config(Some(k_n)), &material).unwrap();

    let mut u_open = vec![0.0_f64; mesh.nodes.len() * 3];
    for node in 8..16 {
        u_open[node * 3 + 2] = 0.03;
    }
    let opened = model.evaluate(&u_open).unwrap();
    assert_eq!(opened.diagnostics.n_active_contacts, 0);
    assert!(opened.residual.iter().all(|&value| value == 0.0));
    assert!(opened.tangent.iter().all(|&value| value == 0.0));

    let delta = 0.01_f64;
    let pressure = k_n * delta;
    let mut u_closed = vec![0.0_f64; mesh.nodes.len() * 3];
    for node in 8..16 {
        u_closed[node * 3 + 2] = -delta;
    }
    let closed = model.evaluate(&u_closed).unwrap();
    assert_eq!(closed.diagnostics.n_contact_points, 4);
    assert_eq!(closed.diagnostics.n_active_contacts, 4);
    assert_relative_eq!(
        closed.diagnostics.max_penetration,
        delta,
        max_relative = 1e-12
    );
    for contact in &closed.diagnostics.contacts {
        assert!(contact.active);
        assert_eq!(contact.normal, [0.0, 0.0, 1.0]);
        assert_relative_eq!(contact.pressure, pressure, max_relative = 1e-12);
    }
    for (slave, master) in [(8usize, 4usize), (9, 5), (10, 6), (11, 7)] {
        assert_relative_eq!(closed.residual[slave * 3 + 2], -pressure, epsilon = 1e-10);
        assert_relative_eq!(closed.residual[master * 3 + 2], pressure, epsilon = 1e-10);
        assert_relative_eq!(
            closed.diagnostics.nodal_contact_pressure[slave],
            pressure,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            closed.tangent[(slave * 3 + 2, slave * 3 + 2)],
            k_n,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            closed.tangent[(slave * 3 + 2, master * 3 + 2)],
            -k_n,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            closed.tangent[(master * 3 + 2, master * 3 + 2)],
            k_n,
            max_relative = 1e-12
        );
    }
    assert_force_equilibrium(&closed.residual, 3, 1e-9);
    assert_symmetric_psd(&closed.tangent, 1e-9);
}

fn assert_combined_evaluation_consistent(
    mesh: &Mesh,
    material: &ContactMaterial,
    model: &PenaltyContactModel,
    u: &[f64],
) {
    let workspace = FemWorkspace::new(mesh).unwrap();
    let committed = match material {
        ContactMaterial::J2Plasticity(_) => vec![J2State::default(); workspace.n_gp()],
        ContactMaterial::LinearElastic(_) => Vec::new(),
    };
    let evaluation =
        evaluate_small_strain_with_contact(mesh, material, model, u, &committed).unwrap();
    let dim = mesh.dim;
    let n_total = u.len();

    assert!(
        evaluation.contact.diagnostics.n_active_contacts > 0,
        "test field must keep contact active"
    );
    assert_force_equilibrium(&evaluation.residual, dim, 1e-7);
    assert_symmetric_psd(&evaluation.tangent, 1e-8);

    // Combined residual/tangent are the additive material + contact contributions.
    let material_residual: Vec<f64> = evaluation
        .residual
        .iter()
        .zip(&evaluation.contact.residual)
        .map(|(total, contact)| total - contact)
        .collect();
    assert_force_equilibrium(&material_residual, dim, 1e-7);
    for (total, contact) in evaluation.residual.iter().zip(&evaluation.contact.residual) {
        assert!(total.is_finite());
        assert!(contact.is_finite());
    }
    let material_tangent = &evaluation.tangent - &evaluation.contact.tangent;
    assert_symmetric_psd(&material_tangent, 1e-8);
    assert!(
        evaluation
            .contact
            .tangent
            .iter()
            .any(|&value| value.abs() > 1e-12),
        "contact tangent must be active"
    );

    if matches!(material, ContactMaterial::J2Plasticity(_)) {
        assert_eq!(evaluation.trial_j2_states.len(), workspace.n_gp());
        assert!(
            evaluation
                .trial_j2_states
                .iter()
                .any(|state| state.equivalent_plastic_strain > 0.0),
            "test field must produce J2 plastic flow"
        );
    } else {
        assert!(evaluation.trial_j2_states.is_empty());
    }

    // Consistent tangent check against central finite differences of the total
    // residual (material + active contact) at fixed committed J2 state.
    let direction: Vec<f64> = (0..n_total)
        .map(|index| ((index as f64) * 0.37 + 0.5).sin())
        .collect();
    let eps = 1e-7_f64;
    let u_plus: Vec<f64> = u
        .iter()
        .zip(&direction)
        .map(|(value, d)| value + eps * d)
        .collect();
    let u_minus: Vec<f64> = u
        .iter()
        .zip(&direction)
        .map(|(value, d)| value - eps * d)
        .collect();
    let plus =
        evaluate_small_strain_with_contact(mesh, material, model, &u_plus, &committed).unwrap();
    let minus =
        evaluate_small_strain_with_contact(mesh, material, model, &u_minus, &committed).unwrap();
    assert_eq!(
        plus.contact.diagnostics.n_active_contacts,
        evaluation.contact.diagnostics.n_active_contacts,
        "finite-difference perturbation must not change the active set"
    );
    let numerical: DVector<f64> = DVector::from_iterator(
        n_total,
        (0..n_total).map(|index| (plus.residual[index] - minus.residual[index]) / (2.0 * eps)),
    );
    let analytic = &evaluation.tangent * DVector::from_column_slice(&direction);
    let difference = (&numerical - &analytic).norm();
    let scale = analytic.norm().max(1.0);
    assert!(
        difference / scale < 1e-5,
        "consistent tangent mismatch: relative error {:.3e} (difference {:.3e}, scale {:.3e})",
        difference / scale,
        difference,
        scale
    );
}

#[test]
fn two_d_linear_elastic_and_j2_contact_evaluations_are_consistent() {
    let mesh = stacked_quad_2d();
    for material in [
        linear_material(ElasticityKind::PlaneStrain, 1000.0),
        j2_material(ElasticityKind::PlaneStrain, 1000.0),
    ] {
        let model =
            PenaltyContactModel::from_config(&mesh, &contact_config(Some(800.0)), &material)
                .unwrap();
        let mut u = vec![0.0_f64; mesh.nodes.len() * 2];
        for (node, point) in mesh.nodes.iter().enumerate() {
            let slave = node >= 4;
            let (x, y) = (point[0], point[1]);
            if slave {
                u[node * 2] = 0.008 * x + 0.006 * (y - 1.0);
                u[node * 2 + 1] = -0.012 * (y - 1.0) - 0.03 + 0.004 * x;
            } else {
                u[node * 2] = 0.008 * x + 0.006 * y;
                u[node * 2 + 1] = -0.012 * y + 0.004 * x;
            }
        }
        assert_combined_evaluation_consistent(&mesh, &material, &model, &u);
    }
}

#[test]
fn three_d_linear_elastic_and_j2_contact_evaluations_are_consistent() {
    let mesh = stacked_hex_3d();
    for material in [
        linear_material(ElasticityKind::ThreeDimensional, 1200.0),
        j2_material(ElasticityKind::ThreeDimensional, 1200.0),
    ] {
        let model =
            PenaltyContactModel::from_config(&mesh, &contact_config(Some(600.0)), &material)
                .unwrap();
        let mut u = vec![0.0_f64; mesh.nodes.len() * 3];
        for (node, point) in mesh.nodes.iter().enumerate() {
            let slave = node >= 8;
            let (x, y, z) = (point[0], point[1], point[2]);
            let local_z = if slave { z - 1.0 } else { z };
            u[node * 3] = 0.006 * x + 0.004 * y + 0.002 * local_z;
            u[node * 3 + 1] = -0.005 * y + 0.003 * x;
            u[node * 3 + 2] = -0.01 * local_z + 0.002 * x + if slave { -0.02 } else { 0.0 };
        }
        assert_combined_evaluation_consistent(&mesh, &material, &model, &u);
    }
}

#[test]
fn combined_evaluation_rejects_inverted_element_without_masking_jacobian() {
    let mut mesh = stacked_quad_2d();
    // Reverse the slave Quad4 orientation to produce det(J) < 0.
    mesh.cells[1].nodes = vec![4, 7, 6, 5];
    let material = linear_material(ElasticityKind::PlaneStrain, 1000.0);
    let model =
        PenaltyContactModel::from_config(&mesh, &contact_config(Some(1000.0)), &material).unwrap();
    let u = vec![0.0_f64; mesh.nodes.len() * 2];
    let err = evaluate_small_strain_with_contact(&mesh, &material, &model, &u, &[])
        .expect_err("inverted element must fail with NegativeJacobian");
    assert!(
        matches!(err, FemError::NegativeJacobian { .. }),
        "expected NegativeJacobian, got {err:?}"
    );
}

fn assert_sparse_contact_matches_dense(
    model: &PenaltyContactModel,
    u_active: &[f64],
    u_open: &[f64],
) {
    let dense = model.evaluate(u_active).unwrap();
    let sparse = model.evaluate_sparse(u_active, true).unwrap();
    let residual_only = model.evaluate_sparse(u_active, false).unwrap();

    assert_eq!(sparse.residual, dense.residual);
    assert_eq!(sparse.diagnostics, dense.diagnostics);
    assert_eq!(residual_only.residual, dense.residual);
    assert_eq!(residual_only.diagnostics, dense.diagnostics);
    assert!(
        residual_only.tangent_entries.is_empty(),
        "residual-only evaluation must not construct any tangent entries"
    );
    assert!(
        !sparse.tangent_entries.is_empty(),
        "active compression must produce tangent entries"
    );

    let n_total = dense.residual.len();
    let mut reconstructed: DMatrix<f64> = DMatrix::zeros(n_total, n_total);
    for entry in &sparse.tangent_entries {
        assert!(entry.row >= entry.col, "entries must be lower-triangle");
        assert!(entry.row < n_total && entry.col < n_total);
        assert!(entry.value.is_finite());
        reconstructed[(entry.row, entry.col)] += entry.value;
        if entry.row != entry.col {
            reconstructed[(entry.col, entry.row)] += entry.value;
        }
    }
    for row in 0..n_total {
        for col in 0..n_total {
            assert_abs_diff_eq!(
                reconstructed[(row, col)],
                dense.tangent[(row, col)],
                epsilon = 1e-12
            );
        }
    }

    let opened_dense = model.evaluate(u_open).unwrap();
    let opened_sparse = model.evaluate_sparse(u_open, true).unwrap();
    let opened_residual_only = model.evaluate_sparse(u_open, false).unwrap();
    assert_eq!(opened_dense.diagnostics.n_active_contacts, 0);
    assert_eq!(opened_sparse.residual, opened_dense.residual);
    assert_eq!(opened_sparse.diagnostics, opened_dense.diagnostics);
    assert_eq!(opened_residual_only.residual, opened_dense.residual);
    assert!(opened_sparse.tangent_entries.is_empty());
    assert!(opened_residual_only.tangent_entries.is_empty());
    assert!(opened_dense.tangent.iter().all(|&value| value == 0.0));
}

#[test]
fn sparse_contact_evaluation_matches_dense_and_skips_tangent_on_residual_only() {
    let mesh_2d = stacked_quad_2d();
    let material_2d = linear_material(ElasticityKind::PlaneStrain, 1000.0);
    let model_2d =
        PenaltyContactModel::from_config(&mesh_2d, &contact_config(Some(800.0)), &material_2d)
            .unwrap();
    let mut u_active_2d = vec![0.0_f64; mesh_2d.nodes.len() * 2];
    for node in 0..mesh_2d.nodes.len() {
        u_active_2d[node * 2] = 0.006 * node as f64;
        u_active_2d[node * 2 + 1] = if node >= 4 { -0.035 } else { 0.004 };
    }
    let mut u_open_2d = vec![0.0_f64; mesh_2d.nodes.len() * 2];
    for node in 4..8 {
        u_open_2d[node * 2 + 1] = 0.02;
    }
    assert_sparse_contact_matches_dense(&model_2d, &u_active_2d, &u_open_2d);

    let mesh_3d = stacked_hex_3d();
    let material_3d = j2_material(ElasticityKind::ThreeDimensional, 1200.0);
    let model_3d =
        PenaltyContactModel::from_config(&mesh_3d, &contact_config(Some(600.0)), &material_3d)
            .unwrap();
    let mut u_active_3d = vec![0.0_f64; mesh_3d.nodes.len() * 3];
    for node in 0..mesh_3d.nodes.len() {
        u_active_3d[node * 3] = 0.004 * node as f64;
        u_active_3d[node * 3 + 1] = 0.003 * (node % 4) as f64;
        u_active_3d[node * 3 + 2] = if node >= 8 { -0.03 } else { 0.003 };
    }
    let mut u_open_3d = vec![0.0_f64; mesh_3d.nodes.len() * 3];
    for node in 8..16 {
        u_open_3d[node * 3 + 2] = 0.02;
    }
    assert_sparse_contact_matches_dense(&model_3d, &u_active_3d, &u_open_3d);
}

#[test]
fn standalone_assembled_contact_matches_model_evaluate() {
    let mesh = stacked_quad_2d();
    let material = linear_material(ElasticityKind::PlaneStrain, 1000.0);
    let pairs =
        resolve_penalty_contact_pairs(&mesh, &contact_config(Some(700.0)), &material).unwrap();
    let model = PenaltyContactModel::new(&mesh, &pairs).unwrap();
    let mut u = vec![0.0_f64; mesh.nodes.len() * 2];
    for node in 4..8 {
        u[node * 2 + 1] = -0.01;
    }
    let from_model = model.evaluate(&u).unwrap();
    let assembled = assemble_penalty_contact(&mesh, &pairs, &u).unwrap();
    assert_eq!(
        assemble_penalty_contact(&mesh, &pairs, &u).unwrap(),
        assembled
    );
    assert_eq!(from_model.residual.len(), assembled.residual.len());
    for (a, b) in from_model.residual.iter().zip(&assembled.residual) {
        assert_abs_diff_eq!(a, b, epsilon = 1e-12);
    }
    for (a, b) in from_model.tangent.iter().zip(assembled.tangent.iter()) {
        assert_abs_diff_eq!(a, b, epsilon = 1e-12);
    }
    assert_eq!(
        from_model.diagnostics.n_active_contacts,
        assembled.diagnostics.n_active_contacts
    );
}
