use nalgebra::DMatrix;

use super::{
    ElementResponse, FiniteElement, GaussGeometry, GaussPointData, b_matrix_2d, ke_from_b_and_j,
    validate_2d_compute_inputs,
};
use crate::error::FemError;
use crate::material::ConstitutiveModel;

/// Constant-strain 3-node linear triangle (CST) with 3-point Gauss quadrature.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tri3;

/// Natural-domain derivatives `dN/dxi, dN/deta` for `N = [1-xi-eta, xi, eta]`.
const DSHAPE_NAT: [[f64; 2]; 3] = [[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]];

fn shape_natural(natural: &[f64]) -> Vec<f64> {
    let xi = natural.first().copied().unwrap_or(0.0);
    let eta = natural.get(1).copied().unwrap_or(0.0);
    vec![1.0 - xi - eta, xi, eta]
}

pub(crate) fn gauss_geometry(coords: &[[f64; 3]]) -> Result<Vec<GaussGeometry>, FemError> {
    // 3-point rule on natural triangle with weights summing to natural area 0.5.
    let sixth = 1.0 / 6.0;
    let points = [[4.0 * sixth, sixth], [sixth, 4.0 * sixth], [sixth, sixth]];
    let mut geometry = Vec::with_capacity(points.len());
    for point in points {
        let (b, det_j) = b_matrix_2d(&DSHAPE_NAT, coords)?;
        geometry.push(GaussGeometry {
            local_coords: point.to_vec(),
            weight: sixth,
            det_j,
            shape: shape_natural(&point),
            b,
        });
    }
    Ok(geometry)
}

impl FiniteElement for Tri3 {
    fn dim(&self) -> usize {
        2
    }

    fn n_nodes(&self) -> usize {
        3
    }

    fn compute(
        &self,
        coords: &[[f64; 3]],
        material: &dyn ConstitutiveModel,
    ) -> Result<ElementResponse, FemError> {
        validate_2d_compute_inputs(3, coords, material)?;
        let d_mat = material.tangent();
        let geometry = gauss_geometry(coords)?;
        let mut ke = DMatrix::<f64>::zeros(6, 6);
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
                "Tri3 expects 2 natural coordinates, got {}",
                natural.len()
            )));
        }
        let (b, _) = b_matrix_2d(&DSHAPE_NAT, coords)?;
        Ok(b)
    }

    fn shape_at(&self, natural: &[f64]) -> Vec<f64> {
        shape_natural(natural)
    }
}

#[cfg(test)]
mod tests {
    use super::Tri3;
    use crate::element::{FiniteElement, element_field_at};
    use crate::error::FemError;
    use crate::material::{ConstitutiveModel, ElasticityKind, LinearElastic};
    use approx::assert_abs_diff_eq;

