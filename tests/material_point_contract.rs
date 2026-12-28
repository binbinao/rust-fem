use approx::{assert_abs_diff_eq, assert_relative_eq};
use rust_fem::material::{
    ElasticityKind::{PlaneStrain, PlaneStress, ThreeDimensional},
    J2Plasticity, J2State, NeoHookean, von_mises_stress,
};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;
const YIELD: f64 = 250.0;
const HARDENING: f64 = 10_000.0;

fn uniaxial_strain(stress: f64, equivalent_plastic_strain: f64) -> [f64; 6] {
    let elastic_axial = stress / E;
    let elastic_lateral = -NU * stress / E;
    [
        elastic_axial + equivalent_plastic_strain,
        elastic_lateral - 0.5 * equivalent_plastic_strain,
        elastic_lateral - 0.5 * equivalent_plastic_strain,
        0.0,
        0.0,
        0.0,
    ]
}

fn j2_tangent_fd_3d(material: &J2Plasticity, strain: &[f64; 6], state: &J2State) -> [[f64; 6]; 6] {
    let delta = 1e-7;
    let mut tangent = [[0.0; 6]; 6];
    for j in 0..6 {
        let mut plus = *strain;
        let mut minus = *strain;
        plus[j] += delta;
        minus[j] -= delta;
        let s_plus = material.update(&plus, state).unwrap().stress;
        let s_minus = material.update(&minus, state).unwrap().stress;
        for i in 0..6 {
            tangent[i][j] = (s_plus[i] - s_minus[i]) / (2.0 * delta);
        }
    }
    tangent
}

fn j2_tangent_fd_2d(material: &J2Plasticity, strain: &[f64; 3], state: &J2State) -> [[f64; 3]; 3] {
    let delta = 1e-7;
    let mut tangent = [[0.0; 3]; 3];
    for j in 0..3 {
        let mut plus = *strain;
        let mut minus = *strain;
        plus[j] += delta;
        minus[j] -= delta;
        let s_plus = material.update(&plus, state).unwrap().stress;
        let s_minus = material.update(&minus, state).unwrap().stress;
        for i in 0..3 {
            tangent[i][j] = (s_plus[i] - s_minus[i]) / (2.0 * delta);
        }
    }
    tangent
}

#[test]
fn j2_rejects_invalid_parameters_and_plane_stress() {
    assert!(J2Plasticity::new(E, NU, PlaneStrain, YIELD, HARDENING).is_ok());
    assert!(J2Plasticity::new(E, NU, ThreeDimensional, YIELD, 0.0).is_ok());

    for (e, nu, kind, yield_stress, hardening) in [
        (0.0, NU, PlaneStrain, YIELD, HARDENING),
        (E, 0.5, ThreeDimensional, YIELD, HARDENING),
        (E, NU, PlaneStress, YIELD, HARDENING),
        (E, NU, PlaneStrain, 0.0, HARDENING),
        (E, NU, PlaneStrain, -1.0, HARDENING),
        (E, NU, PlaneStrain, f64::NAN, HARDENING),
        (E, NU, PlaneStrain, f64::INFINITY, HARDENING),
        (E, NU, PlaneStrain, YIELD, -1.0),
        (E, NU, PlaneStrain, YIELD, f64::NAN),
        (E, NU, PlaneStrain, YIELD, f64::INFINITY),
    ] {
        assert!(
            J2Plasticity::new(e, nu, kind, yield_stress, hardening).is_err(),
            "expected rejection for E={e}, nu={nu}, kind={kind:?}, yield={yield_stress}, H={hardening}"
        );
    }
}

