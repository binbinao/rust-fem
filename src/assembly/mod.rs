//! Global stiffness/load assembly, free-DOF Dirichlet elimination, and reaction recovery.

use nalgebra::DMatrix;

use crate::dof::DofMap;
use crate::element::ke_from_b_and_j;
use crate::error::FemError;
use crate::material::{ConstitutiveModel, ElasticityKind, LinearElastic};
use crate::mesh::{CellType, Mesh};
use crate::solver::SpdSolver;
use crate::sparse::{
    FreeDofPattern, LowerCsrMatrix, NO_ENTRY, build_free_dof_pattern_for_workspace,
};
use crate::workspace::{ElementData, ElementKernel, FemWorkspace, GaussData};

/// Result of a linear elastic static solve.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemResult {
    /// Full nodal displacement vector (length `n_nodes * dim`), node-interleaved.
    pub u_full: Vec<f64>,
    /// Constraint reaction forces `K u_full - F_ext_full` at fixed DOFs and `0.0` at free DOFs.
    pub reaction_forces: Vec<f64>,
    /// Relative L2 residual of the reduced free-DOF equilibrium equations:
    /// `||K_ff u_f - b_free||_2 / max(||b_free||_2, ||(K_full u_full)_free||_2, 1e-30)`,
    /// scaled by the effective free load/internal force magnitude rather than `1.0`
    /// so tiny or huge physical load scales are treated uniformly.
    pub relative_residual: f64,
    /// Number of free degrees of freedom.
    pub n_free: usize,
}

/// Concentrated nodal force vector in global coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct NodalForce {
    pub node: usize,
    pub force: [f64; 3],
}

/// Constant surface traction vector in global coordinates applied to a boundary physical group.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceTraction {
    pub physical_name_or_tag: String,
    pub traction: [f64; 3],
}

pub(crate) fn validate_vector_3d(vec: &[f64; 3], dim: usize, label: &str) -> Result<(), FemError> {
    if vec.iter().any(|v| !v.is_finite()) {
        return Err(FemError::Config(format!(
            "{label} components must be finite"
        )));
    }
    if dim == 2 && vec[2] != 0.0 {
        return Err(FemError::Config(format!(
            "{label} out-of-plane component z must be zero for a 2D mesh, got {}",
            vec[2]
        )));
    }
    Ok(())
}

/// Shape functions and natural derivatives `[dN/dxi, dN/deta]` for 3D boundary faces.
fn face_shape_and_derivs(cell_type: CellType, xi: f64, eta: f64) -> (Vec<f64>, Vec<[f64; 2]>) {
    match cell_type {
        CellType::Tri3 => (
            vec![1.0 - xi - eta, xi, eta],
            vec![[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]],
        ),
        CellType::Quad4 => {
            let n = vec![
                0.25 * (1.0 - xi) * (1.0 - eta),
                0.25 * (1.0 + xi) * (1.0 - eta),
                0.25 * (1.0 + xi) * (1.0 + eta),
                0.25 * (1.0 - xi) * (1.0 + eta),
            ];
            let dn = vec![
                [-0.25 * (1.0 - eta), -0.25 * (1.0 - xi)],
                [0.25 * (1.0 - eta), -0.25 * (1.0 + xi)],
                [0.25 * (1.0 + eta), 0.25 * (1.0 + xi)],
                [-0.25 * (1.0 + eta), 0.25 * (1.0 - xi)],
            ];
            (n, dn)
        }
        _ => unreachable!("unsupported face cell type"),
    }
}

pub(crate) fn boundary_line_length_2d(x0: [f64; 3], x1: [f64; 3]) -> f64 {
    let dx = x1[0] - x0[0];
    let dy = x1[1] - x0[1];
    (dx * dx + dy * dy).sqrt()
}

pub(crate) fn boundary_face_quadrature(cell_type: CellType) -> Vec<(f64, f64, f64)> {
    let xi_g = 1.0 / 3.0_f64.sqrt();
    let sixth = 1.0 / 6.0;
    match cell_type {
        CellType::Tri3 => vec![
            (4.0 * sixth, sixth, sixth),
            (sixth, 4.0 * sixth, sixth),
            (sixth, sixth, sixth),
        ],
        CellType::Quad4 => vec![
            (-xi_g, -xi_g, 1.0),
            (xi_g, -xi_g, 1.0),
            (xi_g, xi_g, 1.0),
            (-xi_g, xi_g, 1.0),
        ],
        _ => Vec::new(),
    }
}

