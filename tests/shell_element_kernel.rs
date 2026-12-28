//! Element-level verification of the linear Quad4 MITC4 Reissner–Mindlin
//! flat-facet shell kernel: local frames, planarity/degeneracy errors, rigid
//! body modes, membrane and bending patch tests, symmetry/SPD, drilling
//! stabilization non-pollution, and uniform pressure equilibrium.

use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::{DMatrix, DVector, Matrix3, Rotation3, Vector3};
use rust_fem::element::shell_quad4::{
    SHELL_DOF_PER_NODE, SHELL_DRILLING_STABILIZATION, SHELL_ELEMENT_DOFS,
    SHELL_IN_PLANE_GAUSS_POINTS, SHELL_SHEAR_CORRECTION, ShellQuad4,
};
use rust_fem::error::FemError;
use rust_fem::material::{ElasticityKind, LinearElastic};

const YOUNGS: f64 = 210_000.0;
const POISSON: f64 = 0.3;
const THICKNESS: f64 = 0.05;

fn shell_material() -> LinearElastic {
    LinearElastic::new(YOUNGS, POISSON, ElasticityKind::Shell).unwrap()
}

fn shear_modulus() -> f64 {
    YOUNGS / (2.0 * (1.0 + POISSON))
}

/// Independent plane-stress isotropic elasticity matrix.
fn plane_stress_matrix() -> [[f64; 3]; 3] {
    let c = YOUNGS / (1.0 - POISSON * POISSON);
    let g = shear_modulus();
    [[c, c * POISSON, 0.0], [c * POISSON, c, 0.0], [0.0, 0.0, g]]
}

fn mat_vec3(d: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        d[0][0] * v[0] + d[0][1] * v[1] + d[0][2] * v[2],
        d[1][0] * v[0] + d[1][1] * v[1] + d[1][2] * v[2],
        d[2][0] * v[0] + d[2][1] * v[1] + d[2][2] * v[2],
    ]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn base_local_quad(width: f64, height: f64) -> [[f64; 2]; 4] {
    let (hw, hh) = (0.5 * width, 0.5 * height);
    [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]]
}

fn tilted_rotation() -> Matrix3<f64> {
    Rotation3::from_euler_angles(0.35, -0.6, 0.25).into_inner()
}

fn coords_from_local(
    local: &[[f64; 2]; 4],
    rotation: &Matrix3<f64>,
    offset: Vector3<f64>,
) -> [[f64; 3]; 4] {
    let mut coords = [[0.0; 3]; 4];
    for (a, point) in local.iter().enumerate() {
        let p = rotation * Vector3::new(point[0], point[1], 0.0) + offset;
        coords[a] = [p[0], p[1], p[2]];
    }
    coords
}

/// Transform element-local node-interleaved DOFs to global DOFs using an
/// independent rotation matrix (not the kernel's `ShellFrame`).
fn local_to_global_dofs(local: &[f64], rotation: &Matrix3<f64>) -> Vec<f64> {
    assert_eq!(local.len(), SHELL_ELEMENT_DOFS);
    let mut global = vec![0.0; SHELL_ELEMENT_DOFS];
    for node in 0..4 {
        for block in 0..2 {
            let base = node * SHELL_DOF_PER_NODE + 3 * block;
            let v = rotation * Vector3::new(local[base], local[base + 1], local[base + 2]);
            for j in 0..3 {
                global[base + j] = v[j];
            }
        }
    }
    global
}

fn rigid_mode_dofs(
    coords: &[[f64; 3]],
    translation: [f64; 3],
    rotation: [f64; 3],
    center: [f64; 3],
) -> Vec<f64> {
    let omega = Vector3::from_column_slice(&rotation);
    let t = Vector3::from_column_slice(&translation);
    let c = Vector3::from_column_slice(&center);
    let mut u = Vec::with_capacity(SHELL_ELEMENT_DOFS);
    for coords_node in coords {
        let r = Vector3::from_column_slice(coords_node) - c;
        let disp = omega.cross(&r) + t;
        for j in 0..3 {
            u.push(disp[j]);
        }
        for j in 0..3 {
            u.push(omega[j]);
        }
    }
    u
}