#[test]
fn j2_uniaxial_load_unload_reload_with_linear_hardening() {
    let material = J2Plasticity::new(E, NU, ThreeDimensional, YIELD, HARDENING).unwrap();
    let mut state = J2State::default();

    let initial_plastic = (300.0 - YIELD) / HARDENING;
    let reload_plastic = (350.0 - YIELD) / HARDENING;
    let path = [
        (100.0, 0.0),
        (300.0, initial_plastic),
        (80.0, initial_plastic),
        (350.0, reload_plastic),
    ];

    for (target_stress, expected_plastic) in path {
        let strain = uniaxial_strain(target_stress, expected_plastic);
        let response = material.update(&strain, &state).unwrap();
        assert_relative_eq!(response.stress[0], target_stress, max_relative = 1e-9);
        assert_abs_diff_eq!(response.stress[1], 0.0, epsilon = 1e-8);
        assert_abs_diff_eq!(response.stress[2], 0.0, epsilon = 1e-8);
        for component in &response.stress[3..] {
            assert_abs_diff_eq!(*component, 0.0, epsilon = 1e-8);
        }
        assert_relative_eq!(response.stress_3d[0], target_stress, max_relative = 1e-9);
        assert_abs_diff_eq!(response.stress_3d[2], 0.0, epsilon = 1e-8);
        assert_relative_eq!(
            response.state.equivalent_plastic_strain,
            expected_plastic,
            max_relative = 1e-9,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            response.state.plastic_strain[0],
            expected_plastic,
            max_relative = 1e-9,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            response.state.plastic_strain[1],
            -0.5 * expected_plastic,
            max_relative = 1e-9,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            response.state.plastic_strain[2],
            -0.5 * expected_plastic,
            max_relative = 1e-9,
            epsilon = 1e-12
        );
        for component in &response.state.plastic_strain[3..] {
            assert_abs_diff_eq!(*component, 0.0, epsilon = 1e-12);
        }
        let q = von_mises_stress(
            response.stress_3d[0],
            response.stress_3d[1],
            response.stress_3d[2],
            response.stress_3d[3],
            response.stress_3d[4],
            response.stress_3d[5],
        );
        assert_relative_eq!(q, target_stress, max_relative = 1e-9, epsilon = 1e-8);
        if target_stress > YIELD {
            assert_relative_eq!(q, YIELD + HARDENING * expected_plastic, max_relative = 1e-9);
        }
        state = response.state;
    }
}

#[test]
fn j2_ideal_plasticity_loading_unloading_reloading() {
    let material = J2Plasticity::new(E, NU, ThreeDimensional, YIELD, 0.0).unwrap();
    let mut state = J2State::default();

    let first_plastic = 0.004;
    let response = material
        .update(&uniaxial_strain(YIELD, first_plastic), &state)
        .unwrap();
    assert_relative_eq!(response.stress[0], YIELD, max_relative = 1e-9);
    assert_abs_diff_eq!(response.stress[1], 0.0, epsilon = 1e-8);
    assert_relative_eq!(
        response.state.equivalent_plastic_strain,
        first_plastic,
        max_relative = 1e-9
    );
    let q = von_mises_stress(
        response.stress_3d[0],
        response.stress_3d[1],
        response.stress_3d[2],
        response.stress_3d[3],
        response.stress_3d[4],
        response.stress_3d[5],
    );
    assert_relative_eq!(q, YIELD, max_relative = 1e-9);
    state = response.state;

    // Elastic unloading keeps the accumulated equivalent plastic strain.
    let response = material
        .update(&uniaxial_strain(100.0, first_plastic), &state)
        .unwrap();
    assert_relative_eq!(response.stress[0], 100.0, max_relative = 1e-9);
    assert_abs_diff_eq!(response.stress[1], 0.0, epsilon = 1e-8);
    assert_relative_eq!(
        response.state.equivalent_plastic_strain,
        first_plastic,
        max_relative = 1e-9
    );
    assert_relative_eq!(
        response.state.plastic_strain[0],
        first_plastic,
        max_relative = 1e-9
    );
    state = response.state;

    // Reloading back onto the fixed yield surface with more plastic flow.
    let second_plastic = 0.007;
    let response = material
        .update(&uniaxial_strain(YIELD, second_plastic), &state)
        .unwrap();
    assert_relative_eq!(response.stress[0], YIELD, max_relative = 1e-9);
    assert_abs_diff_eq!(response.stress[2], 0.0, epsilon = 1e-8);
    assert_relative_eq!(
        response.state.equivalent_plastic_strain,
        second_plastic,
        max_relative = 1e-9
    );
    let q = von_mises_stress(
        response.stress_3d[0],
        response.stress_3d[1],
        response.stress_3d[2],
        response.stress_3d[3],
        response.stress_3d[4],
        response.stress_3d[5],
    );
    assert_relative_eq!(q, YIELD, max_relative = 1e-9);
}

