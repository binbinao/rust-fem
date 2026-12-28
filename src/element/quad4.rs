use nalgebra::DMatrix;

use super::{
    ElementResponse, FiniteElement, GaussGeometry, GaussPointData, b_matrix_2d, ke_from_b_and_j,
    validate_2d_compute_inputs,
};
use crate::error::FemError;
use crate::material::ConstitutiveModel;

/// 4-node bilinear quadrilateral (Q4) with 2x2 Gauss-Legendre quadrature.
#[derive(Debug, Clone, Copy, Default)]
pub struct Quad4;

/// Corner signs `(xi_a, eta_a)` for nodes `(-1,-1), (1,-1), (1,1), (-1,1)`.
const NODE_SIGNS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

fn dshape_natural(xi: f64, eta: f64) -> [[f64; 2]; 4] {
    let mut dshape = [[0.0; 2]; 4];
    for (a, &(s_xi, s_eta)) in NODE_SIGNS.iter().enumerate() {
        dshape[a][0] = 0.25 * s_xi * (1.0 + s_eta * eta);
        dshape[a][1] = 0.25 * s_eta * (1.0 + s_xi * xi);
    }
    dshape
}

fn shape_natural(natural: &[f64]) -> Vec<f64> {
    let xi = natural.first().copied().unwrap_or(0.0);
    let eta = natural.get(1).copied().unwrap_or(0.0);
    NODE_SIGNS
        .iter()
        .map(|&(s_xi, s_eta)| 0.25 * (1.0 + s_xi * xi) * (1.0 + s_eta * eta))
        .collect()
}