fn assert_gauss_fields_at_zero(resp: &rust_fem::element::ShellElementResponse, label: &str) {
    let strain_tol = 1e-10;
    let resultant_tol = 1e-8;
    for gp in &resp.gauss {
        for &value in gp
            .membrane_strain
            .iter()
            .chain(gp.bending_curvature.iter())
            .chain(gp.transverse_shear.iter())
        {
            assert!(
                value.abs() < strain_tol,
                "{label}: nonzero strain {value:.3e} at {:?}",
                gp.local_coords
            );
        }
        for &value in gp
            .membrane_resultant
            .iter()
            .chain(gp.bending_resultant.iter())
            .chain(gp.shear_resultant.iter())
        {
            assert!(
                value.abs() < resultant_tol,
                "{label}: nonzero resultant {value:.3e} at {:?}",
                gp.local_coords
            );
        }
        assert!(
            gp.drilling_residual.abs() < strain_tol,
            "{label}: nonzero drilling residual {:.3e}",
            gp.drilling_residual
        );
    }
}

#[test]
fn local_frame_and_normal_follow_right_hand_rule() {
    let elem = ShellQuad4;
    let width = 2.0;
    let height = 1.5;
    let local = base_local_quad(width, height);
    let rotation = tilted_rotation();
    let offset = Vector3::new(0.4, -0.2, 1.3);
    let coords = coords_from_local(&local, &rotation, offset);

    let frame = elem.frame(7, &coords).unwrap();
    let ex = rotation * Vector3::new(1.0, 0.0, 0.0);
    let ey = rotation * Vector3::new(0.0, 1.0, 0.0);
    let ez = rotation * Vector3::new(0.0, 0.0, 1.0);
    for j in 0..3 {
        assert_abs_diff_eq!(frame.ex[j], ex[j], epsilon = 1e-13);
        assert_abs_diff_eq!(frame.ey[j], ey[j], epsilon = 1e-13);
        assert_abs_diff_eq!(frame.ez[j], ez[j], epsilon = 1e-13);
        assert_abs_diff_eq!(frame.origin[j], offset[j], epsilon = 1e-13);
    }
    assert_abs_diff_eq!(frame.normal()[0], ez[0], epsilon = 1e-13);
    assert_abs_diff_eq!(frame.normal()[1], ez[1], epsilon = 1e-13);
    assert_abs_diff_eq!(frame.normal()[2], ez[2], epsilon = 1e-13);
    for (got, want) in frame.local_coords.iter().zip(local.iter()) {
        assert_abs_diff_eq!(got[0], want[0], epsilon = 1e-12);
        assert_abs_diff_eq!(got[1], want[1], epsilon = 1e-12);
    }
    assert_abs_diff_eq!(frame.planarity_deviation, 0.0, epsilon = 1e-13);
    assert_relative_eq!(
        frame.characteristic_size,
        width.max(height),
        max_relative = 1e-12
    );

    // Reversing node ordering flips the right-hand-rule normal.
    let reversed = [coords[0], coords[3], coords[2], coords[1]];
    let frame_rev = elem.frame(8, &reversed).unwrap();
    for j in 0..3 {
        assert_abs_diff_eq!(frame_rev.ez[j], -ez[j], epsilon = 1e-13);
    }
}