#[test]
fn j2_plane_strain_matches_constrained_3d_state_and_tangent() {
    let plane_strain = J2Plasticity::new(E, NU, PlaneStrain, YIELD, HARDENING).unwrap();
    let full_3d = J2Plasticity::new(E, NU, ThreeDimensional, YIELD, HARDENING).unwrap();
    let state = J2State::default();

    let strain_2d = [0.012, -0.002, 0.003];
    let strain_3d = [0.012, -0.002, 0.0, 0.003, 0.0, 0.0];
    let r2 = plane_strain.update(&strain_2d, &state).unwrap();
    let r3 = full_3d.update(&strain_3d, &state).unwrap();

    assert_abs_diff_eq!(r2.stress[0], r3.stress[0], epsilon = 1e-9);
    assert_abs_diff_eq!(r2.stress[1], r3.stress[1], epsilon = 1e-9);
    assert_abs_diff_eq!(r2.stress[2], r3.stress[3], epsilon = 1e-9);
    for i in 0..6 {
        assert_abs_diff_eq!(r2.stress_3d[i], r3.stress_3d[i], epsilon = 1e-9);
    }
    assert!(
        r2.stress_3d[2].abs() > 1.0,
        "plane strain must retain non-zero sigma_zz, got {}",
        r2.stress_3d[2]
    );
    assert_relative_eq!(
        r2.state.equivalent_plastic_strain,
        r3.state.equivalent_plastic_strain,
        max_relative = 1e-10
    );
    for i in 0..6 {
        assert_abs_diff_eq!(
            r2.state.plastic_strain[i],
            r3.state.plastic_strain[i],
            epsilon = 1e-12
        );
    }
    assert!(
        r2.state.plastic_strain[2].abs() > 1e-5,
        "out-of-plane plastic strain must be tracked in plane strain"
    );
    let q = von_mises_stress(
        r2.stress_3d[0],
        r2.stress_3d[1],
        r2.stress_3d[2],
        r2.stress_3d[3],
        r2.stress_3d[4],
        r2.stress_3d[5],
    );
    assert_relative_eq!(
        q,
        YIELD + HARDENING * r2.state.equivalent_plastic_strain,
        max_relative = 1e-9
    );

    let active = [0usize, 1, 3];
    for (a, &row) in active.iter().enumerate() {
        for (b, &col) in active.iter().enumerate() {
            assert_abs_diff_eq!(r2.tangent[(a, b)], r3.tangent[(row, col)], epsilon = 1e-6);
        }
    }

    let fd = j2_tangent_fd_2d(&plane_strain, &strain_2d, &state);
    for (i, row) in fd.iter().enumerate() {
        for (j, &expected) in row.iter().enumerate() {
            assert_abs_diff_eq!(r2.tangent[(i, j)], expected, epsilon = 1e-3);
        }
    }
}