pub(crate) struct BoundaryFacePoint {
    pub shape: Vec<f64>,
    pub area_element: f64,
}

pub(crate) fn boundary_face_point(
    cell_type: CellType,
    coords: &[[f64; 3]],
    xi: f64,
    eta: f64,
    weight: f64,
) -> BoundaryFacePoint {
    let (shape, dn) = face_shape_and_derivs(cell_type, xi, eta);
    let mut j_s = [[0.0_f64; 2]; 3];
    for (a, dna) in dn.iter().enumerate() {
        for i in 0..3 {
            for j in 0..2 {
                j_s[i][j] += dna[j] * coords[a][i];
            }
        }
    }
    let g00 = j_s[0][0] * j_s[0][0] + j_s[1][0] * j_s[1][0] + j_s[2][0] * j_s[2][0];
    let g01 = j_s[0][0] * j_s[0][1] + j_s[1][0] * j_s[1][1] + j_s[2][0] * j_s[2][1];
    let g11 = j_s[0][1] * j_s[0][1] + j_s[1][1] * j_s[1][1] + j_s[2][1] * j_s[2][1];
    let area_element = (g00 * g11 - g01 * g01).max(0.0).sqrt() * weight;
    BoundaryFacePoint {
        shape,
        area_element,
    }
}

pub(crate) fn integrate_surface_traction(
    mesh: &Mesh,
    st: &SurfaceTraction,
    f_ext: &mut [f64],
) -> Result<(), FemError> {
    validate_vector_3d(&st.traction, mesh.dim, "surface traction")?;
    let tag = mesh.find_physical_tag(mesh.dim - 1, &st.physical_name_or_tag)?;
    let bcells = mesh.boundary_cells(tag)?;
    let dim = mesh.dim;

    for cell in bcells {
        match (dim, cell.cell_type) {
            (2, CellType::Line2) => {
                if cell.nodes.len() != 2 || cell.nodes.iter().any(|&n| n >= mesh.nodes.len()) {
                    return Err(FemError::Mesh(format!(
                        "invalid boundary Line2 connectivity: {:?}",
                        cell.nodes
                    )));
                }
                let x0 = mesh.nodes[cell.nodes[0]];
                let x1 = mesh.nodes[cell.nodes[1]];
                let l = boundary_line_length_2d(x0, x1);
                if !l.is_finite() || l < 1e-14 {
                    return Err(FemError::Mesh(format!(
                        "degenerate Line2 boundary edge length {l} in cell {}",
                        cell.id
                    )));
                }
                let xi_gauss = 1.0 / 3.0_f64.sqrt();
                for xi in [-xi_gauss, xi_gauss] {
                    let shape = [0.5 * (1.0 - xi), 0.5 * (1.0 + xi)];
                    let d_length = (l / 2.0) * 1.0;
                    for a in 0..2 {
                        for i in 0..2 {
                            f_ext[cell.nodes[a] * dim + i] += shape[a] * st.traction[i] * d_length;
                        }
                    }
                }
            }
            (3, CellType::Tri3) | (3, CellType::Quad4) => {
                let expected = cell.cell_type.node_count();
                if cell.nodes.len() != expected || cell.nodes.iter().any(|&n| n >= mesh.nodes.len())
                {
                    return Err(FemError::Mesh(format!(
                        "invalid boundary face connectivity: {:?}",
                        cell.nodes
                    )));
                }
                let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();

                for (xi, eta, w) in boundary_face_quadrature(cell.cell_type) {
                    let point = boundary_face_point(cell.cell_type, &coords, xi, eta, w);
                    let d_a = point.area_element;
                    if !d_a.is_finite() || d_a <= 1e-14 {
                        return Err(FemError::Mesh(format!(
                            "degenerate boundary face area element {d_a} in cell {}",
                            cell.id
                        )));
                    }
                    for a in 0..expected {
                        for i in 0..3 {
                            f_ext[cell.nodes[a] * dim + i] += point.shape[a] * st.traction[i] * d_a;
                        }
                    }
                }
            }
            _ => {
                return Err(FemError::Mesh(format!(
                    "unsupported boundary cell type {:?} for mesh dimension {dim}",
                    cell.cell_type
                )));
            }
        }
    }
    Ok(())
}