pub(crate) fn gauss_geometry(coords: &[[f64; 3]]) -> Result<Vec<GaussGeometry>, FemError> {
    validate_corners_positive_jacobian(coords)?;
    let g = 1.0 / 3.0_f64.sqrt();
    let mut geometry = Vec::with_capacity(4);
    for xi in [-g, g] {
        for eta in [-g, g] {
            let (b, det_j) = b_matrix_2d(&dshape_natural(xi, eta), coords)?;
            let local_coords = vec![xi, eta];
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
    Ok(geometry)
}

/// Guard against concave/bowtie quads whose Jacobian becomes non-positive at a
/// natural corner even when `det(J) > 0` at all four `±1/√3` Gauss points.
fn validate_corners_positive_jacobian(coords: &[[f64; 3]]) -> Result<(), FemError> {
    if coords.len() != 4 {
        return Ok(());
    }
    for (xi, eta) in NODE_SIGNS {
        let dnat = dshape_natural(xi, eta);
        let mut j = [[0.0_f64; 2]; 2];
        for (a, d) in dnat.iter().enumerate() {
            for i in 0..2 {
                for k in 0..2 {
                    j[i][k] += d[k] * coords[a][i];
                }
            }
        }
        let det_j = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if !det_j.is_finite() || det_j <= 1e-14 {
            return Err(FemError::NegativeJacobian {
                element_id: 0,
                det_j,
            });
        }
    }
    Ok(())
}

impl FiniteElement for Quad4 {
    fn dim(&self) -> usize {
        2
    }

    fn n_nodes(&self) -> usize {
        4
    }

    fn compute(
        &self,
        coords: &[[f64; 3]],
        material: &dyn ConstitutiveModel,
    ) -> Result<ElementResponse, FemError> {
        validate_2d_compute_inputs(4, coords, material)?;
        let d_mat = material.tangent();
        let geometry = gauss_geometry(coords)?;
        let mut ke = DMatrix::<f64>::zeros(8, 8);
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
        if natural.len() != 2 {
            return Err(FemError::Config(format!(
                "Quad4 expects 2 natural coordinates, got {}",
                natural.len()
            )));
        }
        validate_corners_positive_jacobian(coords)?;
        let (b, _) = b_matrix_2d(&dshape_natural(natural[0], natural[1]), coords)?;
        Ok(b)
    }

    fn shape_at(&self, natural: &[f64]) -> Vec<f64> {
        shape_natural(natural)
    }
}

#[cfg(test)]
mod tests {
    use super::Quad4;
    use crate::element::{FiniteElement, element_field_at};
    use crate::error::FemError;
    use crate::material::{ConstitutiveModel, ElasticityKind, LinearElastic};
    use approx::{assert_abs_diff_eq, assert_relative_eq};

    #[test]
    fn quad4_detj_positive_for_valid_quad_and_negative_for_bowtie() {
        let elem = Quad4;
        let mat = LinearElastic::new(200_000.0, 0.3, ElasticityKind::PlaneStress).unwrap();

        let rect = [
            [0.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
            [3.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
        ];
        let skewed = [
            [0.1, 0.2, 0.0],
            [2.5, -0.1, 0.0],
            [3.0, 2.2, 0.0],
            [0.4, 1.8, 0.0],
        ];
        for coords in [rect, skewed] {
            let resp = elem.compute(&coords, &mat).unwrap();
            assert_eq!(resp.gauss.len(), 4);
            for gp in &resp.gauss {
                assert!(gp.det_j > 0.0);
                assert_abs_diff_eq!(gp.weight, 1.0, epsilon = 1e-15);
            }
            let sum_w: f64 = resp.gauss.iter().map(|g| g.weight).sum();
            assert_abs_diff_eq!(sum_w, 4.0, epsilon = 1e-14);
        }

        // Bowtie quad must fail with NegativeJacobian.
        let bowtie = [
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        assert!(matches!(
            elem.compute(&bowtie, &mat),
            Err(FemError::NegativeJacobian { .. })
        ));
        assert!(elem.strain_disp_at(&[0.0, 0.0], &bowtie).is_err());
    }

    #[test]
    fn quad4_concave_quad_positive_gp_detj_but_negative_corner_rejected() {
        let elem = Quad4;
        let mat = LinearElastic::new(200_000.0, 0.3, ElasticityKind::PlaneStress).unwrap();
        // Concave quad: node 2 = (0.9, 0.9) pulled inside triangle (node0, node1, node3).
        // All four 2x2 Gauss points (±1/sqrt(3)) have detJ ≈ 0.13246, 0.475, 0.45, 1.0 > 0,
        // while natural corner (-1, 1) has detJ = -0.10 < 0.
        let concave = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.9, 0.9, 0.0],
            [0.0, 2.0, 0.0],
        ];
        assert!(matches!(
            elem.compute(&concave, &mat),
            Err(FemError::NegativeJacobian { .. })
        ));
        assert!(matches!(
            elem.strain_disp_at(&[0.0, 0.0], &concave),
            Err(FemError::NegativeJacobian { .. })
        ));
    }

    #[test]
    fn quad4_exact_integration_of_strain_energy() {
        let elem = Quad4;
        let mat = LinearElastic::new(200_000.0, 0.3, ElasticityKind::PlaneStress).unwrap();
        // 2x2 square [0,2] x [0,2].
        let coords = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
        ];
        let resp = elem.compute(&coords, &mat).unwrap();

        let area: f64 = resp.gauss.iter().map(|g| g.weight * g.det_j).sum();
        assert_abs_diff_eq!(area, 4.0, epsilon = 1e-14);

        // Integrate x^2 over [0,2]x[0,2] = 16/3 using N_a at Gauss local_coords.
        let mut int_x2 = 0.0;
        for gp in &resp.gauss {
            let n = elem.shape_at(&gp.local_coords);
            let x_gp: f64 = n.iter().zip(coords.iter()).map(|(na, c)| na * c[0]).sum();
            int_x2 += gp.weight * gp.det_j * x_gp * x_gp;
        }
        assert_abs_diff_eq!(int_x2, 16.0 / 3.0, epsilon = 1e-14);

        // Constant stretch field u_x = a*x, u_y = 0: exact strain and exact strain energy.
        let a = 1e-3;
        let mut u_e = Vec::new();
        for c in &coords {
            u_e.push(a * c[0]);
            u_e.push(0.0);
        }
        let d00 = mat.tangent()[(0, 0)];
        for gp in &resp.gauss {
            let (strain, _stress) =
                element_field_at(&elem, &coords, &u_e, &gp.local_coords, &mat).unwrap();
            assert_abs_diff_eq!(strain[0], a, epsilon = 1e-15);
            assert_abs_diff_eq!(strain[1], 0.0, epsilon = 1e-15);
            assert_abs_diff_eq!(strain[2], 0.0, epsilon = 1e-15);
        }
        // U = 0.5 * D00 * a^2 * Area (plane stress with eps_yy=0, gamma=0).
        let expected_energy = 0.5 * d00 * a * a * 4.0;
        let ke_energy = 0.5
            * nalgebra::DVector::from_column_slice(&u_e)
                .dot(&(&resp.ke * nalgebra::DVector::from_column_slice(&u_e)));
        assert_relative_eq!(ke_energy, expected_energy, max_relative = 1e-13);

        super::super::tests::check_rigid_and_spd(&elem, &coords);
        let skewed = [
            [0.1, 0.2, 0.0],
            [2.5, -0.1, 0.0],
            [3.0, 2.2, 0.0],
            [0.4, 1.8, 0.0],
        ];
        super::super::tests::check_rigid_and_spd(&elem, &skewed);
    }
}
