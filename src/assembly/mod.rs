//! Global stiffness/load assembly, free-DOF Dirichlet elimination, and reaction recovery.

use nalgebra::DMatrix;

use crate::dof::DofMap;
use crate::element::ke_from_b_and_j;
use crate::error::FemError;
use crate::material::{ConstitutiveModel, ElasticityKind, LinearElastic};
use crate::mesh::{Mesh, MeshTopology};
use crate::parallel::{Parallelism, process_ordered};
use crate::solver::{ResidualCheck, SpdSolver, symmetric_frobenius_norm};
use crate::sparse::{LowerCsrMatrix, NO_ENTRY, build_free_dof_pattern_for_workspace};
use crate::workspace::FemWorkspace;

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

pub(crate) fn integrate_surface_traction(
    topology: &MeshTopology<'_>,
    st: &SurfaceTraction,
    f_ext: &mut [f64],
) -> Result<(), FemError> {
    let mesh = topology.mesh();
    validate_vector_3d(&st.traction, mesh.dim, "surface traction")?;
    let tag = mesh.find_physical_tag(mesh.dim - 1, &st.physical_name_or_tag)?;
    let bcells = topology.boundary_cell_indices(tag)?;
    let dim = mesh.dim;

    for cell_index in bcells {
        let cell = &mesh.cells[cell_index];
        let quadrature = topology.boundary_cell_quadrature(cell_index)?;
        for point in quadrature {
            for a in 0..cell.nodes.len() {
                for i in 0..dim {
                    f_ext[cell.nodes[a] * dim + i] +=
                        point.shape[a] * st.traction[i] * point.measure_element;
                }
            }
        }
    }
    Ok(())
}

