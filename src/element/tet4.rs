use nalgebra::DMatrix;

use super::{
    ElementResponse, FiniteElement, GaussGeometry, GaussPointData, ke_from_b_and_j,
    validate_3d_compute_inputs,
};
use crate::error::FemError;
use crate::material::ConstitutiveModel;

/// 4-node linear tetrahedron (T4) with 4-point tetrahedral quadrature.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tet4;

const GAUSS_A: f64 = 0.5854101966249685;
const GAUSS_B: f64 = 0.1381966011250105;

fn dshape_natural() -> [[f64; 3]; 4] {
    [
        [-1.0, -1.0, -1.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ]
}

fn shape_natural(natural: &[f64]) -> Vec<f64> {
    let xi = natural.first().copied().unwrap_or(0.0);
    let eta = natural.get(1).copied().unwrap_or(0.0);
    let zeta = natural.get(2).copied().unwrap_or(0.0);
    vec![1.0 - xi - eta - zeta, xi, eta, zeta]
}

pub(crate) fn gauss_geometry(coords: &[[f64; 3]]) -> Result<Vec<GaussGeometry>, FemError> {
    let gps = [
        [GAUSS_A, GAUSS_B, GAUSS_B],
        [GAUSS_B, GAUSS_A, GAUSS_B],
        [GAUSS_B, GAUSS_B, GAUSS_A],
        [GAUSS_B, GAUSS_B, GAUSS_B],
    ];
    let dnat = dshape_natural();
    let mut geometry = Vec::with_capacity(gps.len());
    for point in gps {
        let (b, det_j) = super::b_matrix_3d(&dnat, coords)?;
        geometry.push(GaussGeometry {
            local_coords: point.to_vec(),
            weight: 1.0 / 24.0,
            det_j,
            shape: shape_natural(&point),
            b,
        });
    }
    Ok(geometry)
}

impl FiniteElement for Tet4 {
    fn dim(&self) -> usize {
        3
    }

    fn n_nodes(&self) -> usize {
        4
    }

    fn compute(
        &self,
        coords: &[[f64; 3]],
        material: &dyn ConstitutiveModel,
    ) -> Result<ElementResponse, FemError> {
        validate_3d_compute_inputs(4, coords, material)?;
        let d_mat = material.tangent();
        let geometry = gauss_geometry(coords)?;
        let mut ke = DMatrix::<f64>::zeros(12, 12);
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
                "Tet4 expects 3 natural coordinates, got {}",
                natural.len()
            )));
        }
        let (b, _) = super::b_matrix_3d(&dshape_natural(), coords)?;
        Ok(b)
    }

    fn shape_at(&self, natural: &[f64]) -> Vec<f64> {
        shape_natural(natural)
    }
}