#[test]
fn planarity_and_degenerate_geometry_errors_are_structured() {
    let elem = ShellQuad4;
    let local = base_local_quad(1.0, 1.0);
    let identity = Matrix3::identity();

    // Out-of-plane deviation above 1e-6 * characteristic size is rejected.
    let mut warped = coords_from_local(&local, &identity, Vector3::zeros());
    warped[2][2] += 1e-3;
    match elem.frame(7, &warped) {
        Err(FemError::Mesh(message)) => {
            assert!(message.contains("7"), "element id missing: {message}");
            assert!(
                message.contains("deviation"),
                "deviation missing: {message}"
            );
        }
        other => panic!("expected Mesh planarity error, got {other:?}"),
    }

    // Deviation within the tolerance is accepted.
    let mut slight = coords_from_local(&local, &identity, Vector3::zeros());
    slight[2][2] += 1e-9;
    let frame = elem.frame(7, &slight).unwrap();
    assert!(frame.planarity_deviation <= 1e-6 * frame.characteristic_size);

    // Bowtie, concave, collapsed and collinear quads must fail with
    // NegativeJacobian tagged with the element id (never masked with abs).
    let invalid_cases: [([[f64; 3]; 4], usize); 4] = [
        (
            [
                [0.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            9,
        ),
        (
            [
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [0.4, 0.4, 0.0],
                [0.0, 2.0, 0.0],
            ],
            10,
        ),
        (
            [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            11,
        ),
        (
            [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [3.0, 0.0, 0.0],
            ],
            12,
        ),
    ];
    for (coords, element_id) in invalid_cases {
        let err = elem.frame(element_id, &coords).unwrap_err();
        assert!(
            matches!(err, FemError::NegativeJacobian { element_id: id, .. } if id == element_id),
            "expected NegativeJacobian for element {element_id}, got {err:?}"
        );
    }

    let three_nodes = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
    assert!(matches!(
        elem.frame(13, &three_nodes),
        Err(FemError::Mesh(_))
    ));
}

#[test]
fn all_six_rigid_body_modes_have_zero_strain_energy() {
    let elem = ShellQuad4;
    let material = shell_material();
    let rotation = tilted_rotation();
    let offset = Vector3::new(0.3, -0.7, 1.1);
    let coords = coords_from_local(&base_local_quad(2.0, 1.5), &rotation, offset);
    let base = elem.compute(1, &coords, &material, THICKNESS).unwrap();
    let ke_norm = base.ke.norm();
    let center = [0.75, -0.25, 1.6];
    let modes = [
        ("tx", [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        ("ty", [0.0, 1.0, 0.0], [0.0, 0.0, 0.0]),
        ("tz", [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]),
        ("rx", [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ("ry", [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ("rz", [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ];
    for (label, translation, angular) in modes {
        let u = rigid_mode_dofs(&coords, translation, angular, center);
        let resp = elem
            .compute_with_displacement(1, &coords, &u, &material, THICKNESS)
            .unwrap();
        let u_vec = DVector::from_column_slice(&u);
        let ku = &resp.ke * &u_vec;
        let ratio = ku.norm() / (ke_norm * u_vec.norm()).max(1e-30);
        assert!(ratio < 1e-11, "{label}: rigid-body force ratio {ratio:.3e}");
        assert!(
            resp.strain_energy / (ke_norm * u_vec.norm_squared()).max(1e-30) < 1e-12,
            "{label}: rigid-body energy {:.3e}",
            resp.strain_energy
        );
        assert_gauss_fields_at_zero(&resp, label);
    }

    // Folded adjacent planar elements (90 degree fold): global rigid rotation
    // must remain zero-energy after element-by-element local transforms.
    let flat = coords_from_local(
        &base_local_quad(1.0, 1.0),
        &Matrix3::identity(),
        Vector3::zeros(),
    );
    let folded = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
    ];
    let omega = [0.4, -0.3, 0.7];
    let center = [0.5, 0.2, -0.5];
    for (label, coords) in [("flat", flat), ("folded", folded)] {
        let u = rigid_mode_dofs(&coords, [0.1, -0.2, 0.3], omega, center);
        let resp = elem
            .compute_with_displacement(1, &coords, &u, &material, THICKNESS)
            .unwrap();
        let u_vec = DVector::from_column_slice(&u);
        let ku = &resp.ke * &u_vec;
        let ke_norm = resp.ke.norm();
        let ratio = ku.norm() / (ke_norm * u_vec.norm()).max(1e-30);
        assert!(ratio < 1e-11, "{label}: folded rigid ratio {ratio:.3e}");
        assert_gauss_fields_at_zero(&resp, label);
    }
}

#[test]
fn membrane_patch_matches_plane_stress_solution() {
    let elem = ShellQuad4;
    let material = shell_material();
    let width = 2.0;
    let height = 1.5;
    let area = width * height;
    let local = base_local_quad(width, height);
    let rotation = tilted_rotation();
    let coords = coords_from_local(&local, &rotation, Vector3::new(-0.3, 0.5, 0.2));

    // Pure membrane strain [eps_xx, eps_yy, gamma_xy] with zero in-plane
    // rotation (u = eps_x x + gamma/2 y, v = eps_y y + gamma/2 x).
    let eps = [0.0015, -0.0006, 0.0022];
    let mut local_dofs = vec![0.0; SHELL_ELEMENT_DOFS];
    for (a, point) in local.iter().enumerate() {
        let (x, y) = (point[0], point[1]);
        let base = a * SHELL_DOF_PER_NODE;
        local_dofs[base] = eps[0] * x + 0.5 * eps[2] * y;
        local_dofs[base + 1] = eps[1] * y + 0.5 * eps[2] * x;
    }
    let u = local_to_global_dofs(&local_dofs, &rotation);
    let resp = elem
        .compute_with_displacement(3, &coords, &u, &material, THICKNESS)
        .unwrap();

    let d = plane_stress_matrix();
    let stress = mat_vec3(&d, eps);
    let expected_n = [
        THICKNESS * stress[0],
        THICKNESS * stress[1],
        THICKNESS * stress[2],
    ];
    let expected_energy = 0.5 * area * THICKNESS * dot3(eps, stress);

    assert_relative_eq!(resp.strain_energy, expected_energy, max_relative = 1e-10);
    let u_vec = DVector::from_column_slice(&u);
    let ku = &resp.ke * &u_vec;
    let energy_from_ke = 0.5 * u_vec.dot(&ku);
    assert_relative_eq!(energy_from_ke, expected_energy, max_relative = 1e-10);

    assert_eq!(resp.gauss.len(), SHELL_IN_PLANE_GAUSS_POINTS);
    for gp in &resp.gauss {
        assert!(gp.det_j > 0.0);
        assert_abs_diff_eq!(gp.drilling_residual, 0.0, epsilon = 1e-12);
        assert_abs_diff_eq!(gp.transverse_shear[0], 0.0, epsilon = 1e-12);
        assert_abs_diff_eq!(gp.transverse_shear[1], 0.0, epsilon = 1e-12);
        for i in 0..3 {
            assert_relative_eq!(gp.membrane_strain[i], eps[i], max_relative = 1e-10);
            assert_relative_eq!(
                gp.membrane_resultant[i],
                expected_n[i],
                max_relative = 1e-9,
                epsilon = 1e-8
            );
            assert_abs_diff_eq!(gp.bending_curvature[i], 0.0, epsilon = 1e-12);
            assert_abs_diff_eq!(gp.bending_resultant[i], 0.0, epsilon = 1e-8);
        }
        assert_abs_diff_eq!(gp.shear_resultant[0], 0.0, epsilon = 1e-8);
        assert_abs_diff_eq!(gp.shear_resultant[1], 0.0, epsilon = 1e-8);
    }
}

#[test]
fn pure_bending_patch_matches_plane_stress_solution() {
    let elem = ShellQuad4;
    let material = shell_material();
    let width = 2.0;
    let height = 1.5;
    let area = width * height;
    let local = base_local_quad(width, height);
    let rotation = tilted_rotation();
    let coords = coords_from_local(&local, &rotation, Vector3::new(0.2, -0.4, 0.9));

    // Uniform curvatures [kappa_xx, kappa_yy, kappa_xy] with the Kirchhoff
    // rotations and bilinear nodal w values that make MITC4 shear vanish.
    let kappa = [0.004, -0.002, 0.003];
    let mut local_dofs = vec![0.0; SHELL_ELEMENT_DOFS];
    for (a, point) in local.iter().enumerate() {
        let (x, y) = (point[0], point[1]);
        let base = a * SHELL_DOF_PER_NODE;
        let theta_x = -kappa[1] * y - 0.5 * kappa[2] * x;
        let theta_y = kappa[0] * x + 0.5 * kappa[2] * y;
        let w = -0.5 * kappa[0] * x * x - 0.5 * kappa[1] * y * y - 0.5 * kappa[2] * x * y;
        local_dofs[base + 2] = w;
        local_dofs[base + 3] = theta_x;
        local_dofs[base + 4] = theta_y;
    }
    let u = local_to_global_dofs(&local_dofs, &rotation);
    let resp = elem
        .compute_with_displacement(4, &coords, &u, &material, THICKNESS)
        .unwrap();

    let d = plane_stress_matrix();
    let stress = mat_vec3(&d, kappa);
    let bending_factor = THICKNESS.powi(3) / 12.0;
    let expected_m = [
        bending_factor * stress[0],
        bending_factor * stress[1],
        bending_factor * stress[2],
    ];
    let expected_energy = 0.5 * area * bending_factor * dot3(kappa, stress);

    assert_relative_eq!(resp.strain_energy, expected_energy, max_relative = 1e-10);
    let u_vec = DVector::from_column_slice(&u);
    let ku = &resp.ke * &u_vec;
    let energy_from_ke = 0.5 * u_vec.dot(&ku);
    assert_relative_eq!(energy_from_ke, expected_energy, max_relative = 1e-10);

    for gp in &resp.gauss {
        assert_abs_diff_eq!(gp.drilling_residual, 0.0, epsilon = 1e-12);
        assert_abs_diff_eq!(gp.transverse_shear[0], 0.0, epsilon = 1e-11);
        assert_abs_diff_eq!(gp.transverse_shear[1], 0.0, epsilon = 1e-11);
        assert_abs_diff_eq!(gp.shear_resultant[0], 0.0, epsilon = 1e-8);
        assert_abs_diff_eq!(gp.shear_resultant[1], 0.0, epsilon = 1e-8);
        for i in 0..3 {
            assert_abs_diff_eq!(gp.membrane_strain[i], 0.0, epsilon = 1e-12);
            assert_abs_diff_eq!(gp.membrane_resultant[i], 0.0, epsilon = 1e-8);
            assert_relative_eq!(gp.bending_curvature[i], kappa[i], max_relative = 1e-10);
            assert_relative_eq!(
                gp.bending_resultant[i],
                expected_m[i],
                max_relative = 1e-9,
                epsilon = 1e-10
            );
        }
    }
}

#[test]
fn transverse_shear_patch_uses_five_sixths_correction() {
    let elem = ShellQuad4;
    let material = shell_material();
    let width = 2.0;
    let height = 1.5;
    let area = width * height;
    let local = base_local_quad(width, height);
    let rotation = tilted_rotation();
    let coords = coords_from_local(&local, &rotation, Vector3::new(0.1, 0.2, -0.3));

    // Constant transverse shear gamma_xz = dw/dx + theta_y = gamma with w = gamma * x,
    // theta_x = theta_y = theta_z = 0. MITC4 preserves this constant shear state.
    let gamma_xz = 0.003;
    let mut local_dofs = vec![0.0; SHELL_ELEMENT_DOFS];
    for (a, point) in local.iter().enumerate() {
        local_dofs[a * SHELL_DOF_PER_NODE + 2] = gamma_xz * point[0];
    }
    let u = local_to_global_dofs(&local_dofs, &rotation);
    let resp = elem
        .compute_with_displacement(5, &coords, &u, &material, THICKNESS)
        .unwrap();

    let corrected_shear_modulus = SHELL_SHEAR_CORRECTION * shear_modulus();
    let expected_q = corrected_shear_modulus * THICKNESS * gamma_xz;
    let expected_energy = 0.5 * area * THICKNESS * corrected_shear_modulus * gamma_xz.powi(2);

    assert_relative_eq!(resp.strain_energy, expected_energy, max_relative = 1e-10);
    let u_vec = DVector::from_column_slice(&u);
    let energy_from_ke = 0.5 * u_vec.dot(&(&resp.ke * &u_vec));
    assert_relative_eq!(energy_from_ke, expected_energy, max_relative = 1e-10);

    for gp in &resp.gauss {
        assert_relative_eq!(gp.transverse_shear[0], gamma_xz, max_relative = 1e-10);
        assert_abs_diff_eq!(gp.transverse_shear[1], 0.0, epsilon = 1e-12);
        assert_relative_eq!(gp.shear_resultant[0], expected_q, max_relative = 1e-10);
        assert_abs_diff_eq!(gp.shear_resultant[1], 0.0, epsilon = 1e-10);
        for i in 0..3 {
            assert_abs_diff_eq!(gp.membrane_strain[i], 0.0, epsilon = 1e-12);
            assert_abs_diff_eq!(gp.membrane_resultant[i], 0.0, epsilon = 1e-8);
            assert_abs_diff_eq!(gp.bending_curvature[i], 0.0, epsilon = 1e-12);
            assert_abs_diff_eq!(gp.bending_resultant[i], 0.0, epsilon = 1e-8);
        }
        assert_abs_diff_eq!(gp.drilling_residual, 0.0, epsilon = 1e-12);
    }
}

#[test]
fn stiffness_is_symmetric_and_spd_after_removing_rigid_modes() {
    let elem = ShellQuad4;
    let material = shell_material();
    let flat = coords_from_local(
        &base_local_quad(2.0, 1.5),
        &Matrix3::identity(),
        Vector3::new(0.1, -0.2, 0.3),
    );
    let tilted = coords_from_local(
        &base_local_quad(2.0, 1.5),
        &tilted_rotation(),
        Vector3::new(0.1, -0.2, 0.3),
    );
    let folded = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
    ];

    for (label, coords) in [("flat", flat), ("tilted", tilted), ("folded", folded)] {
        let resp = elem.compute(1, &coords, &material, THICKNESS).unwrap();
        let ke = &resp.ke;
        assert_eq!(ke.nrows(), SHELL_ELEMENT_DOFS);
        assert_eq!(ke.ncols(), SHELL_ELEMENT_DOFS);
        assert_eq!(resp.gauss.len(), SHELL_IN_PLANE_GAUSS_POINTS);

        let scale = ke.norm();
        let asym = (ke - ke.transpose()).norm();
        assert!(
            asym < 1e-12 * scale,
            "{label}: stiffness asymmetry ratio {:.3e}",
            asym / scale
        );
        let local_asym = (&resp.ke_local - resp.ke_local.transpose()).norm();
        assert!(
            local_asym < 1e-12 * resp.ke_local.norm(),
            "{label}: local stiffness asymmetry {local_asym:.3e}"
        );

        // Geometry-only Gauss points carry zeroed fields and valid weights.
        let mut integrated_area = 0.0;
        for gp in &resp.gauss {
            assert!(gp.det_j > 0.0);
            assert_eq!(gp.weight, 1.0);
            assert_eq!(gp.membrane_strain, [0.0; 3]);
            assert_eq!(gp.membrane_resultant, [0.0; 3]);
            assert_eq!(gp.drilling_residual, 0.0);
            integrated_area += gp.weight * gp.det_j;
        }
        assert!(
            integrated_area > 0.0,
            "{label}: non-positive integrated area"
        );

        // Fixing all 6 DOFs of node 0 removes the 6 rigid-body modes; the
        // remaining 18x18 principal block must be SPD.
        let constrained = ke.view((6, 6), (18, 18)).into_owned();
        let chol = constrained
            .clone()
            .cholesky()
            .unwrap_or_else(|| panic!("{label}: constrained stiffness is not SPD"));
        let lower = chol.l();
        for i in 0..18 {
            assert!(lower[(i, i)] > 0.0, "{label}: non-positive pivot {i}");
        }

        // Quadratic form of a generic constrained deformation is positive.
        let mut x = DVector::zeros(SHELL_ELEMENT_DOFS);
        for i in 6..SHELL_ELEMENT_DOFS {
            x[i] = ((i as f64) * 0.7 + 0.25).sin();
        }
        let energy = 0.5 * x.dot(&(ke * &x));
        assert!(energy > 0.0, "{label}: non-positive energy {energy}");
    }
}

#[test]
fn drilling_stabilization_removes_zero_mode_without_polluting_structural_modes() {
    let elem = ShellQuad4;
    let material = shell_material();
    let width = 2.0;
    let height = 1.5;
    let area = width * height;
    let local = base_local_quad(width, height);
    let rotation = Matrix3::identity();
    let coords = coords_from_local(&local, &rotation, Vector3::zeros());
    let resp = elem.compute(1, &coords, &material, THICKNESS).unwrap();
    let ke = &resp.ke;
    let scale = ke.norm();

    // Drilling rotations must not couple to out-of-plane bending DOFs
    // (w, theta_x, theta_y) of any node.
    let mut max_out_of_plane_coupling = 0.0_f64;
    for a in 0..4 {
        let thz = a * SHELL_DOF_PER_NODE + 5;
        for b in 0..4 {
            for component in [2, 3, 4] {
                let idx = b * SHELL_DOF_PER_NODE + component;
                max_out_of_plane_coupling = max_out_of_plane_coupling
                    .max(ke[(thz, idx)].abs())
                    .max(ke[(idx, thz)].abs());
            }
        }
    }
    assert!(
        max_out_of_plane_coupling < 1e-12 * scale,
        "drilling couples to out-of-plane bending DOFs: {max_out_of_plane_coupling:.3e}"
    );

    // The drilling-only 4x4 block is positive definite.
    let thz_dofs = [5, 11, 17, 23];
    let drilling_block = DMatrix::from_fn(4, 4, |i, j| ke[(thz_dofs[i], thz_dofs[j])]);
    assert!(drilling_block.cholesky().is_some());

    // A nodal theta_z impulse with u = v = 0 has energy
    // 0.5 * D_drill * integral(N_0^2 dA) = 0.5 * D_drill * A / 9.
    let mut impulse = vec![0.0; SHELL_ELEMENT_DOFS];
    impulse[5] = 1.0;
    let impulse_resp = elem
        .compute_with_displacement(1, &coords, &impulse, &material, THICKNESS)
        .unwrap();
    let d_drill = SHELL_DRILLING_STABILIZATION * shear_modulus() * THICKNESS;
    let expected_drill_energy = 0.5 * d_drill * area / 9.0;
    assert_relative_eq!(
        impulse_resp.strain_energy,
        expected_drill_energy,
        max_relative = 1e-11
    );

    // Compare to a unit pure-membrane engineering shear energy: drilling is
    // small (alpha / 9), so it does not pollute structural stiffness.
    let mut shear = vec![0.0; SHELL_ELEMENT_DOFS];
    for (a, point) in local.iter().enumerate() {
        let (x, y) = (point[0], point[1]);
        let base = a * SHELL_DOF_PER_NODE;
        shear[base] = 0.5 * y;
        shear[base + 1] = 0.5 * x;
    }
    let shear_resp = elem
        .compute_with_displacement(1, &coords, &shear, &material, THICKNESS)
        .unwrap();
    assert!(
        impulse_resp.strain_energy < 1e-3 * shear_resp.strain_energy,
        "drilling energy {:.3e} is not small relative to membrane energy {:.3e}",
        impulse_resp.strain_energy,
        shear_resp.strain_energy
    );

    // Rigid rotation about the local normal remains a zero-energy mode:
    // theta_z = omega with the accompanying in-plane rigid rotation u, v.
    let omega = 0.37;
    let mut rigid = vec![0.0; SHELL_ELEMENT_DOFS];
    for (a, point) in local.iter().enumerate() {
        let (x, y) = (point[0], point[1]);
        let base = a * SHELL_DOF_PER_NODE;
        rigid[base] = -omega * y;
        rigid[base + 1] = omega * x;
        rigid[base + 5] = omega;
    }
    let rigid_resp = elem
        .compute_with_displacement(1, &coords, &rigid, &material, THICKNESS)
        .unwrap();
    assert_abs_diff_eq!(rigid_resp.strain_energy, 0.0, epsilon = 1e-12);
    assert_gauss_fields_at_zero(&rigid_resp, "rigid drilling rotation");
}

#[test]
fn pressure_load_is_consistent_and_balanced() {
    let elem = ShellQuad4;
    let width = 2.0;
    let height = 1.5;
    let area = width * height;
    let local = base_local_quad(width, height);
    let rotation = tilted_rotation();
    let offset = Vector3::new(0.25, -0.4, 0.8);
    let coords = coords_from_local(&local, &rotation, offset);
    let pressure = 250.0;

    let load = elem.pressure_load(12, &coords, pressure).unwrap();
    assert_eq!(load.len(), SHELL_ELEMENT_DOFS);
    let ez = rotation * Vector3::new(0.0, 0.0, 1.0);
    let expected_node_force = ez * (pressure * area / 4.0);
    for a in 0..4 {
        let base = a * SHELL_DOF_PER_NODE;
        for j in 0..3 {
            assert_relative_eq!(
                load[base + j],
                expected_node_force[j],
                max_relative = 1e-12,
                epsilon = 1e-10
            );
        }
        for j in 3..6 {
            assert_abs_diff_eq!(load[base + j], 0.0, epsilon = 1e-12);
        }
    }

    let mut total_force = Vector3::zeros();
    let mut total_moment = Vector3::zeros();
    for (a, coords_node) in coords.iter().enumerate() {
        let base = a * SHELL_DOF_PER_NODE;
        let f = Vector3::new(load[base], load[base + 1], load[base + 2]);
        let r = Vector3::from_column_slice(coords_node);
        total_force += f;
        total_moment += r.cross(&f);
    }
    let expected_force = ez * (pressure * area);
    for j in 0..3 {
        assert_relative_eq!(
            total_force[j],
            expected_force[j],
            max_relative = 1e-12,
            epsilon = 1e-10
        );
    }
    let centroid = offset;
    let expected_moment = centroid.cross(&expected_force);
    for j in 0..3 {
        assert_relative_eq!(
            total_moment[j],
            expected_moment[j],
            max_relative = 1e-11,
            epsilon = 1e-9
        );
    }

    // Reversing node ordering reverses the local normal and the pressure load.
    let reversed = [coords[0], coords[3], coords[2], coords[1]];
    let reversed_load = elem.pressure_load(13, &reversed, pressure).unwrap();
    let mut reversed_total = Vector3::zeros();
    for a in 0..4 {
        let base = a * SHELL_DOF_PER_NODE;
        reversed_total += Vector3::new(
            reversed_load[base],
            reversed_load[base + 1],
            reversed_load[base + 2],
        );
    }
    for j in 0..3 {
        assert_relative_eq!(
            reversed_total[j],
            -expected_force[j],
            max_relative = 1e-12,
            epsilon = 1e-10
        );
    }

    // Folded element normal is +y; pressure acts along +y.
    let folded = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
    ];
    let frame_folded = elem.frame(2, &folded).unwrap();
    assert_abs_diff_eq!(frame_folded.ez[1], 1.0, epsilon = 1e-13);
    let folded_load = elem.pressure_load(2, &folded, 10.0).unwrap();
    let mut folded_total = Vector3::zeros();
    for a in 0..4 {
        let base = a * SHELL_DOF_PER_NODE;
        folded_total += Vector3::new(
            folded_load[base],
            folded_load[base + 1],
            folded_load[base + 2],
        );
    }
    assert_relative_eq!(folded_total[0], 0.0, epsilon = 1e-12);
    assert_relative_eq!(folded_total[1], 10.0, max_relative = 1e-12);
    assert_relative_eq!(folded_total[2], 0.0, epsilon = 1e-12);

    // Zero pressure gives a zero load; non-finite pressure is rejected.
    let zero = elem.pressure_load(1, &coords, 0.0).unwrap();
    assert!(zero.iter().all(|v| *v == 0.0));
    assert!(matches!(
        elem.pressure_load(1, &coords, f64::NAN),
        Err(FemError::Config(_))
    ));
    assert!(matches!(
        elem.pressure_load(1, &coords, f64::INFINITY),
        Err(FemError::Config(_))
    ));
}

#[test]
fn shell_kernel_validates_material_thickness_and_input_lengths() {
    let elem = ShellQuad4;
    let coords = coords_from_local(
        &base_local_quad(1.0, 1.0),
        &Matrix3::identity(),
        Vector3::zeros(),
    );
    let material = shell_material();

    let plane_stress = LinearElastic::new(YOUNGS, POISSON, ElasticityKind::PlaneStress).unwrap();
    assert!(matches!(
        elem.compute(1, &coords, &plane_stress, THICKNESS),
        Err(FemError::Config(_))
    ));

    for thickness in [0.0, -0.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(
            matches!(
                elem.compute(1, &coords, &material, thickness),
                Err(FemError::Config(_))
            ),
            "expected Config error for thickness {thickness}"
        );
    }

    assert!(matches!(
        elem.compute(1, &coords[..3], &material, THICKNESS),
        Err(FemError::Mesh(_))
    ));

    let short_u = vec![0.0; SHELL_ELEMENT_DOFS - 1];
    assert!(matches!(
        elem.compute_with_displacement(1, &coords, &short_u, &material, THICKNESS),
        Err(FemError::Config(_))
    ));

    assert!(matches!(
        elem.pressure_load(1, &coords, f64::NAN),
        Err(FemError::Config(_))
    ));

    // Sanity check that the shear correction constant is the specified 5/6.
    assert_relative_eq!(SHELL_SHEAR_CORRECTION, 5.0 / 6.0, epsilon = 1e-15);
}
