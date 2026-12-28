use nalgebra::{DMatrix, DVector, Matrix2, Matrix3, Vector2, Vector3};

use crate::error::FemError;
use crate::material::ConstitutiveModel;
use crate::mesh::CellType;

pub mod hex8;
pub mod quad4;
pub mod shell_quad4;
pub mod tet4;
pub mod tri3;

pub use hex8::Hex8;
pub use quad4::Quad4;
pub use shell_quad4::{ShellElementResponse, ShellFrame, ShellGaussPointData, ShellQuad4};
pub use tet4::Tet4;
pub use tri3::Tri3;

/// Per-Gauss-point integration and field data.
///
/// `det_j` stores the positive determinant `det(J)` of the isoparametric map
/// from the element's natural domain (area `0.5` for `Tri3`, `4.0` for `Quad4`),
/// so physical integration sums `weight * det_j` directly.
#[derive(Debug, Clone, PartialEq)]
pub struct GaussPointData {
    /// Natural coordinates of this Gauss point.
    pub local_coords: Vec<f64>,
    /// Quadrature weight in the natural domain.
    pub weight: f64,
    /// Positive Jacobian determinant `det(J)` at this Gauss point.
    pub det_j: f64,
    /// Voigt strain: 2D `[eps_xx, eps_yy, gamma_xy]` or 3D
    /// `[eps_xx, eps_yy, eps_zz, gamma_xy, gamma_yz, gamma_zx]` (zeros from `compute`).
    pub strain: Vec<f64>,
    /// Cauchy stress: 2D `[sigma_xx, sigma_yy, tau_xy]` or 3D
    /// `[sigma_xx, sigma_yy, sigma_zz, tau_xy, tau_yz, tau_zx]` (zeros from `compute`).
    pub stress: Vec<f64>,
}

/// Element-level stiffness matrix and Gauss-point data.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementResponse {
    pub ke: DMatrix<f64>,
    pub gauss: Vec<GaussPointData>,
}

/// Finite element formulation interface.
///
/// Displacement vectors `u_e` are node-interleaved: `[u_x0, u_y0, u_x1, u_y1, ...]`.
pub trait FiniteElement: Sync {
    /// Spatial / parametric dimension of the element (2 for 2D elements, 3 for 3D).
    fn dim(&self) -> usize;

    /// Number of nodes of the element.
    fn n_nodes(&self) -> usize;

    /// Compute element stiffness `Ke` and Gauss-point quadrature geometry.
    ///
    /// Because nodal displacements are not supplied, `gauss[i].strain` and
    /// `gauss[i].stress` are initialized to zeros; use
    /// [`element_field_at`] or [`FiniteElement::compute_with_displacement`]
    /// to recover strains and stresses for a displacement vector `u_e`.
    fn compute(
        &self,
        coords: &[[f64; 3]],
        material: &dyn ConstitutiveModel,
    ) -> Result<ElementResponse, FemError>;

    /// Voigt strain-displacement matrix `B` (`3 x (2*n_nodes)` for 2D, `6 x (3*n_nodes)` for 3D) at `natural`.
    fn strain_disp_at(
        &self,
        natural: &[f64],
        coords: &[[f64; 3]],
    ) -> Result<DMatrix<f64>, FemError>;

    /// Shape functions evaluated at natural coordinates `natural`.
    fn shape_at(&self, natural: &[f64]) -> Vec<f64>;

    /// Compute `Ke` and populate Gauss-point strains and stresses for `u_e`.
    fn compute_with_displacement(
        &self,
        coords: &[[f64; 3]],
        u_e: &[f64],
        material: &dyn ConstitutiveModel,
    ) -> Result<ElementResponse, FemError> {
        let mut resp = self.compute(coords, material)?;
        validate_u_and_material(self.n_nodes(), self.dim(), u_e, material)?;
        for gp in &mut resp.gauss {
            let b = self.strain_disp_at(&gp.local_coords, coords)?;
            let u_vec = DVector::from_column_slice(u_e);
            let strain: Vec<f64> = (b * u_vec).iter().copied().collect();
            let stress = material.stress(&strain);
            gp.strain = strain;
            gp.stress = stress;
        }
        Ok(resp)
    }
}