#[cfg(test)]
mod tests {
    use super::Tet4;
    use crate::element::{FiniteElement, element_field_at, element_for_cell};
    use crate::error::FemError;
    use crate::material::{ConstitutiveModel, ElasticityKind, LinearElastic};
    use crate::mesh::CellType;
    use approx::{assert_abs_diff_eq, assert_relative_eq};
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
    fn tet4_unit_cube_volume_and_detj() {
        let elem = Tet4;
        let mat = mat_3d();
        assert_eq!(elem.dim(), 3);
        assert_eq!(elem.n_nodes(), 4);
        let factory = element_for_cell(CellType::Tet4).unwrap();
        assert_eq!(factory.dim(), 3);
        assert_eq!(factory.n_nodes(), 4);

        let coords = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let resp = elem.compute(&coords, &mat).unwrap();
        assert_eq!(resp.gauss.len(), 4);
        assert_eq!(resp.ke.nrows(), 12);
        assert_eq!(resp.ke.ncols(), 12);

        let vol: f64 = resp.gauss.iter().map(|g| g.weight * g.det_j).sum();
        assert_abs_diff_eq!(vol, 1.0 / 6.0, epsilon = 1e-14);

        let mut first_grads: Option<Vec<[f64; 3]>> = None;
        for gp in &resp.gauss {
            assert_abs_diff_eq!(gp.weight, 1.0 / 24.0, epsilon = 1e-15);
            assert_abs_diff_eq!(gp.det_j, 1.0, epsilon = 1e-14);
            for &s in gp.strain.iter().chain(&gp.stress) {
                assert_abs_diff_eq!(s, 0.0, epsilon = 1e-15);
            }

            let b = elem.strain_disp_at(&gp.local_coords, &coords).unwrap();
            assert_eq!(b.nrows(), 6);
            assert_eq!(b.ncols(), 12);
            let mut grads = Vec::with_capacity(4);
            for a in 0..4 {
                grads.push([b[(0, 3 * a)], b[(1, 3 * a + 1)], b[(2, 3 * a + 2)]]);
            }
            for i in 0..3 {
                let sum: f64 = grads.iter().map(|g| g[i]).sum();
                assert_abs_diff_eq!(sum, 0.0, epsilon = 1e-14);
            }
            assert_abs_diff_eq!(grads[0][0], -1.0, epsilon = 1e-14);
            assert_abs_diff_eq!(grads[1][0], 1.0, epsilon = 1e-14);
            assert_abs_diff_eq!(grads[2][1], 1.0, epsilon = 1e-14);
            assert_abs_diff_eq!(grads[3][2], 1.0, epsilon = 1e-14);

            if let Some(ref prev) = first_grads {
                for (g1, g2) in prev.iter().zip(&grads) {
                    for k in 0..3 {
                        assert_abs_diff_eq!(g1[k], g2[k], epsilon = 1e-14);
                    }
                }
            } else {
                first_grads = Some(grads);
            }

            let n = elem.shape_at(&gp.local_coords);
            assert_abs_diff_eq!(n.iter().sum::<f64>(), 1.0, epsilon = 1e-14);
        }

        let mat_2d = LinearElastic::new(200_000.0, 0.3, ElasticityKind::PlaneStress).unwrap();
        assert!(matches!(
            elem.compute(&coords, &mat_2d),
            Err(FemError::Config(_))
        ));
        assert!(elem.compute(&coords[..3], &mat).is_err());
        assert!(elem.strain_disp_at(&[0.2, 0.3], &coords).is_err());
        assert!(elem.strain_disp_at(&[0.2, 0.3, 0.1], &coords[..3]).is_err());
    }