/// Free-DOF linear elastic system produced by assembly before factorization.
///
/// Kept crate-private so the opt-in core benchmark can measure assembly and
/// solver phases separately without duplicating assembly logic or changing the
/// public [`assemble_and_solve`] contract.
pub(crate) struct AssembledLinearSystem {
    pub(crate) dof_map: DofMap,
    pub(crate) matrix: LowerCsrMatrix,
    pub(crate) b_free: Vec<f64>,
    f_ext_full: Vec<f64>,
    elem_cache: Vec<(DMatrix<f64>, Vec<usize>)>,
}

pub(crate) fn assemble_free_system(
    mesh: &Mesh,
    material: &LinearElastic,
    dirichlet: &[(usize, usize, f64)],
    nodal_forces: &[NodalForce],
    tractions: &[SurfaceTraction],
    body_force: [f64; 3],
) -> Result<AssembledLinearSystem, FemError> {
    let dim = mesh.dim;
    let kind_ok = (dim == 2
        && matches!(
            material.kind,
            ElasticityKind::PlaneStress | ElasticityKind::PlaneStrain
        ))
        || (dim == 3 && material.kind == ElasticityKind::ThreeDimensional);
    if !kind_ok {
        return Err(FemError::Config(
            "material kind incompatible with mesh dimension".into(),
        ));
    }
    validate_vector_3d(&body_force, dim, "body force")?;

    let mut dof_map = DofMap::new(mesh.nodes.len(), dim);
    for &(node, comp, value) in dirichlet {
        if node >= mesh.nodes.len() {
            return Err(FemError::Mesh(format!(
                "Dirichlet node index {node} out of bounds (n_nodes = {})",
                mesh.nodes.len()
            )));
        }
        if comp >= dim {
            return Err(FemError::Mesh(format!(
                "Dirichlet component {comp} out of bounds (dim = {dim})"
            )));
        }
        dof_map.add_dirichlet(node, comp, value)?;
    }
    dof_map.finalize();
    if dof_map.n_free == 0 {
        return Err(FemError::MissingConstraint(
            "no free degrees of freedom remain after applying Dirichlet constraints".into(),
        ));
    }

    let n_total = dof_map.n_total;
    let mut f_ext_full = vec![0.0_f64; n_total];

    for nf in nodal_forces {
        if nf.node >= mesh.nodes.len() {
            return Err(FemError::Mesh(format!(
                "nodal force node index {} out of bounds (n_nodes = {})",
                nf.node,
                mesh.nodes.len()
            )));
        }
        validate_vector_3d(&nf.force, dim, "nodal force")?;
        for i in 0..dim {
            f_ext_full[nf.node * dim + i] += nf.force[i];
        }
    }

    for st in tractions {
        integrate_surface_traction(mesh, st, &mut f_ext_full)?;
    }

    let mut elim_rhs = vec![0.0_f64; dof_map.n_free]; // -(K_fc * u_c) contributions

    // Cache element stiffnesses and global index maps for reaction recovery pass.
    let mut elem_cache: Vec<(DMatrix<f64>, Vec<usize>)> =
        Vec::with_capacity(mesh.domain_cells().len());

    let workspace = FemWorkspace::new(mesh)?;
    let free_pattern =
        build_free_dof_pattern_for_workspace(&workspace, dof_map.n_free, &dof_map.free_index)?;
    let mut matrix = free_pattern.zeros_matrix();
    let mut kernel = LinearAssemblyKernel {
        dof_map: &dof_map,
        body_force,
        dim,
        d_mat: material.tangent(),
        matrix: &mut matrix,
        free_pattern: &free_pattern,
        elim_rhs: &mut elim_rhs,
        f_ext_full: &mut f_ext_full,
        elem_cache: &mut elem_cache,
        current_ke: None,
        current_cell_index: 0,
        next_cell_index: 0,
    };
    workspace.run_kernel(&mut kernel)?;

    let mut b_free = vec![0.0_f64; dof_map.n_free];
    for (dof, &ext_val) in f_ext_full.iter().enumerate() {
        if let Some(fi) = dof_map.free_index[dof] {
            b_free[fi] = ext_val + elim_rhs[fi];
        }
    }

    Ok(AssembledLinearSystem {
        dof_map,
        matrix,
        b_free,
        f_ext_full,
        elem_cache,
    })
}

