use nalgebra::DMatrix;

use super::{
    ElementResponse, FiniteElement, GaussGeometry, GaussPointData, ke_from_b_and_j,
    validate_3d_compute_inputs,
};
use crate::error::FemError;
use crate::material::ConstitutiveModel;

/// 8-node trilinear hexahedron (H8) with 2x2x2 Gauss-Legendre quadrature.
#[derive(Debug, Clone, Copy, Default)]
pub struct Hex8;

/// Corner signs `(xi_a, eta_a, zeta_a)` for Hex8 standard node ordering.
const NODE_SIGNS: [(f64, f64, f64); 8] = [
    (-1.0, -1.0, -1.0),
    (1.0, -1.0, -1.0),
    (1.0, 1.0, -1.0),
    (-1.0, 1.0, -1.0),
    (-1.0, -1.0, 1.0),
    (1.0, -1.0, 1.0),
    (1.0, 1.0, 1.0),
    (-1.0, 1.0, 1.0),
];

fn dshape_natural(xi: f64, eta: f64, zeta: f64) -> [[f64; 3]; 8] {
    let mut dshape = [[0.0; 3]; 8];
    for (a, &(s_xi, s_eta, s_zeta)) in NODE_SIGNS.iter().enumerate() {
        dshape[a][0] = 0.125 * s_xi * (1.0 + s_eta * eta) * (1.0 + s_zeta * zeta);
        dshape[a][1] = 0.125 * s_eta * (1.0 + s_xi * xi) * (1.0 + s_zeta * zeta);
        dshape[a][2] = 0.125 * s_zeta * (1.0 + s_xi * xi) * (1.0 + s_eta * eta);
    }
    dshape
}

fn shape_natural(natural: &[f64]) -> Vec<f64> {
    let xi = natural.first().copied().unwrap_or(0.0);
    let eta = natural.get(1).copied().unwrap_or(0.0);
    let zeta = natural.get(2).copied().unwrap_or(0.0);
    NODE_SIGNS
        .iter()
        .map(|&(s_xi, s_eta, s_zeta)| {
            0.125 * (1.0 + s_xi * xi) * (1.0 + s_eta * eta) * (1.0 + s_zeta * zeta)
        })
        .collect()
}

pub(crate) fn gauss_geometry(coords: &[[f64; 3]]) -> Result<Vec<GaussGeometry>, FemError> {
    let g = 1.0 / 3.0_f64.sqrt();
    let mut geometry = Vec::with_capacity(8);
    for xi in [-g, g] {
        for eta in [-g, g] {
            for zeta in [-g, g] {
                let (b, det_j) = super::b_matrix_3d(&dshape_natural(xi, eta, zeta), coords)?;
                let local_coords = vec![xi, eta, zeta];
                let shape = shape_natural(&local_coords);
                geometry.push(GaussGeometry {
                    local_coords,
                    weight: 1.0,
                    det_j,
                    shape,
                    b,
                });
            }
        }
    }
    Ok(geometry)
}

impl FiniteElement for Hex8 {
    fn dim(&self) -> usize {
        3
    }

    fn n_nodes(&self) -> usize {
        8
    }

    fn compute(
        &self,
        coords: &[[f64; 3]],
        material: &dyn ConstitutiveModel,
    ) -> Result<ElementResponse, FemError> {
        validate_3d_compute_inputs(8, coords, material)?;
        let d_mat = material.tangent();
        let geometry = gauss_geometry(coords)?;
        let mut ke = DMatrix::<f64>::zeros(24, 24);
        let mut gauss = Vec::with_capacity(geometry.len());
        for gp in geometry {
            ke += ke_from_b_and_j(&gp.b, &d_mat, gp.det_j, gp.weight);
            gauss.push(GaussPointData {
                local_coords: gp.local_coords,
                weight: gp.weight,
                det_j: gp.det_j,
                strain: vec![0.0; material.strain_dim()],
                stress: vec![0.0; material.strain_dim()],
            });
        }
        Ok(ElementResponse { ke, gauss })
    }

    fn strain_disp_at(
        &self,
        natural: &[f64],
        coords: &[[f64; 3]],
    ) -> Result<DMatrix<f64>, FemError> {
        if natural.len() != 3 {
            return Err(FemError::Config(format!(
                "Hex8 expects 3 natural coordinates, got {}",
                natural.len()
            )));
        }
        let (b, _) =
            super::b_matrix_3d(&dshape_natural(natural[0], natural[1], natural[2]), coords)?;
        Ok(b)
    }