    #[test]
    fn tri3_exact_b_on_arbitrary_triangle() {
        let elem = Tri3;
        let mat = LinearElastic::new(210_000.0, 0.25, ElasticityKind::PlaneStress).unwrap();
        let coords = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.3, 1.5, 0.0]];

        let resp = elem.compute(&coords, &mat).unwrap();
        assert_eq!(resp.gauss.len(), 3);
        assert_eq!(resp.ke.nrows(), 6);
        assert_eq!(resp.ke.ncols(), 6);

        // Natural-domain weights sum to 0.5; sum of w*detJ equals exact area 1.5.
        let sum_w: f64 = resp.gauss.iter().map(|g| g.weight).sum();
        assert_abs_diff_eq!(sum_w, 0.5, epsilon = 1e-14);
        let area: f64 = resp.gauss.iter().map(|g| g.weight * g.det_j).sum();
        assert_abs_diff_eq!(area, 1.5, epsilon = 1e-14);

        // B is constant across Gauss points and satisfies affine reproduction.
        let b0 = elem
            .strain_disp_at(&resp.gauss[0].local_coords, &coords)
            .unwrap();
        assert_eq!(b0.nrows(), 3);
        assert_eq!(b0.ncols(), 6);
        for gp in &resp.gauss {
            assert_abs_diff_eq!(gp.det_j, 2.0 * 1.5, epsilon = 1e-14); // detJ = 2A = 3.0
            assert_eq!(gp.local_coords.len(), 2);
            assert!(gp.strain.iter().all(|&v| v == 0.0));
            assert!(gp.stress.iter().all(|&v| v == 0.0));
            let b = elem.strain_disp_at(&gp.local_coords, &coords).unwrap();
            for i in 0..3 {
                for j in 0..6 {
                    assert_abs_diff_eq!(b[(i, j)], b0[(i, j)], epsilon = 1e-14);
                }
            }

            // Sum N_a = 1 and affine reproduction identities.
            let n = elem.shape_at(&gp.local_coords);
            assert_abs_diff_eq!(n.iter().sum::<f64>(), 1.0, epsilon = 1e-14);

            let mut dndx_sum = 0.0;
            let mut dndy_sum = 0.0;
            let mut dndx_x = 0.0;
            let mut dndx_y = 0.0;
            let mut dndy_x = 0.0;
            let mut dndy_y = 0.0;
            for a in 0..3 {
                let dndx = b[(0, 2 * a)];
                let dndy = b[(1, 2 * a + 1)];
                assert_abs_diff_eq!(b[(2, 2 * a)], dndy, epsilon = 1e-14);
                assert_abs_diff_eq!(b[(2, 2 * a + 1)], dndx, epsilon = 1e-14);
                dndx_sum += dndx;
                dndy_sum += dndy;
                dndx_x += dndx * coords[a][0];
                dndx_y += dndx * coords[a][1];
                dndy_x += dndy * coords[a][0];
                dndy_y += dndy * coords[a][1];
            }
            assert_abs_diff_eq!(dndx_sum, 0.0, epsilon = 1e-14);
            assert_abs_diff_eq!(dndy_sum, 0.0, epsilon = 1e-14);
            assert_abs_diff_eq!(dndx_x, 1.0, epsilon = 1e-14);
            assert_abs_diff_eq!(dndx_y, 0.0, epsilon = 1e-14);
            assert_abs_diff_eq!(dndy_x, 0.0, epsilon = 1e-14);
            assert_abs_diff_eq!(dndy_y, 1.0, epsilon = 1e-14);
        }

        super::super::tests::check_rigid_and_spd(&elem, &coords);
    }

    #[test]
    fn tri3_linear_displacement_exact_strain() {
        let elem = Tri3;
        let mat = LinearElastic::new(100_000.0, 0.3, ElasticityKind::PlaneStrain).unwrap();
        let coords = [[0.2, -0.1, 0.0], [2.3, 0.4, 0.0], [0.7, 1.8, 0.0]];
        // Affine displacement field: u_x = a*x + b*y + c, u_y = d*x + e*y + f
        let (a, b, c, d, e, f) = (0.02, -0.01, 0.5, 0.03, 0.015, -0.2);
        let mut u_e = Vec::new();
        for p in &coords {
            u_e.push(a * p[0] + b * p[1] + c);
            u_e.push(d * p[0] + e * p[1] + f);
        }
        let expected = [a, e, b + d];
        for gp_nat in [[0.2, 0.3], [0.1, 0.6], [0.3, 0.1]] {
            let (strain, stress) = element_field_at(&elem, &coords, &u_e, &gp_nat, &mat).unwrap();
            for i in 0..3 {
                assert_abs_diff_eq!(strain[i], expected[i], epsilon = 1e-13);
            }
            let expected_stress = mat.stress(&expected);
            for i in 0..3 {
                assert_abs_diff_eq!(stress[i], expected_stress[i], epsilon = 1e-9);
            }
        }

        // Degenerate collinear triangle rejected cleanly.
        let deg = [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [2.0, 2.0, 0.0]];
        assert!(matches!(
            elem.compute(&deg, &mat),
            Err(FemError::NegativeJacobian { .. })
        ));
    }
}