struct LinearAssemblyKernel<'a> {
    dof_map: &'a DofMap,
    body_force: [f64; 3],
    dim: usize,
    d_mat: DMatrix<f64>,
    matrix: &'a mut LowerCsrMatrix,
    free_pattern: &'a FreeDofPattern,
    elim_rhs: &'a mut [f64],
    f_ext_full: &'a mut [f64],
    elem_cache: &'a mut Vec<(DMatrix<f64>, Vec<usize>)>,
    current_ke: Option<DMatrix<f64>>,
    current_cell_index: usize,
    next_cell_index: usize,
}

impl ElementKernel for LinearAssemblyKernel<'_> {
    fn begin_element(&mut self, element: &ElementData) -> Result<(), FemError> {
        let n_edof = element.dofs.len();
        self.current_cell_index = self.next_cell_index;
        self.next_cell_index += 1;
        self.current_ke = Some(DMatrix::<f64>::zeros(n_edof, n_edof));
        Ok(())
    }

    fn visit_gauss_point(
        &mut self,
        element: &ElementData,
        gauss: &GaussData,
        _gp_index: usize,
    ) -> Result<(), FemError> {
        let ke = self
            .current_ke
            .as_mut()
            .expect("begin_element is called before visit_gauss_point");
        *ke += &ke_from_b_and_j(&gauss.b, &self.d_mat, gauss.det_j, gauss.weight);
        for a in 0..element.nodes.len() {
            for i in 0..self.dim {
                self.f_ext_full[element.nodes[a] * self.dim + i] +=
                    gauss.shape[a] * self.body_force[i] * gauss.fac;
            }
        }
        Ok(())
    }

    fn end_element(&mut self, element: &ElementData) -> Result<(), FemError> {
        let ke = self
            .current_ke
            .take()
            .expect("begin_element is called before end_element");
        let n_edof = element.dofs.len();
        if ke.nrows() != n_edof || ke.ncols() != n_edof {
            return Err(FemError::Config(format!(
                "element stiffness dimension {}x{} does not match expected {n_edof}",
                ke.nrows(),
                ke.ncols()
            )));
        }

        let scatter = self.free_pattern.scatter_for_cell(self.current_cell_index);
        for i in 0..n_edof {
            let gi = element.dofs[i];
            let Some(ri) = self.dof_map.free_index[gi] else {
                continue;
            };
            for j in 0..n_edof {
                let gj = element.dofs[j];
                let kval = ke[(i, j)];
                if self.dof_map.free_index[gj].is_some() {
                    let position = scatter[i * n_edof + j];
                    if position != NO_ENTRY {
                        self.matrix.values_mut()[position] += kval;
                    }
                } else {
                    self.elim_rhs[ri] -= kval * self.dof_map.prescribed_value[gj];
                }
            }
        }

        self.elem_cache.push((ke, element.dofs.clone()));
        Ok(())
    }
}