    fn shape_at(&self, natural: &[f64]) -> Vec<f64> {
        shape_natural(natural)
    }
}

#[cfg(test)]
mod tests {
    use super::Hex8;
    use crate::element::{FiniteElement, element_field_at, element_for_cell};
    use crate::error::FemError;
    use crate::material::{ElasticityKind, LinearElastic};
    use crate::mesh::CellType;
    use approx::assert_abs_diff_eq;
    use nalgebra::{DVector, Matrix3};

    fn mat_3d() -> LinearElastic {
        LinearElastic::new(200_000.0, 0.3, ElasticityKind::ThreeDimensional).unwrap()
    }

    fn ke_symmetry_rel(ke: &nalgebra::DMatrix<f64>) -> f64 {
        let diff = ke - ke.transpose();
        let max_diff = diff.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
        let max_val = ke.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
        max_diff / max_val
    }

    #[test]
    fn hex8_unit_cube_volume_and_jacobian() {
        let elem = Hex8;
        let mat = mat_3d();
        assert_eq!(elem.dim(), 3);
        assert_eq!(elem.n_nodes(), 8);
        let factory = element_for_cell(CellType::Hex8).unwrap();
        assert_eq!(factory.dim(), 3);
        assert_eq!(factory.n_nodes(), 8);

        // [0, 2]^3 in Hex8 node order.
        let coords = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
            [0.0, 0.0, 2.0],
            [2.0, 0.0, 2.0],
            [2.0, 2.0, 2.0],
            [0.0, 2.0, 2.0],
        ];
        let resp = elem.compute(&coords, &mat).unwrap();
        assert_eq!(resp.gauss.len(), 8);
        assert_eq!(resp.ke.nrows(), 24);
        assert_eq!(resp.ke.ncols(), 24);

        let vol: f64 = resp.gauss.iter().map(|g| g.weight * g.det_j).sum();
        assert_abs_diff_eq!(vol, 8.0, epsilon = 1e-14);

        let m: Matrix3<f64> = Matrix3::new(
            0.012, -0.004, 0.007, 0.003, -0.009, 0.005, -0.002, 0.006, 0.011,
        );
        let c = [-0.03, 0.02, 0.015];
        let eps = 0.5 * (m + m.transpose());
        let expected_voigt = [
            eps[(0, 0)],
            eps[(1, 1)],
            eps[(2, 2)],
            2.0 * eps[(0, 1)],
            2.0 * eps[(1, 2)],
            2.0 * eps[(0, 2)],
        ];

        let mut u_e = Vec::with_capacity(24);
        for p in &coords {
            for i in 0..3 {
                u_e.push(m[(i, 0)] * p[0] + m[(i, 1)] * p[1] + m[(i, 2)] * p[2] + c[i]);
            }
        }

        let resp_u = elem.compute_with_displacement(&coords, &u_e, &mat).unwrap();
        for gp in &resp_u.gauss {
            assert_abs_diff_eq!(gp.weight, 1.0, epsilon = 1e-15);
            assert_abs_diff_eq!(gp.det_j, 1.0, epsilon = 1e-14);
            assert_eq!(gp.local_coords.len(), 3);
            let b = elem.strain_disp_at(&gp.local_coords, &coords).unwrap();
            assert_eq!(b.nrows(), 6);
            assert_eq!(b.ncols(), 24);
            for (i, &exp) in expected_voigt.iter().enumerate() {
                assert_abs_diff_eq!(gp.strain[i], exp, epsilon = 1e-14);
            }
        }

        for gp in &resp.gauss {
            for &s in &gp.strain {
                assert_abs_diff_eq!(s, 0.0, epsilon = 1e-15);
            }
            let (strain, _stress) =
                element_field_at(&elem, &coords, &u_e, &gp.local_coords, &mat).unwrap();
            for i in 0..6 {
                assert_abs_diff_eq!(strain[i], expected_voigt[i], epsilon = 1e-14);
            }
            let n = elem.shape_at(&gp.local_coords);
            assert_eq!(n.len(), 8);
            assert_abs_diff_eq!(n.iter().sum::<f64>(), 1.0, epsilon = 1e-14);
        }