/// Recover Voigt `(strain, stress)` at natural coordinate `natural` for displacement `u_e`.
pub fn element_field_at(
    elem: &dyn FiniteElement,
    coords: &[[f64; 3]],
    u_e: &[f64],
    natural: &[f64],
    material: &dyn ConstitutiveModel,
) -> Result<(Vec<f64>, Vec<f64>), FemError> {
    if natural.len() != elem.dim() {
        return Err(FemError::Config(format!(
            "expected {} natural coordinates, got {}",
            elem.dim(),
            natural.len()
        )));
    }
    validate_u_and_material(elem.n_nodes(), elem.dim(), u_e, material)?;
    if coords.len() != elem.n_nodes() {
        return Err(FemError::Mesh(format!(
            "expected {} node coordinates, got {}",
            elem.n_nodes(),
            coords.len()
        )));
    }
    // Compute B (which also checks det(J) > 1e-14 at `natural`) before multiplying.
    let b = elem.strain_disp_at(natural, coords)?;
    let u_vec = DVector::from_column_slice(u_e);
    let strain_vec = b * u_vec;
    let strain: Vec<f64> = strain_vec.iter().copied().collect();
    let stress = material.stress(&strain);
    Ok((strain, stress))
}

/// Construct a boxed `FiniteElement` for a supported cell topology.
pub fn element_for_cell(cell_type: CellType) -> Result<Box<dyn FiniteElement>, FemError> {
    match cell_type {
        CellType::Tri3 => Ok(Box::new(Tri3)),
        CellType::Quad4 => Ok(Box::new(Quad4)),
        CellType::Tet4 => Ok(Box::new(Tet4)),
        CellType::Hex8 => Ok(Box::new(Hex8)),
        _ => Err(FemError::Mesh(format!(
            "unsupported cell type {:?}",
            cell_type
        ))),
    }
}

/// Geometry-only Gauss-point precomputation produced from one element's
/// natural quadrature rule and physical node coordinates.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GaussGeometry {
    pub local_coords: Vec<f64>,
    pub weight: f64,
    pub det_j: f64,
    pub shape: Vec<f64>,
    pub b: DMatrix<f64>,
}

/// Build geometry-only Gauss-point data for a supported domain element.
///
/// This is the single source of quadrature points, weights, shape functions,
/// `B` matrices and `det(J)` used by both element stiffness assembly and the
/// shared [`crate::workspace::FemWorkspace`](crate::workspace::FemWorkspace)
/// precomputation. Jacobian checks reject `det_j <= 1e-14` (never masked with
/// `abs`).
pub(crate) fn element_gauss_geometry(
    cell_type: CellType,
    coords: &[[f64; 3]],
) -> Result<Vec<GaussGeometry>, FemError> {
    match cell_type {
        CellType::Tri3 => tri3::gauss_geometry(coords),
        CellType::Quad4 => quad4::gauss_geometry(coords),
        CellType::Tet4 => tet4::gauss_geometry(coords),
        CellType::Hex8 => hex8::gauss_geometry(coords),
        _ => Err(FemError::Mesh(format!(
            "unsupported cell type {:?}",
            cell_type
        ))),
    }
}

pub(crate) fn validate_u_and_material(
    n_nodes: usize,
    dim: usize,
    u_e: &[f64],
    material: &dyn ConstitutiveModel,
) -> Result<(), FemError> {
    let expected_strain_dim = if dim == 3 { 6 } else { 3 };
    if material.strain_dim() != expected_strain_dim {
        return Err(FemError::Config(format!(
            "{dim}D element requires {dim}D constitutive model (strain_dim = {expected_strain_dim})"
        )));
    }
    if u_e.len() != dim * n_nodes {
        return Err(FemError::Config(format!(
            "expected displacement length {}, got {}",
            dim * n_nodes,
            u_e.len()
        )));
    }
    Ok(())
}