/// Assemble the linear elastic system, eliminate Dirichlet DOFs (including non-zero
/// prescribed displacements), solve for free displacements, and recover reactions.
///
/// # Error mapping
/// If the reduced stiffness matrix is singular or not positive definite due to missing
/// rigid-body constraints, Cholesky factorization inside [`SpdSolver::solve`] returns
/// [`FemError::SolverFailed`]; this function maps that factorization failure to
/// [`FemError::MissingConstraint`] with diagnostic context so under-constrained models
/// report cleanly rather than panicking or returning non-finite values.
pub fn assemble_and_solve(
    mesh: &Mesh,
    material: &LinearElastic,
    dirichlet: &[(usize, usize, f64)],
    nodal_forces: &[NodalForce],
    tractions: &[SurfaceTraction],
    body_force: [f64; 3],
) -> Result<SystemResult, FemError> {
    let AssembledLinearSystem {
        dof_map,
        matrix,
        b_free,
        f_ext_full,
        elem_cache,
    } = assemble_free_system(
        mesh,
        material,
        dirichlet,
        nodal_forces,
        tractions,
        body_force,
    )?;

    let n_total = dof_map.n_total;
    let mut solver = SpdSolver::new();
    let u_free = solver.solve(&matrix, &b_free).map_err(|err| match err {
        FemError::SolverFailed(msg)
            if msg.contains("Cholesky") || msg.contains("non-SPD") || msg.contains("singular") =>
        {
            FemError::MissingConstraint(format!(
                "stiffness matrix is singular or not positive definite — check boundary constraints ({msg})"
            ))
        }
        other => other,
    })?;

    let mut u_full = vec![0.0_f64; n_total];
    for (dof, u_val) in u_full.iter_mut().enumerate() {
        if dof_map.is_fixed[dof] {
            *u_val = dof_map.prescribed_value[dof];
        } else if let Some(fi) = dof_map.free_index[dof] {
            *u_val = u_free[fi];
        }
    }

    // Full uneliminated K * u_full via element-level matrix-vector products.
    let mut ku_global = vec![0.0_f64; n_total];
    for (ke, global_idx) in &elem_cache {
        let n_edof = global_idx.len();
        for i in 0..n_edof {
            let mut sum = 0.0;
            for j in 0..n_edof {
                sum += ke[(i, j)] * u_full[global_idx[j]];
            }
            ku_global[global_idx[i]] += sum;
        }
    }

    let mut reaction_forces = vec![0.0_f64; n_total];
    for dof in 0..n_total {
        if dof_map.is_fixed[dof] {
            reaction_forces[dof] = ku_global[dof] - f_ext_full[dof];
        }
    }

    let mut r_norm_sq = 0.0;
    let mut b_norm_sq = 0.0;
    let mut ku_free_norm_sq = 0.0;
    for dof in 0..n_total {
        if let Some(fi) = dof_map.free_index[dof] {
            let r = ku_global[dof] - f_ext_full[dof];
            r_norm_sq += r * r;
            b_norm_sq += b_free[fi] * b_free[fi];
            ku_free_norm_sq += ku_global[dof] * ku_global[dof];
        }
    }
    let scale = b_norm_sq.sqrt().max(ku_free_norm_sq.sqrt()).max(1e-30);
    let relative_residual = if r_norm_sq == 0.0 {
        0.0
    } else {
        r_norm_sq.sqrt() / scale
    };

    Ok(SystemResult {
        u_full,
        reaction_forces,
        relative_residual,
        n_free: dof_map.n_free,
    })
}

#[cfg(test)]
mod tests {
    use super::{NodalForce, SurfaceTraction, assemble_and_solve};
    use crate::error::FemError;
    use crate::material::{ElasticityKind, LinearElastic};
    use crate::mesh::{structured_hex, structured_quad};
    use approx::{assert_abs_diff_eq, assert_relative_eq};