        let mat_2d = LinearElastic::new(200_000.0, 0.3, ElasticityKind::PlaneStress).unwrap();
        assert!(matches!(
            elem.compute(&coords, &mat_2d),
            Err(FemError::Config(_))
        ));
        assert!(elem.compute(&coords[..7], &mat).is_err());
        assert!(elem.strain_disp_at(&[0.1, 0.2], &coords).is_err());
        assert!(elem.strain_disp_at(&[0.1, 0.2, 0.3], &coords[..7]).is_err());
    }

    #[test]
    fn hex8_skewed_cube_rigid_body_zero_strain() {
        let elem = Hex8;
        let mat = mat_3d();
        let coords = [
            [0.0, 0.0, 0.0],
            [1.1, -0.1, 0.05],
            [1.2, 1.0, -0.08],
            [-0.05, 0.95, 0.1],
            [0.1, 0.05, 1.05],
            [1.05, -0.05, 1.15],
            [1.2, 1.1, 1.0],
            [-0.1, 1.05, 0.95],
        ];
        let resp = elem.compute(&coords, &mat).unwrap();
        let ke = &resp.ke;
        assert!(ke_symmetry_rel(ke) < 1e-13);

        let t = [0.013, -0.021, 0.017];
        let mut u_trans = Vec::with_capacity(24);
        for _ in 0..8 {
            u_trans.extend_from_slice(&t);
        }
        let u_trans_vec = DVector::from_column_slice(&u_trans);
        for gp in &resp.gauss {
            let (strain, _) =
                element_field_at(&elem, &coords, &u_trans, &gp.local_coords, &mat).unwrap();
            for &e in &strain {
                assert!(e.abs() < 1e-12, "translation strain {e}");
            }
        }
        let f_t = ke * &u_trans_vec;
        assert!(f_t.norm() / (ke.norm() * u_trans_vec.norm()) < 1e-12);

        let x0 = [0.5, 0.5, 0.5];
        let omega = [0.002, -0.003, 0.004];
        let mut u_rot = Vec::with_capacity(24);
        for p in &coords {
            let dx = p[0] - x0[0];
            let dy = p[1] - x0[1];
            let dz = p[2] - x0[2];
            u_rot.push(omega[1] * dz - omega[2] * dy);
            u_rot.push(omega[2] * dx - omega[0] * dz);
            u_rot.push(omega[0] * dy - omega[1] * dx);
        }
        let u_rot_vec = DVector::from_column_slice(&u_rot);
        for gp in &resp.gauss {
            let (strain, stress) =
                element_field_at(&elem, &coords, &u_rot, &gp.local_coords, &mat).unwrap();
            for &e in &strain {
                assert!(e.abs() < 1e-12, "rotation strain {e}");
            }
            for &s in &stress {
                assert!(s.abs() < 1e-6, "rotation stress {s}");
            }
        }
        let f_r = ke * &u_rot_vec;
        assert!(f_r.norm() / (ke.norm() * u_rot_vec.norm()) < 1e-12);

        assert_ke_spd_nonrigid(&elem, &coords);
    }

    #[test]
    fn hex8_ke_symmetric_and_spd_on_nonrigid_modes() {
        let elem = Hex8;
        let cube = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        assert_ke_spd_nonrigid(&elem, &cube);
        assert!(matches!(
            elem.compute(
                &[
                    [0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [1.0, 1.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0],
                    [0.0, 1.0, 1.0],
                    [1.0, 1.0, 1.0],
                    [1.0, 0.0, 1.0],
                ],
                &mat_3d()
            ),
            Err(FemError::NegativeJacobian { .. })
        ));
    }

    fn assert_ke_spd_nonrigid(elem: &dyn FiniteElement, coords: &[[f64; 3]]) {
        let mat = mat_3d();
        let ke = elem.compute(coords, &mat).unwrap().ke;
        assert!(ke_symmetry_rel(&ke) < 1e-13);
        let u_nonrigid = [
            0.011, -0.007, 0.013, -0.004, 0.019, -0.006, 0.008, 0.005, -0.017, -0.012, -0.009,
            0.021, 0.003, -0.014, 0.009, -0.016, 0.004, 0.018, 0.007, 0.012, -0.011, -0.005, 0.015,
            -0.003,
        ];
        let u_vec = DVector::from_column_slice(&u_nonrigid);
        assert!(u_vec.dot(&(&ke * &u_vec)) > 0.0);
        for seed in 0..6 {
            let mut v = Vec::with_capacity(24);
            for i in 0..24 {
                v.push((((seed * 31 + i * 17 + 5) % 23) as f64 - 11.0) * 1e-3);
            }
            let dv = DVector::from_column_slice(&v);
            assert!(dv.dot(&(&ke * &dv)) > 0.0);
        }
    }
}