/// Integrate every surface traction, building the shared boundary topology
/// once when the caller has not already supplied one.
pub(crate) fn integrate_surface_tractions(
    mesh: &Mesh,
    boundary_topology: Option<&MeshTopology<'_>>,
    tractions: &[SurfaceTraction],
    f_ext: &mut [f64],
) -> Result<(), FemError> {
    if tractions.is_empty() {
        return Ok(());
    }
    if let Some(topology) = boundary_topology {
        for st in tractions {
            integrate_surface_traction(topology, st, f_ext)?;
        }
        return Ok(());
    }
    let topology = MeshTopology::for_analysis(mesh)?;
    for st in tractions {
        integrate_surface_traction(&topology, st, f_ext)?;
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
    pub(crate) f_ext_full: Vec<f64>,
    pub(crate) elem_cache: Vec<(DMatrix<f64>, Vec<usize>)>,
}

pub(crate) fn assemble_free_system(
    mesh: &Mesh,
    material: &LinearElastic,
    dirichlet: &[(usize, usize, f64)],
    nodal_forces: &[NodalForce],
    tractions: &[SurfaceTraction],
    body_force: [f64; 3],
    boundary_topology: Option<&MeshTopology<'_>>,
) -> Result<AssembledLinearSystem, FemError> {
    assemble_free_system_with_parallelism(
        mesh,
        material,
        dirichlet,
        nodal_forces,
        tractions,
        body_force,
        Parallelism::Parallel,
        boundary_topology,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn assemble_free_system_with_parallelism(
    mesh: &Mesh,
    material: &LinearElastic,
    dirichlet: &[(usize, usize, f64)],
    nodal_forces: &[NodalForce],
    tractions: &[SurfaceTraction],
    body_force: [f64; 3],
    parallelism: Parallelism,
    boundary_topology: Option<&MeshTopology<'_>>,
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

    integrate_surface_tractions(mesh, boundary_topology, tractions, &mut f_ext_full)?;

    let mut elim_rhs = vec![0.0_f64; dof_map.n_free]; // -(K_fc * u_c) contributions

    // Cache element stiffnesses and global index maps for reaction recovery pass.
    let mut elem_cache: Vec<(DMatrix<f64>, Vec<usize>)> =
        Vec::with_capacity(mesh.domain_cells().len());

    let workspace = FemWorkspace::new(mesh)?;
    let free_pattern =
        build_free_dof_pattern_for_workspace(&workspace, dof_map.n_free, &dof_map.free_index)?;
    let mut matrix = free_pattern.zeros_matrix();
    let d_mat = material.tangent();
    let cells = workspace.cells();

    process_ordered(
        cells,
        parallelism,
        |element, _cell_index| {
            let n_edof = element.dofs.len();
            let mut ke = DMatrix::<f64>::zeros(n_edof, n_edof);
            let mut body_local = vec![0.0_f64; n_edof];
            for gauss in &element.gauss {
                ke += &ke_from_b_and_j(&gauss.b, &d_mat, gauss.det_j, gauss.weight);
                for a in 0..element.nodes.len() {
                    for i in 0..dim {
                        body_local[a * dim + i] += gauss.shape[a] * body_force[i] * gauss.fac;
                    }
                }
            }
            Ok(LinearElementContribution { ke, body_local })
        },
        |cell_index, contribution| {
            let element = &cells[cell_index];
            let ke = contribution.ke;
            let n_edof = element.dofs.len();
            if ke.nrows() != n_edof || ke.ncols() != n_edof {
                return Err(FemError::Config(format!(
                    "element stiffness dimension {}x{} does not match expected {n_edof}",
                    ke.nrows(),
                    ke.ncols()
                )));
            }

            let scatter = free_pattern.scatter_for_cell(cell_index);
            for i in 0..n_edof {
                let gi = element.dofs[i];
                let Some(ri) = dof_map.free_index[gi] else {
                    continue;
                };
                for j in 0..n_edof {
                    let gj = element.dofs[j];
                    let kval = ke[(i, j)];
                    if dof_map.free_index[gj].is_some() {
                        let position = scatter[i * n_edof + j];
                        if position != NO_ENTRY {
                            matrix.values_mut()[position] += kval;
                        }
                    } else {
                        elim_rhs[ri] -= kval * dof_map.prescribed_value[gj];
                    }
                }
            }
            for (local, &value) in contribution.body_local.iter().enumerate() {
                f_ext_full[element.dofs[local]] += value;
            }
            elem_cache.push((ke, element.dofs.clone()));
            Ok(())
        },
    )?;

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

struct LinearElementContribution {
    ke: DMatrix<f64>,
    body_local: Vec<f64>,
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
    assemble_and_solve_with_topology(
        mesh,
        material,
        dirichlet,
        nodal_forces,
        tractions,
        body_force,
        None,
    )
}

pub(crate) fn assemble_and_solve_with_topology(
    mesh: &Mesh,
    material: &LinearElastic,
    dirichlet: &[(usize, usize, f64)],
    nodal_forces: &[NodalForce],
    tractions: &[SurfaceTraction],
    body_force: [f64; 3],
    boundary_topology: Option<&MeshTopology<'_>>,
) -> Result<SystemResult, FemError> {
    let assembled = assemble_free_system(
        mesh,
        material,
        dirichlet,
        nodal_forces,
        tractions,
        body_force,
        boundary_topology,
    )?;
    solve_assembled_system(assembled)
}

/// Solve a pre-assembled free-DOF linear system, recover full displacements
/// and constraint reactions, and evaluate the free-DOF relative residual.
///
/// Shared by the continuum and shell static solvers so free-DOF elimination,
/// reaction recovery, and residual semantics remain identical.
pub(crate) fn solve_assembled_system(
    assembled: AssembledLinearSystem,
) -> Result<SystemResult, FemError> {
    solve_assembled_system_with(assembled, ResidualCheck::RelativeToRhs).map(|(result, _)| result)
}

/// Solve the assembled shell free-DOF system with the normwise backward-error
/// check `||r|| / (||K_ff||_F ||u_f|| + ||b_f||)`. The primal Mindlin shell
/// stiffness has a shear/bending penalty ratio of order `(L/t)^2`, so thin
/// shells are backward stable to machine precision while their unscaled
/// RHS-relative residual can exceed `1e-10`.
///
/// Returns the system result together with the stiffness-scaled force norm
/// `||K_ff||_F ||u_f|| + ||b_f||` used by the shell solver to distinguish
/// floating-point cancellation in the global force balance from a physical
/// equilibrium failure.
pub(crate) fn solve_assembled_system_shell(
    assembled: AssembledLinearSystem,
) -> Result<(SystemResult, f64), FemError> {
    solve_assembled_system_with(assembled, ResidualCheck::BackwardError)
}

/// Compensated double-double dot product of one element stiffness row with
/// the corresponding global displacement components.
fn accurate_row_dot(ke: &DMatrix<f64>, u_full: &[f64], global_idx: &[usize], row: usize) -> f64 {
    let mut hi = 0.0_f64;
    let mut lo = 0.0_f64;
    for (j, &dof) in global_idx.iter().enumerate() {
        let a = ke[(row, j)];
        let b = u_full[dof];
        let prod = a * b;
        let prod_err = a.mul_add(b, -prod);
        let sum = hi + prod;
        let bb = sum - hi;
        let sum_err = (hi - (sum - bb)) + (prod - bb);
        hi = sum;
        lo += sum_err + prod_err;
        let renorm = hi + lo;
        let bb2 = renorm - hi;
        lo = (hi - (renorm - bb2)) + (lo - bb2);
        hi = renorm;
    }
    hi + lo
}

fn solve_assembled_system_with(
    assembled: AssembledLinearSystem,
    residual_check: ResidualCheck,
) -> Result<(SystemResult, f64), FemError> {
    let AssembledLinearSystem {
        dof_map,
        matrix,
        b_free,
        f_ext_full,
        elem_cache,
    } = assembled;

    let n_total = dof_map.n_total;
    let mut solver = SpdSolver::new();
    let solved = solver.solve_with_check(&matrix, &b_free, residual_check);
    let u_free = solved.map_err(|err| match err {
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
    // For thin shells the element stiffness mixes large shear/membrane terms
    // that cancel in the reaction sum, so use compensated double-double dot
    // products there to keep the global equilibrium check meaningful.
    let mut ku_global = vec![0.0_f64; n_total];
    process_ordered(
        &elem_cache,
        Parallelism::Parallel,
        |(ke, global_idx), _cell_index| {
            let n_edof = global_idx.len();
            let mut local = vec![0.0_f64; n_edof];
            for i in 0..n_edof {
                local[i] = match residual_check {
                    ResidualCheck::BackwardError => accurate_row_dot(ke, &u_full, global_idx, i),
                    ResidualCheck::RelativeToRhs => {
                        let mut sum = 0.0;
                        for j in 0..n_edof {
                            sum += ke[(i, j)] * u_full[global_idx[j]];
                        }
                        sum
                    }
                };
            }
            Ok(local)
        },
        |cell_index, local| {
            let global_idx = &elem_cache[cell_index].1;
            for (i, &value) in local.iter().enumerate() {
                ku_global[global_idx[i]] += value;
            }
            Ok(())
        },
    )?;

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
    let internal_force_scale = match residual_check {
        ResidualCheck::BackwardError => {
            let x_norm = u_free.iter().map(|v| v * v).sum::<f64>().sqrt();
            symmetric_frobenius_norm(&matrix) * x_norm + b_norm_sq.sqrt()
        }
        ResidualCheck::RelativeToRhs => 0.0,
    };
    let relative_residual = match residual_check {
        ResidualCheck::BackwardError => {
            if r_norm_sq == 0.0 {
                0.0
            } else {
                r_norm_sq.sqrt() / internal_force_scale.max(1e-30)
            }
        }
        ResidualCheck::RelativeToRhs => {
            let scale = b_norm_sq.sqrt().max(ku_free_norm_sq.sqrt()).max(1e-30);
            if r_norm_sq == 0.0 {
                0.0
            } else {
                r_norm_sq.sqrt() / scale
            }
        }
    };

    Ok((
        SystemResult {
            u_full,
            reaction_forces,
            relative_residual,
            n_free: dof_map.n_free,
        },
        internal_force_scale,
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        NodalForce, SurfaceTraction, assemble_and_solve, assemble_free_system_with_parallelism,
    };
    use crate::error::FemError;
    use crate::material::{ElasticityKind, LinearElastic};
    use crate::mesh::{structured_hex, structured_quad};
    use crate::parallel::Parallelism;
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

    fn assert_linear_assembly_matches(
        mesh: &crate::mesh::Mesh,
        material: &LinearElastic,
        dirichlet: &[(usize, usize, f64)],
        nodal_forces: &[NodalForce],
        tractions: &[SurfaceTraction],
        body_force: [f64; 3],
    ) {
        let serial = assemble_free_system_with_parallelism(
            mesh,
            material,
            dirichlet,
            nodal_forces,
            tractions,
            body_force,
            Parallelism::Serial,
            None,
        )
        .expect("serial assembly");
        let parallel = assemble_free_system_with_parallelism(
            mesh,
            material,
            dirichlet,
            nodal_forces,
            tractions,
            body_force,
            Parallelism::Parallel,
            None,
        )
        .expect("parallel assembly");

        assert_eq!(serial.matrix.pattern(), parallel.matrix.pattern());
        assert_eq!(serial.matrix.values().len(), parallel.matrix.values().len());
        for (got, expected) in parallel.matrix.values().iter().zip(serial.matrix.values()) {
            assert_relative_eq!(*got, *expected, max_relative = 1e-12, epsilon = 1e-6);
        }
        assert_eq!(serial.b_free.len(), parallel.b_free.len());
        for (got, expected) in parallel.b_free.iter().zip(&serial.b_free) {
            assert_relative_eq!(*got, *expected, max_relative = 1e-12, epsilon = 1e-6);
        }
        assert_eq!(serial.f_ext_full.len(), parallel.f_ext_full.len());
        for (got, expected) in parallel.f_ext_full.iter().zip(&serial.f_ext_full) {
            assert_relative_eq!(*got, *expected, max_relative = 1e-12, epsilon = 1e-6);
        }
        assert_eq!(serial.elem_cache.len(), parallel.elem_cache.len());
        for ((ser_ke, ser_idx), (par_ke, par_idx)) in
            serial.elem_cache.iter().zip(&parallel.elem_cache)
        {
            assert_eq!(ser_idx, par_idx);
            assert_eq!(ser_ke.shape(), par_ke.shape());
            for row in 0..ser_ke.nrows() {
                for col in 0..ser_ke.ncols() {
                    assert_relative_eq!(
                        par_ke[(row, col)],
                        ser_ke[(row, col)],
                        max_relative = 1e-12,
                        epsilon = 1e-6
                    );
                }
            }
        }
    }

    #[test]
    fn serial_and_parallel_linear_assembly_agree_in_2d_and_3d() {
        let mesh2 = structured_quad(8, 8, 2.0, 1.0, false);
        let mat2 = LinearElastic::new(200e9, 0.3, ElasticityKind::PlaneStress).unwrap();
        let mut dir2 = Vec::new();
        for (node, p) in mesh2.nodes.iter().enumerate() {
            if p[0].abs() < 1e-14 {
                dir2.push((node, 0, 0.0));
                if p[1].abs() < 1e-14 {
                    dir2.push((node, 1, 0.0));
                }
            }
        }
        let nodal2 = [NodalForce {
            node: 40,
            force: [1.0e3, -2.0e3, 0.0],
        }];
        let traction2 = [SurfaceTraction {
            physical_name_or_tag: "right".into(),
            traction: [1.0e6, 0.0, 0.0],
        }];
        assert_linear_assembly_matches(
            &mesh2,
            &mat2,
            &dir2,
            &nodal2,
            &traction2,
            [2.0e3, -1.0e3, 0.0],
        );

        let mesh3 = structured_hex(4, 4, 4, 1.0, 1.0, 1.0, false);
        let mat3 = LinearElastic::new(200e9, 0.3, ElasticityKind::ThreeDimensional).unwrap();
        let mut dir3 = Vec::new();
        for (node, p) in mesh3.nodes.iter().enumerate() {
            if p[0].abs() < 1e-14 {
                dir3.push((node, 0, 0.0));
                if p[1].abs() < 1e-14 && p[2].abs() < 1e-14 {
                    dir3.push((node, 1, 0.0));
                    dir3.push((node, 2, 0.0));
                }
            }
        }
        let traction3 = [SurfaceTraction {
            physical_name_or_tag: "right".into(),
            traction: [1.0e5, 0.0, 0.0],
        }];
        assert_linear_assembly_matches(&mesh3, &mat3, &dir3, &[], &traction3, [0.0, 0.0, -10.0]);
    }
}