#[test]
fn j2_consistent_tangent_matches_central_difference_and_is_symmetric() {
    for hardening in [HARDENING, 0.0] {
        let material = J2Plasticity::new(E, NU, ThreeDimensional, YIELD, hardening).unwrap();
        let state = J2State::default();
        let strain = [0.01, -0.003, -0.003, 0.004, 0.002, -0.001];
        let response = material.update(&strain, &state).unwrap();
        let q = von_mises_stress(
            response.stress[0],
            response.stress[1],
            response.stress[2],
            response.stress[3],
            response.stress[4],
            response.stress[5],
        );
        assert!(q > YIELD - 1e-9, "trial state should be plastic, q={q}");

        let fd = j2_tangent_fd_3d(&material, &strain, &state);
        for (i, row) in fd.iter().enumerate() {
            for (j, &expected) in row.iter().enumerate() {
                assert_abs_diff_eq!(response.tangent[(i, j)], expected, epsilon = 1e-3);
                assert_abs_diff_eq!(
                    response.tangent[(i, j)],
                    response.tangent[(j, i)],
                    epsilon = 1e-6
                );
            }
        }
    }
}

#[test]
fn j2_rejects_non_finite_and_malformed_inputs() {
    let material = J2Plasticity::new(E, NU, ThreeDimensional, YIELD, HARDENING).unwrap();
    let good_state = J2State::default();
    let good_strain = [0.01, -0.003, -0.003, 0.001, 0.0, 0.0];

    for index in 0..6 {
        let mut strain = good_strain;
        strain[index] = f64::NAN;
        assert!(material.update(&strain, &good_state).is_err());
        strain[index] = f64::INFINITY;
        assert!(material.update(&strain, &good_state).is_err());
    }
    assert!(material.update(&good_strain[..3], &good_state).is_err());

    let mut state = good_state;
    state.equivalent_plastic_strain = f64::NAN;
    assert!(material.update(&good_strain, &state).is_err());
    state.equivalent_plastic_strain = -0.1;
    assert!(material.update(&good_strain, &state).is_err());
    state = good_state;
    state.plastic_strain[0] = f64::INFINITY;
    assert!(material.update(&good_strain, &state).is_err());

    let plane = J2Plasticity::new(E, NU, PlaneStrain, YIELD, HARDENING).unwrap();
    assert!(plane.update(&[0.0, 0.0, 0.0], &good_state).is_ok());
    assert!(plane.update(&[0.0, 0.0], &good_state).is_err());
}

fn mat_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn mat_transpose(a: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = a[j][i];
        }
    }
    out
}