/// Validate 2D coordinates and compute physical gradients `dN/dx, dN/dy` from
/// natural derivatives `dN/dxi, dN/deta` via `grad_x = J^{-T} grad_natural`,
/// where `J[(i, j)] = sum_a dN_a/dxi_j * x_{a, i}`.
pub(crate) fn physical_gradients_2d(
    dshape_nat: &[[f64; 2]],
    coords: &[[f64; 3]],
) -> Result<(Vec<[f64; 2]>, f64), FemError> {
    if coords.len() != dshape_nat.len() {
        return Err(FemError::Mesh(format!(
            "expected {} node coordinates, got {}",
            dshape_nat.len(),
            coords.len()
        )));
    }
    let mut j = Matrix2::<f64>::zeros();
    for (a, dnat) in dshape_nat.iter().enumerate() {
        for i in 0..2 {
            for k in 0..2 {
                j[(i, k)] += dnat[k] * coords[a][i];
            }
        }
    }
    let det_j = j[(0, 0)] * j[(1, 1)] - j[(0, 1)] * j[(1, 0)];
    if !det_j.is_finite() || det_j <= 1e-14 {
        return Err(FemError::NegativeJacobian {
            element_id: 0,
            det_j,
        });
    }
    let inv_j_t = j
        .try_inverse()
        .ok_or(FemError::NegativeJacobian {
            element_id: 0,
            det_j,
        })?
        .transpose();

    let mut grads = Vec::with_capacity(dshape_nat.len());
    for dnat in dshape_nat {
        let g = inv_j_t * Vector2::new(dnat[0], dnat[1]);
        grads.push([g[0], g[1]]);
    }
    Ok((grads, det_j))
}

pub(crate) fn ke_from_b_and_j(
    b: &DMatrix<f64>,
    d_mat: &DMatrix<f64>,
    det_j: f64,
    weight: f64,
) -> DMatrix<f64> {
    b.transpose() * d_mat * b * (weight * det_j)
}

pub(crate) fn physical_gradients_3d(
    dshape_nat: &[[f64; 3]],
    coords: &[[f64; 3]],
) -> Result<(Vec<[f64; 3]>, f64), FemError> {
    if coords.len() != dshape_nat.len() {
        return Err(FemError::Mesh(format!(
            "expected {} node coordinates, got {}",
            dshape_nat.len(),
            coords.len()
        )));
    }
    let mut j = Matrix3::<f64>::zeros();
    for (a, dnat) in dshape_nat.iter().enumerate() {
        for i in 0..3 {
            for k in 0..3 {
                j[(i, k)] += dnat[k] * coords[a][i];
            }
        }
    }
    let det_j = j.determinant();
    if !det_j.is_finite() || det_j <= 1e-14 {
        return Err(FemError::NegativeJacobian {
            element_id: 0,
            det_j,
        });
    }
    let inv_j_t = j
        .try_inverse()
        .ok_or(FemError::NegativeJacobian {
            element_id: 0,
            det_j,
        })?
        .transpose();

    let mut grads = Vec::with_capacity(dshape_nat.len());
    for dnat in dshape_nat {
        let g = inv_j_t * Vector3::new(dnat[0], dnat[1], dnat[2]);
        grads.push([g[0], g[1], g[2]]);
    }
    Ok((grads, det_j))
}

pub(crate) fn b_matrix_3d(
    dshape_nat: &[[f64; 3]],
    coords: &[[f64; 3]],
) -> Result<(DMatrix<f64>, f64), FemError> {
    let (grads, det_j) = physical_gradients_3d(dshape_nat, coords)?;
    let mut b = DMatrix::<f64>::zeros(6, 3 * dshape_nat.len());
    for (a, g) in grads.iter().enumerate() {
        b[(0, 3 * a)] = g[0];
        b[(1, 3 * a + 1)] = g[1];
        b[(2, 3 * a + 2)] = g[2];
        b[(3, 3 * a)] = g[1];
        b[(3, 3 * a + 1)] = g[0];
        b[(4, 3 * a + 1)] = g[2];
        b[(4, 3 * a + 2)] = g[1];
        b[(5, 3 * a)] = g[2];
        b[(5, 3 * a + 2)] = g[0];
    }
    Ok((b, det_j))
}

pub(crate) fn validate_3d_compute_inputs(
    n_nodes: usize,
    coords: &[[f64; 3]],
    material: &dyn ConstitutiveModel,
) -> Result<(), FemError> {
    if coords.len() != n_nodes {
        return Err(FemError::Mesh(format!(
            "expected {n_nodes} node coordinates, got {}",
            coords.len()
        )));
    }
    if material.strain_dim() != 6 {
        return Err(FemError::Config(
            "3D element requires 3D constitutive model".into(),
        ));
    }
    Ok(())
}