    #[test]
    fn assembly_linear_patch_with_nodal_and_traction_loads() {
        let mesh = structured_quad(4, 2, 2.0, 1.0, false);
        let e = 200e9;
        let nu = 0.3;
        let mat = LinearElastic::new(e, nu, ElasticityKind::PlaneStress).unwrap();

        let mut dirichlet = Vec::new();
        for (node_idx, coords) in mesh.nodes.iter().enumerate() {
            if coords[0].abs() < 1e-14 {
                dirichlet.push((node_idx, 0, 0.0));
            }
        }
        dirichlet.push((0, 1, 0.0));

        let nodal = [NodalForce {
            node: 0,
            force: [0.0, 0.0, 0.0],
        }];
        let tractions = [SurfaceTraction {
            physical_name_or_tag: "right".into(),
            traction: [1e6, 0.0, 0.0],
        }];

        let res = assemble_and_solve(&mesh, &mat, &dirichlet, &nodal, &tractions, [0.0, 0.0, 0.0])
            .expect("linear elastic patch should solve");

        assert_eq!(res.u_full.len(), mesh.nodes.len() * 2);
        assert_eq!(res.reaction_forces.len(), mesh.nodes.len() * 2);
        assert_eq!(res.n_free, mesh.nodes.len() * 2 - dirichlet.len());
        assert!(res.relative_residual < 1e-10);

        let mut rx_sum = 0.0;
        for (node_idx, coords) in mesh.nodes.iter().enumerate() {
            if coords[0].abs() < 1e-14 {
                rx_sum += res.reaction_forces[2 * node_idx];
            } else {
                assert_abs_diff_eq!(res.reaction_forces[2 * node_idx], 0.0, epsilon = 1e-6);
                assert_abs_diff_eq!(res.reaction_forces[2 * node_idx + 1], 0.0, epsilon = 1e-6);
            }
        }
        assert_relative_eq!(rx_sum, -1e6, max_relative = 1e-10, epsilon = 1e-3);

        let mut ux_right_sum = 0.0;
        let mut n_right = 0usize;
        for (node_idx, coords) in mesh.nodes.iter().enumerate() {
            if (coords[0] - 2.0).abs() < 1e-14 {
                ux_right_sum += res.u_full[2 * node_idx];
                n_right += 1;
            }
        }
        let mean_ux_right = ux_right_sum / n_right as f64;
        assert_relative_eq!(mean_ux_right / 2.0, 1e6 / e, max_relative = 1e-3);

        let tractions_y = [SurfaceTraction {
            physical_name_or_tag: "right".into(),
            traction: [0.0, 1e6, 0.0],
        }];
        let mut dir_full_x = dirichlet.clone();
        dir_full_x.push((1, 1, 0.0));
        let res_y =
            assemble_and_solve(&mesh, &mat, &dir_full_x, &[], &tractions_y, [0.0, 0.0, 0.0])
                .unwrap();
        let mut ry_sum = 0.0;
        for node_idx in [0usize, 1usize] {
            ry_sum += res_y.reaction_forces[2 * node_idx + 1];
        }
        assert_relative_eq!(ry_sum, -1e6, max_relative = 1e-10, epsilon = 1e-3);

        for dof in 0..res.u_full.len() {
            let is_fixed = dirichlet.iter().any(|&(n, c, _)| n * 2 + c == dof);
            if !is_fixed {
                assert_eq!(res.reaction_forces[dof], 0.0);
            }
        }
    }

    #[test]
    fn nonzero_prescribed_displacement_linear_field_reproduction() {
        let mesh = structured_quad(3, 3, 2.0, 1.0, false);
        let mat = LinearElastic::new(100e9, 0.25, ElasticityKind::PlaneStress).unwrap();

        let (a, b, c, d) = (0.002, -0.001, 0.003, -0.0005);
        let exact_u = |x: f64, y: f64| [a * x + b, c * y + d * x];

        let mut dirichlet = Vec::new();
        for (i, p) in mesh.nodes.iter().enumerate() {
            let on_boundary = p[0].abs() < 1e-12
                || (p[0] - 2.0).abs() < 1e-12
                || p[1].abs() < 1e-12
                || (p[1] - 1.0).abs() < 1e-12;
            if on_boundary {
                let u = exact_u(p[0], p[1]);
                dirichlet.push((i, 0, u[0]));
                dirichlet.push((i, 1, u[1]));
            }
        }

        let res = assemble_and_solve(&mesh, &mat, &dirichlet, &[], &[], [0.0, 0.0, 0.0]).unwrap();
        assert!(res.relative_residual < 1e-10);
        for (i, p) in mesh.nodes.iter().enumerate() {
            let expected = exact_u(p[0], p[1]);
            assert_abs_diff_eq!(res.u_full[2 * i], expected[0], epsilon = 1e-11);
            assert_abs_diff_eq!(res.u_full[2 * i + 1], expected[1], epsilon = 1e-11);
        }

        let rx: f64 = res.reaction_forces.iter().step_by(2).sum();
        let ry: f64 = res.reaction_forces.iter().skip(1).step_by(2).sum();
        assert!(rx.abs() < 1e-2, "rx sum {rx}");
        assert!(ry.abs() < 1e-2, "ry sum {ry}");
    }