fn mat_det(a: [[f64; 3]; 3]) -> f64 {
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

fn rotation_matrix(axis: [f64; 3], angle: f64) -> [[f64; 3]; 3] {
    let norm = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let (x, y, z) = (axis[0] / norm, axis[1] / norm, axis[2] / norm);
    let c = angle.cos();
    let s = angle.sin();
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}

fn neo_lame(e: f64, nu: f64) -> (f64, f64) {
    let mu = e / (2.0 * (1.0 + nu));
    let lambda = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
    (mu, lambda)
}

#[test]
fn neo_hookean_rejects_invalid_parameters_and_plane_stress() {
    assert!(NeoHookean::new(1000.0, 0.3, PlaneStrain).is_ok());
    assert!(NeoHookean::new(1000.0, 0.3, ThreeDimensional).is_ok());

    for (e, nu, kind) in [
        (0.0, 0.3, PlaneStrain),
        (-1.0, 0.3, ThreeDimensional),
        (1000.0, 0.5, ThreeDimensional),
        (1000.0, -1.0, ThreeDimensional),
        (1000.0, f64::NAN, PlaneStrain),
        (1000.0, 0.3, PlaneStress),
    ] {
        assert!(
            NeoHookean::new(e, nu, kind).is_err(),
            "expected rejection for E={e}, nu={nu}, kind={kind:?}"
        );
    }
}

#[test]
fn neo_hookean_uniaxial_stretch_matches_closed_form() {
    let e = 1000.0;
    let nu = 0.3;
    let (mu, lambda) = neo_lame(e, nu);
    let material = NeoHookean::new(e, nu, ThreeDimensional).unwrap();

    for stretch in [1.5_f64, 0.7_f64] {
        let f = [[stretch, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let expected_pk1_xx = mu * stretch + (lambda * stretch.ln() - mu) / stretch;
        let expected_pk1_yy = lambda * stretch.ln();
        let expected_cauchy_xx = expected_pk1_xx;
        let expected_cauchy_yy = lambda * stretch.ln() / stretch;

        let response = material.evaluate(&f).unwrap();
        assert_relative_eq!(response.pk1[0][0], expected_pk1_xx, max_relative = 1e-12);
        assert_relative_eq!(response.pk1[1][1], expected_pk1_yy, max_relative = 1e-12);
        assert_relative_eq!(response.pk1[2][2], expected_pk1_yy, max_relative = 1e-12);
        assert_abs_diff_eq!(response.pk1[0][1], 0.0, epsilon = 1e-12);
        assert_abs_diff_eq!(response.pk1[1][0], 0.0, epsilon = 1e-12);
        assert_relative_eq!(
            response.cauchy[0][0],
            expected_cauchy_xx,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            response.cauchy[1][1],
            expected_cauchy_yy,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            response.cauchy[2][2],
            expected_cauchy_yy,
            max_relative = 1e-12
        );
        assert_abs_diff_eq!(response.cauchy[0][1], 0.0, epsilon = 1e-12);

        let pk1 = material.pk1_stress(&f).unwrap();
        let cauchy = material.cauchy_stress(&f).unwrap();
        let tangent = material.consistent_tangent(&f).unwrap();
        for i in 0..3 {
            for j in 0..3 {
                assert_abs_diff_eq!(pk1[i][j], response.pk1[i][j], epsilon = 1e-12);
                assert_abs_diff_eq!(cauchy[i][j], response.cauchy[i][j], epsilon = 1e-12);
            }
        }
        assert_eq!(tangent.shape(), response.tangent.shape());
        for i in 0..9 {
            for j in 0..9 {
                assert_abs_diff_eq!(tangent[(i, j)], response.tangent[(i, j)], epsilon = 1e-9);
            }
        }
    }
}

#[test]
fn neo_hookean_plane_strain_embeds_fzz_equals_one() {
    let e = 1000.0;
    let nu = 0.3;
    let material = NeoHookean::new(e, nu, PlaneStrain).unwrap();
    let f2 = [[1.12, 0.04], [-0.02, 0.97]];
    let f3 = [[1.12, 0.04, 0.0], [-0.02, 0.97, 0.0], [0.0, 0.0, 1.0]];
    let response = material.evaluate_plane_strain(&f2).unwrap();
    let full = material.evaluate(&f3).unwrap();

    for i in 0..3 {
        for j in 0..3 {
            assert_abs_diff_eq!(response.pk1[i][j], full.pk1[i][j], epsilon = 1e-12);
            assert_abs_diff_eq!(response.cauchy[i][j], full.cauchy[i][j], epsilon = 1e-12);
        }
    }
    for i in 0..9 {
        for j in 0..9 {
            assert_abs_diff_eq!(
                response.tangent[(i, j)],
                full.tangent[(i, j)],
                epsilon = 1e-9
            );
        }
    }
    let (_, lambda) = neo_lame(e, nu);
    let j = mat_det(f3);
    assert_relative_eq!(
        response.cauchy[2][2],
        lambda * j.ln() / j,
        max_relative = 1e-12
    );
    assert!(response.cauchy[2][2].abs() > 1e-4);

    let three_d = NeoHookean::new(e, nu, ThreeDimensional).unwrap();
    assert!(three_d.evaluate_plane_strain(&f2).is_err());
}

#[test]
fn neo_hookean_is_objective_under_rigid_rotation() {
    let material = NeoHookean::new(1000.0, 0.3, ThreeDimensional).unwrap();
    let f = [[1.15, 0.08, -0.03], [0.02, 0.92, 0.05], [-0.04, 0.01, 1.08]];
    let q = rotation_matrix([1.0, 2.0, 3.0], 0.7);
    assert_relative_eq!(mat_det(q), 1.0, max_relative = 1e-12);
    let q_f = mat_mul(q, f);

    let base = material.evaluate(&f).unwrap();
    let rotated = material.evaluate(&q_f).unwrap();
    let expected_pk1 = mat_mul(q, base.pk1);
    let expected_cauchy = mat_mul(mat_mul(q, base.cauchy), mat_transpose(q));
    for i in 0..3 {
        for j in 0..3 {
            assert_relative_eq!(
                rotated.pk1[i][j],
                expected_pk1[i][j],
                max_relative = 1e-10,
                epsilon = 1e-10
            );
            assert_relative_eq!(
                rotated.cauchy[i][j],
                expected_cauchy[i][j],
                max_relative = 1e-10,
                epsilon = 1e-10
            );
        }
    }
}

#[test]
fn neo_hookean_consistent_tangent_matches_central_difference() {
    let material = NeoHookean::new(1000.0, 0.3, ThreeDimensional).unwrap();
    let f = [[1.1, 0.07, 0.02], [-0.03, 0.95, 0.04], [0.01, -0.02, 1.05]];
    let base = material.evaluate(&f).unwrap();
    let delta = 1e-7;

    for k in 0..3 {
        for l in 0..3 {
            let mut f_plus = f;
            let mut f_minus = f;
            f_plus[k][l] += delta;
            f_minus[k][l] -= delta;
            let p_plus = material.pk1_stress(&f_plus).unwrap();
            let p_minus = material.pk1_stress(&f_minus).unwrap();
            for i in 0..3 {
                for j in 0..3 {
                    let fd = (p_plus[i][j] - p_minus[i][j]) / (2.0 * delta);
                    let analytic = base.tangent[(i * 3 + j, k * 3 + l)];
                    assert_abs_diff_eq!(analytic, fd, epsilon = 1e-4);
                }
            }
        }
    }
    for i in 0..9 {
        for j in 0..9 {
            assert_abs_diff_eq!(base.tangent[(i, j)], base.tangent[(j, i)], epsilon = 1e-9);
        }
    }
}

#[test]
fn neo_hookean_rejects_non_finite_and_non_positive_det_f_without_abs() {
    let material = NeoHookean::new(1000.0, 0.3, ThreeDimensional).unwrap();
    let valid = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(material.evaluate(&valid).is_ok());

    let mut nan_f = valid;
    nan_f[1][2] = f64::NAN;
    assert!(material.evaluate(&nan_f).is_err());
    let mut inf_f = valid;
    inf_f[0][0] = f64::INFINITY;
    assert!(material.evaluate(&inf_f).is_err());

    let singular = [[1.0, 2.0, 3.0], [2.0, 4.0, 6.0], [0.0, 0.0, 1.0]];
    let expected_det = mat_det(singular);
    assert_relative_eq!(expected_det, 0.0, epsilon = 1e-15);
    assert!(material.evaluate(&singular).is_err());
    assert!(material.pk1_stress(&singular).is_err());
    assert!(material.cauchy_stress(&singular).is_err());
    assert!(material.consistent_tangent(&singular).is_err());

    // Orientation reversal has det(F) = -1; it must be rejected without abs masking.
    let reflected = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert_relative_eq!(mat_det(reflected), -1.0, max_relative = 0.0);
    assert!(material.evaluate(&reflected).is_err());

    let tiny = [[1e-5, 0.0, 0.0], [0.0, 1e-5, 0.0], [0.0, 0.0, 1e-5]];
    assert!(mat_det(tiny) <= 1e-14);
    assert!(material.evaluate(&tiny).is_err());

    let just_above = [[1e-4, 0.0, 0.0], [0.0, 1e-4, 0.0], [0.0, 0.0, 2e-4]];
    assert!(mat_det(just_above) > 1e-14);
    assert!(material.evaluate(&just_above).is_ok());
}