    #[test]
    fn tet4_inverted_orientation_returns_negative_jacobian() {
        let elem = Tet4;
        let mat = mat_3d();
        let inverted = [
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        assert!(matches!(
            elem.compute(&inverted, &mat),
            Err(FemError::NegativeJacobian { .. })
        ));
        assert!(matches!(
            elem.strain_disp_at(&[0.1, 0.1, 0.1], &inverted),
            Err(FemError::NegativeJacobian { .. })
        ));
    }

    #[test]
    fn tet4_rigid_body_and_ke_spd() {
        let elem = Tet4;
        check_tet4_rigid_and_spd(
            &elem,
            &[
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
        );
        let skewed = [
            [0.1, -0.2, 0.05],
            [1.3, 0.1, -0.1],
            [-0.2, 1.1, 0.2],
            [0.15, -0.1, 1.4],
        ];
        check_tet4_rigid_and_spd(&elem, &skewed);
    }

    fn check_tet4_rigid_and_spd(elem: &dyn FiniteElement, coords: &[[f64; 3]]) {
        let mat = mat_3d();
        let resp = elem.compute(coords, &mat).unwrap();
        let ke = &resp.ke;
        assert!(ke_symmetry_rel(ke) < 1e-13, "Tet4 Ke not symmetric");

        let c = [
            coords.iter().map(|p| p[0]).sum::<f64>() / 4.0,
            coords.iter().map(|p| p[1]).sum::<f64>() / 4.0,
            coords.iter().map(|p| p[2]).sum::<f64>() / 4.0,
        ];
        let t = [0.013, -0.021, 0.017];
        let omega = [0.002, -0.003, 0.004];

        for mode in 0..3 {
            let mut u = Vec::with_capacity(12);
            for p in coords {
                let dx = p[0] - c[0];
                let dy = p[1] - c[1];
                let dz = p[2] - c[2];
                let rx = omega[1] * dz - omega[2] * dy;
                let ry = omega[2] * dx - omega[0] * dz;
                let rz = omega[0] * dy - omega[1] * dx;
                u.push(if mode == 1 { 0.0 } else { t[0] } + if mode == 0 { 0.0 } else { rx });
                u.push(if mode == 1 { 0.0 } else { t[1] } + if mode == 0 { 0.0 } else { ry });
                u.push(if mode == 1 { 0.0 } else { t[2] } + if mode == 0 { 0.0 } else { rz });
            }
            let u_vec = DVector::from_column_slice(&u);
            for gp in &resp.gauss {
                let (strain, stress) =
                    element_field_at(elem, coords, &u, &gp.local_coords, &mat).unwrap();
                assert_eq!(strain.len(), 6);
                assert_eq!(stress.len(), 6);
                for &e in &strain {
                    assert!(e.abs() < 1e-12, "Tet4 rigid strain {e}");
                }
                for &s in &stress {
                    assert!(s.abs() < 1e-6, "Tet4 rigid stress {s}");
                }
            }
            let force = ke * &u_vec;
            let ratio = force.norm() / (ke.norm() * u_vec.norm());
            assert!(ratio < 1e-12, "Tet4 rigid force ratio {ratio}");
        }

        let m: Matrix3<f64> = Matrix3::new(
            0.01, -0.004, 0.003, 0.002, -0.007, 0.005, -0.001, 0.006, 0.008,
        );
        let eps_full = 0.5 * (m + m.transpose());
        let expected_voigt = [
            eps_full[(0, 0)],
            eps_full[(1, 1)],
            eps_full[(2, 2)],
            2.0 * eps_full[(0, 1)],
            2.0 * eps_full[(1, 2)],
            2.0 * eps_full[(0, 2)],
        ];
        let mut u_lin = Vec::with_capacity(12);
        for p in coords {
            u_lin.push(m[(0, 0)] * p[0] + m[(0, 1)] * p[1] + m[(0, 2)] * p[2]);
            u_lin.push(m[(1, 0)] * p[0] + m[(1, 1)] * p[1] + m[(1, 2)] * p[2]);
            u_lin.push(m[(2, 0)] * p[0] + m[(2, 1)] * p[1] + m[(2, 2)] * p[2]);
        }
        let resp_lin = elem
            .compute_with_displacement(coords, &u_lin, &mat)
            .unwrap();
        for gp in &resp_lin.gauss {
            for (i, &exp) in expected_voigt.iter().enumerate() {
                assert_abs_diff_eq!(gp.strain[i], exp, epsilon = 1e-13);
            }
        }

        let u_nonrigid = [
            0.011, -0.007, 0.013, -0.004, 0.019, -0.006, 0.008, 0.005, -0.017, -0.012, -0.009,
            0.021,
        ];
        let u_vec = DVector::from_column_slice(&u_nonrigid);
        let ke_energy = 0.5 * u_vec.dot(&(ke * &u_vec));
        assert!(ke_energy > 0.0);
        let gp_energy: f64 = resp_lin
            .gauss
            .iter()
            .map(|gp| {
                let b = elem.strain_disp_at(&gp.local_coords, coords).unwrap();
                let eps = b * &u_vec;
                let eps_vec: Vec<f64> = eps.iter().copied().collect();
                let sig = mat.stress(&eps_vec);
                let s_dvec = DVector::from_column_slice(&sig);
                0.5 * eps.dot(&s_dvec) * gp.weight * gp.det_j
            })
            .sum();
        assert_relative_eq!(ke_energy, gp_energy, max_relative = 1e-13);
        assert_eq!(mat.strain_dim(), 6);
    }
}