pub(crate) fn b_matrix_2d(
    dshape_nat: &[[f64; 2]],
    coords: &[[f64; 3]],
) -> Result<(DMatrix<f64>, f64), FemError> {
    let (grads, det_j) = physical_gradients_2d(dshape_nat, coords)?;
    let mut b = DMatrix::<f64>::zeros(3, 2 * dshape_nat.len());
    for (a, g) in grads.iter().enumerate() {
        b[(0, 2 * a)] = g[0];
        b[(1, 2 * a + 1)] = g[1];
        b[(2, 2 * a)] = g[1];
        b[(2, 2 * a + 1)] = g[0];
    }
    Ok((b, det_j))
}

pub(crate) fn validate_2d_compute_inputs(
    n_nodes: usize,
    coords: &[[f64; 3]],
    material: &dyn ConstitutiveModel,
) -> Result<(), FemError> {
    if coords.len() != n_nodes {
        return Err(FemError::Mesh(format!(
            "expected {n_nodes} node coordinates, got {}",
            coords.len()
        )));
    }
    if material.strain_dim() != 3 {
        return Err(FemError::Config(
            "2D element requires 2D constitutive model".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::error::FemError;
    use crate::material::{ConstitutiveModel, ElasticityKind, LinearElastic};
    use crate::mesh::CellType;
    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use nalgebra::DVector;

    fn plane_stress() -> LinearElastic {
        LinearElastic::new(200_000.0, 0.3, ElasticityKind::PlaneStress).unwrap()
    }

    fn ke_symmetry_rel(ke: &nalgebra::DMatrix<f64>) -> f64 {
        let diff = ke - ke.transpose();
        let max_diff = diff.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
        let max_val = ke.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
        max_diff / max_val
    }

    pub(crate) fn check_rigid_and_spd(elem: &dyn FiniteElement, coords: &[[f64; 3]]) {
        let mat = plane_stress();
        let resp = elem.compute(coords, &mat).unwrap();
        let ke = &resp.ke;
        let ndof = elem.dim() * elem.n_nodes();
        assert_eq!(ke.nrows(), ndof);
        assert_eq!(ke.ncols(), ndof);

        assert!(ke_symmetry_rel(ke) < 1e-13, "Ke not symmetric");

        let cx: f64 = coords.iter().map(|c| c[0]).sum::<f64>() / elem.n_nodes() as f64;
        let cy: f64 = coords.iter().map(|c| c[1]).sum::<f64>() / elem.n_nodes() as f64;
        let omega = 1e-3;

        // Rigid translations.
        for (tx, ty) in [(0.125, -0.3), (-0.4, 0.05)] {
            let mut u = Vec::with_capacity(ndof);
            for _ in 0..elem.n_nodes() {
                u.push(tx);
                u.push(ty);
            }
            let u_vec = DVector::from_column_slice(&u);
            for gp in &resp.gauss {
                let (strain, _stress) =
                    element_field_at(elem, coords, &u, &gp.local_coords, &mat).unwrap();
                for &e in &strain {
                    assert!(e.abs() < 1e-12, "translation strain too large: {e}");
                }
            }
            let force = ke * &u_vec;
            let ratio = force.norm() / (ke.norm() * u_vec.norm());
            assert!(ratio < 1e-12, "translation force ratio {ratio}");
        }

        // Infinitesimal rotation u = omega x (x - c).
        let mut u_rot = Vec::with_capacity(ndof);
        for c in coords {
            u_rot.push(-omega * (c[1] - cy));
            u_rot.push(omega * (c[0] - cx));
        }
        let u_rot_vec = DVector::from_column_slice(&u_rot);
        for gp in &resp.gauss {
            let (strain, stress) =
                element_field_at(elem, coords, &u_rot, &gp.local_coords, &mat).unwrap();
            for &e in &strain {
                assert!(e.abs() < 1e-12, "rotation strain too large: {e}");
            }
            for &s in &stress {
                assert!(s.abs() < 1e-6, "rotation stress nonzero: {s}");
            }
        }
        let f_rot = ke * &u_rot_vec;
        let rot_ratio = f_rot.norm() / (ke.norm() * u_rot_vec.norm());
        assert!(rot_ratio < 1e-12, "rotation force ratio {rot_ratio}");

        // Non-rigid stretch has positive strain energy and u^T Ke u > 0.
        let mut u_def = Vec::with_capacity(ndof);
        for c in coords {
            u_def.push(1e-3 * (c[0] - cx));
            u_def.push(-0.3e-3 * (c[1] - cy));
        }
        let u_def_vec = DVector::from_column_slice(&u_def);
        assert!(u_def_vec.dot(&(ke * &u_def_vec)) > 0.0);
    }

    #[test]
    fn element_field_and_factory_validation() {
        let mat = plane_stress();
        let mat_3d = LinearElastic::new(200_000.0, 0.3, ElasticityKind::ThreeDimensional).unwrap();

        assert_eq!(CellType::Tri3.dim(), 2);
        let e_tri = element_for_cell(CellType::Tri3).unwrap();
        assert_eq!(e_tri.dim(), 2);
        assert_eq!(e_tri.n_nodes(), 3);
        let e_quad = element_for_cell(CellType::Quad4).unwrap();
        assert_eq!(e_quad.dim(), 2);
        assert_eq!(e_quad.n_nodes(), 4);

        assert!(matches!(
            element_for_cell(CellType::Line2),
            Err(FemError::Mesh(_))
        ));
        assert_eq!(element_for_cell(CellType::Tet4).unwrap().dim(), 3);
        assert_eq!(element_for_cell(CellType::Hex8).unwrap().dim(), 3);

        let coords_tri = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert!(e_tri.compute(&coords_tri[..2], &mat).is_err());
        assert!(matches!(
            e_tri.compute(&coords_tri, &mat_3d),
            Err(FemError::Config(_))
        ));
        assert!(e_tri.strain_disp_at(&[0.2], &coords_tri).is_err());

        // Clockwise (inverted) triangle must fail NegativeJacobian.
        let cw_tri = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        assert!(matches!(
            e_tri.compute(&cw_tri, &mat),
            Err(FemError::NegativeJacobian { .. })
        ));

        // element_field_at and compute_with_displacement agree.
        let u_e = [0.01, 0.0, 0.02, 0.001, -0.005, 0.004];
        let natural = [0.25, 0.3];
        let (strain, stress) =
            element_field_at(e_tri.as_ref(), &coords_tri, &u_e, &natural, &mat).unwrap();
        assert_eq!(strain.len(), 3);
        assert_eq!(stress.len(), 3);
        assert!(element_field_at(e_tri.as_ref(), &coords_tri, &u_e[..4], &natural, &mat).is_err());
        assert!(matches!(
            element_field_at(e_tri.as_ref(), &coords_tri, &u_e, &natural, &mat_3d),
            Err(FemError::Config(_))
        ));

        let resp_u = e_tri
            .compute_with_displacement(&coords_tri, &u_e, &mat)
            .unwrap();
        assert_eq!(resp_u.gauss.len(), 3);
        for gp in &resp_u.gauss {
            let (s, sig) =
                element_field_at(e_tri.as_ref(), &coords_tri, &u_e, &gp.local_coords, &mat)
                    .unwrap();
            for i in 0..3 {
                assert_abs_diff_eq!(gp.strain[i], s[i], epsilon = 1e-14);
                assert_abs_diff_eq!(gp.stress[i], sig[i], epsilon = 1e-9);
            }
        }
        assert!(
            e_tri
                .compute_with_displacement(&coords_tri, &u_e[..4], &mat)
                .is_err()
        );

        // Check constant stress energy equivalence: 0.5 u^T Ke u == sum_gp w detJ 0.5 eps^T sigma.
        let area = 0.5;
        assert_relative_eq!(
            resp_u
                .gauss
                .iter()
                .map(|gp| gp.weight * gp.det_j)
                .sum::<f64>(),
            area,
            epsilon = 1e-14
        );
        let ke_energy = 0.5
            * DVector::from_column_slice(&u_e)
                .dot(&(&resp_u.ke * DVector::from_column_slice(&u_e)));
        let gp_energy: f64 = resp_u
            .gauss
            .iter()
            .map(|gp| {
                let e = DVector::from_column_slice(&gp.strain);
                let s = DVector::from_column_slice(&gp.stress);
                0.5 * e.dot(&s) * gp.weight * gp.det_j
            })
            .sum();
        assert_relative_eq!(ke_energy, gp_energy, max_relative = 1e-13);
        assert_eq!(mat.strain_dim(), 3);
    }
}