    #[test]
    fn body_force_and_3d_traction_work() {
        let mesh3 = structured_hex(2, 1, 1, 2.0, 1.0, 1.0, false);
        let mat3 = LinearElastic::new(200e9, 0.3, ElasticityKind::ThreeDimensional).unwrap();
        let mut dir3 = Vec::new();
        for (i, p) in mesh3.nodes.iter().enumerate() {
            if p[0].abs() < 1e-14 {
                dir3.push((i, 0, 0.0));
                dir3.push((i, 1, 0.0));
                dir3.push((i, 2, 0.0));
            }
        }
        let tr3 = [SurfaceTraction {
            physical_name_or_tag: "right".into(),
            traction: [1e5, 0.0, 0.0],
        }];
        let res3 = assemble_and_solve(&mesh3, &mat3, &dir3, &[], &tr3, [0.0, 0.0, -10.0]).unwrap();
        assert!(res3.relative_residual < 1e-10);
        let mut fz_reac = 0.0;
        for &(n, comp, _) in &dir3 {
            if comp == 2 {
                fz_reac += res3.reaction_forces[3 * n + 2];
            }
        }
        assert_relative_eq!(fz_reac, 20.0, max_relative = 1e-10, epsilon = 1e-8);

        let mesh2 = structured_quad(2, 2, 1.0, 1.0, true);
        let mat2 = LinearElastic::new(200e9, 0.3, ElasticityKind::PlaneStrain).unwrap();
        let mut dir2 = Vec::new();
        for (i, p) in mesh2.nodes.iter().enumerate() {
            if p[1].abs() < 1e-14 {
                dir2.push((i, 0, 0.0));
                dir2.push((i, 1, 0.0));
            }
        }
        let res2 = assemble_and_solve(&mesh2, &mat2, &dir2, &[], &[], [0.0, -100.0, 0.0]).unwrap();
        let mut ry2 = 0.0;
        for &(n, comp, _) in &dir2 {
            if comp == 1 {
                ry2 += res2.reaction_forces[2 * n + 1];
            }
        }
        assert_relative_eq!(ry2, 100.0, max_relative = 1e-10, epsilon = 1e-8);
    }

    #[test]
    fn assembly_rejects_under_constraint_conflict_and_bad_inputs() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let mat2 = LinearElastic::new(200e9, 0.3, ElasticityKind::PlaneStress).unwrap();

        let under = assemble_and_solve(
            &mesh,
            &mat2,
            &[(0, 0, 0.0)],
            &[NodalForce {
                node: 1,
                force: [1e3, 0.0, 0.0],
            }],
            &[],
            [0.0, 0.0, 0.0],
        );
        assert!(
            matches!(
                under,
                Err(FemError::MissingConstraint(_)) | Err(FemError::SolverFailed(_))
            ),
            "expected constraint error, got {under:?}"
        );

        let mut all_fixed = Vec::new();
        for n in 0..mesh.nodes.len() {
            all_fixed.push((n, 0, 0.0));
            all_fixed.push((n, 1, 0.0));
        }
        assert!(matches!(
            assemble_and_solve(&mesh, &mat2, &all_fixed, &[], &[], [0.0, 0.0, 0.0]),
            Err(FemError::MissingConstraint(_))
        ));

        assert!(matches!(
            assemble_and_solve(
                &mesh,
                &mat2,
                &[(0, 0, 0.0), (0, 0, 1.0)],
                &[],
                &[],
                [0.0, 0.0, 0.0]
            ),
            Err(FemError::ConflictingConstraint { .. })
        ));

        assert!(matches!(
            assemble_and_solve(&mesh, &mat2, &[(99, 0, 0.0)], &[], &[], [0.0, 0.0, 0.0]),
            Err(FemError::Mesh(_))
        ));
        assert!(matches!(
            assemble_and_solve(
                &mesh,
                &mat2,
                &[],
                &[NodalForce {
                    node: 99,
                    force: [1.0, 0.0, 0.0]
                }],
                &[],
                [0.0, 0.0, 0.0]
            ),
            Err(FemError::Mesh(_))
        ));

        assert!(matches!(
            assemble_and_solve(
                &mesh,
                &mat2,
                &[(0, 0, 0.0), (0, 1, 0.0), (1, 1, 0.0)],
                &[],
                &[SurfaceTraction {
                    physical_name_or_tag: "nonexistent".into(),
                    traction: [1.0, 0.0, 0.0],
                }],
                [0.0, 0.0, 0.0]
            ),
            Err(FemError::Mesh(_))
        ));
        assert!(matches!(
            assemble_and_solve(
                &mesh,
                &mat2,
                &[(0, 0, 0.0), (0, 1, 0.0), (1, 1, 0.0)],
                &[],
                &[SurfaceTraction {
                    physical_name_or_tag: "42".into(),
                    traction: [1.0, 0.0, 0.0],
                }],
                [0.0, 0.0, 0.0]
            ),
            Err(FemError::Mesh(_))
        ));

        let mat3 = LinearElastic::new(200e9, 0.3, ElasticityKind::ThreeDimensional).unwrap();
        assert!(matches!(
            assemble_and_solve(&mesh, &mat3, &[], &[], &[], [0.0, 0.0, 0.0]),
            Err(FemError::Config(_))
        ));
        assert!(matches!(
            assemble_and_solve(&mesh, &mat2, &[], &[], &[], [0.0, 0.0, 1.0]),
            Err(FemError::Config(_))
        ));
        assert!(matches!(
            assemble_and_solve(
                &mesh,
                &mat2,
                &[],
                &[],
                &[SurfaceTraction {
                    physical_name_or_tag: "right".into(),
                    traction: [1.0, 0.0, 1.0],
                }],
                [0.0, 0.0, 0.0]
            ),
            Err(FemError::Config(_))
        ));
    }

    #[test]
    fn negative_jacobian_reports_offending_cell_id() {
        let mesh = crate::mesh::Mesh {
            dim: 2,
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [2.0, 0.0, 0.0],
                [2.0, 1.0, 0.0],
            ],
            cells: vec![
                crate::mesh::Cell {
                    id: 1,
                    cell_type: crate::mesh::CellType::Tri3,
                    nodes: vec![0, 1, 2],
                    physical_tag: Some(1),
                },
                crate::mesh::Cell {
                    id: 42,
                    cell_type: crate::mesh::CellType::Tri3,
                    // (1,0) -> (1,1) -> (2,0): cross = -1 < 0 (inverted)
                    nodes: vec![1, 2, 4],
                    physical_tag: Some(1),
                },
            ],
            physical_groups: Vec::new(),
        };
        let mat = LinearElastic::new(200e9, 0.3, ElasticityKind::PlaneStress).unwrap();
        let err = assemble_and_solve(
            &mesh,
            &mat,
            &[(0, 0, 0.0), (0, 1, 0.0), (1, 1, 0.0)],
            &[],
            &[],
            [0.0, 0.0, 0.0],
        )
        .unwrap_err();
        assert!(
            matches!(err, FemError::NegativeJacobian { element_id: 42, .. }),
            "expected NegativeJacobian with element_id=42, got {err:?}"
        );
    }

    #[test]
    fn structured_hex_tet4_with_quad4_top_traction_equilibrium() {
        let mesh = structured_hex(2, 1, 1, 2.0, 1.0, 1.0, true);
        let mat = LinearElastic::new(200e9, 0.3, ElasticityKind::ThreeDimensional).unwrap();
        let mut dir = Vec::new();
        for (i, p) in mesh.nodes.iter().enumerate() {
            if p[2].abs() < 1e-14 {
                dir.push((i, 2, 0.0));
                if p[0].abs() < 1e-14 && p[1].abs() < 1e-14 {
                    dir.push((i, 0, 0.0));
                    dir.push((i, 1, 0.0));
                } else if (p[0] - 2.0).abs() < 1e-14 && p[1].abs() < 1e-14 {
                    dir.push((i, 1, 0.0));
                }
            }
        }
        let tr = [SurfaceTraction {
            physical_name_or_tag: "top".into(),
            traction: [0.0, 0.0, 1e5],
        }];
        let res = assemble_and_solve(&mesh, &mat, &dir, &[], &tr, [0.0, 0.0, 0.0]).unwrap();
        assert!(res.relative_residual < 1e-10);
        let mut reaction_sum = [0.0_f64; 3];
        for node in 0..mesh.nodes.len() {
            for (c, r) in reaction_sum.iter_mut().enumerate() {
                *r += res.reaction_forces[3 * node + c];
            }
        }
        // Top face area = 2.0 * 1.0 = 2.0, F_z = 2e5 N.
        assert_relative_eq!(reaction_sum[2], -2e5, max_relative = 1e-10);
        assert!(reaction_sum[0].abs() < 1e-4 && reaction_sum[1].abs() < 1e-4);
    }
}
