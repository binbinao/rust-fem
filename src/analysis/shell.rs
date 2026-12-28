//! Linear static Quad4 MITC4 flat-facet shell analysis.
//!
//! Assembles 6-DOF/node shell stiffness and loads through the shared variable-DOF
//! layout, free-DOF CSR pattern, sparse SPD solver, and reaction recovery path
//! used by the continuum solver.

use serde::Serialize;

use nalgebra::DMatrix;

use super::{AnalysisReport, SHELL_DOF_PER_NODE, ShellAnalysisResult, build_shell_dirichlet_dofs};
use crate::assembly::{AssembledLinearSystem, solve_assembled_system_shell};
use crate::dof::DofMap;
use crate::element::shell_quad4::ShellQuad4;
use crate::error::FemError;
use crate::io::config::{CaseConfig, ShellConfig};
use crate::io::{write_shell_json_result, write_shell_vtu_result};
use crate::material::ElasticityKind;
use crate::mesh::Mesh;
use crate::parallel::{Parallelism, process_ordered};
use crate::sparse::{NO_ENTRY, build_free_dof_pattern_for_workspace};
use crate::validation::validate;
use crate::workspace::FemWorkspace;

/// CLI stdout report for a linear shell analysis: the base
/// [`AnalysisReport`] flattened at top level plus the shell solve summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShellCliReport {
    #[serde(flatten)]
    pub report: AnalysisReport,
    pub shell_element_count: usize,
    pub shell_dof_per_node: usize,
    pub shell_n_total_dof: usize,
    pub shell_n_free_dof: usize,
    pub shell_final_residual: f64,
    pub shell_thickness: f64,
    pub shell_pressure: f64,
}

impl ShellAnalysisResult {
    /// Build the CLI stdout report from a solved shell result and its shell
    /// configuration (thickness/pressure metadata).
    pub fn cli_report(&self, shell: &ShellConfig) -> ShellCliReport {
        ShellCliReport {
            report: self.report.clone(),
            shell_element_count: self.report.n_elements,
            shell_dof_per_node: SHELL_DOF_PER_NODE,
            shell_n_total_dof: self.report.n_total_dof,
            shell_n_free_dof: self.report.n_free_dof,
            shell_final_residual: self.report.relative_residual,
            shell_thickness: shell.thickness,
            shell_pressure: shell.pressure,
        }
    }
}

/// Pure linear static shell analysis entry point.
///
/// `solve` never reads or writes files; `run` delegates to `solve` and writes
/// VTU/JSON outputs only after a successful solve.
pub struct ShellStaticAnalysis;

struct ShellElementContribution {
    ke: DMatrix<f64>,
    load: Option<Vec<f64>>,
}

impl ShellStaticAnalysis {
    pub fn solve(mesh: &Mesh, cfg: &CaseConfig) -> Result<ShellAnalysisResult, FemError> {
        validate_shell_case(mesh, cfg)?;
        let shell = cfg
            .shell
            .ok_or_else(|| FemError::Config("shell configuration block is required".into()))?;
        let material = cfg.material()?;

        let n_nodes = mesh.nodes.len();
        let dof_counts = vec![SHELL_DOF_PER_NODE; n_nodes];
        let mut dof_map = DofMap::from_dof_counts(&dof_counts)?;
        let dirichlet = build_shell_dirichlet_dofs(mesh, &cfg.dirichlet)?;
        for (node, comp, value) in dirichlet {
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
        for nf in &cfg.nodal_forces {
            for (comp, &force) in nf.force.iter().enumerate().take(3) {
                let dof = dof_map.dof_index(nf.node, comp)?;
                f_ext_full[dof] += force;
            }
        }

        let workspace = FemWorkspace::new_shell(mesh)?;
        let free_pattern =
            build_free_dof_pattern_for_workspace(&workspace, dof_map.n_free, &dof_map.free_index)?;
        let mut matrix = free_pattern.zeros_matrix();
        let mut elim_rhs = vec![0.0_f64; dof_map.n_free];
        let cells = workspace.cells();
        let mut elem_cache: Vec<(DMatrix<f64>, Vec<usize>)> = Vec::with_capacity(cells.len());
        let shell_element = ShellQuad4;
        let thickness = shell.thickness;
        let pressure = shell.pressure;

        process_ordered(
            cells,
            Parallelism::Parallel,
            |element, _cell_index| {
                let coords: Vec<[f64; 3]> =
                    element.nodes.iter().map(|&node| mesh.nodes[node]).collect();
                let response =
                    shell_element.compute(element.cell_id, &coords, &material, thickness)?;
                let load = if pressure == 0.0 {
                    None
                } else {
                    Some(shell_element.pressure_load(element.cell_id, &coords, pressure)?)
                };
                Ok(ShellElementContribution {
                    ke: response.ke,
                    load,
                })
            },
            |cell_index, contribution| {
                let element = &cells[cell_index];
                let n_edof = element.dofs.len();
                if contribution.ke.nrows() != n_edof || contribution.ke.ncols() != n_edof {
                    return Err(FemError::Config(format!(
                        "shell element stiffness dimension {}x{} does not match expected {n_edof}",
                        contribution.ke.nrows(),
                        contribution.ke.ncols()
                    )));
                }
                if let Some(load) = &contribution.load
                    && load.len() != n_edof
                {
                    return Err(FemError::Config(format!(
                        "shell element load length {} does not match expected {n_edof}",
                        load.len()
                    )));
                }

                let scatter = free_pattern.scatter_for_cell(cell_index);
                let ke = &contribution.ke;
                for i in 0..n_edof {
                    let global_i = element.dofs[i];
                    let Some(row) = dof_map.free_index[global_i] else {
                        continue;
                    };
                    for j in 0..n_edof {
                        let global_j = element.dofs[j];
                        let kval = ke[(i, j)];
                        if dof_map.free_index[global_j].is_some() {
                            let position = scatter[i * n_edof + j];
                            if position != NO_ENTRY {
                                matrix.values_mut()[position] += kval;
                            }
                        } else {
                            elim_rhs[row] -= kval * dof_map.prescribed_value[global_j];
                        }
                    }
                }
                if let Some(load) = contribution.load {
                    for (local, &value) in load.iter().enumerate() {
                        f_ext_full[element.dofs[local]] += value;
                    }
                }
                elem_cache.push((contribution.ke, element.dofs.clone()));
                Ok(())
            },
        )?;

        let mut b_free = vec![0.0_f64; dof_map.n_free];
        for (dof, &ext_val) in f_ext_full.iter().enumerate() {
            if let Some(free) = dof_map.free_index[dof] {
                b_free[free] = ext_val + elim_rhs[free];
            }
        }

        let mut f_total = [0.0_f64; 3];
        for node in 0..n_nodes {
            let base = node * SHELL_DOF_PER_NODE;
            for (k, force) in f_total.iter_mut().enumerate() {
                *force += f_ext_full[base + k];
            }
        }

        let n_elements = cells.len();
        let assembled = AssembledLinearSystem {
            dof_map,
            matrix,
            b_free,
            f_ext_full,
            elem_cache,
        };
        let (res, internal_force_scale) = solve_assembled_system_shell(assembled)?;
        if !res.relative_residual.is_finite() || res.relative_residual >= 1e-10 {
            return Err(FemError::SolverFailed(format!(
                "relative shell residual {} exceeds 1e-10",
                res.relative_residual
            )));
        }

        let mut reaction_sum = [0.0_f64; 3];
        for node in 0..n_nodes {
            let base = node * SHELL_DOF_PER_NODE;
            for (k, sum) in reaction_sum.iter_mut().enumerate() {
                *sum += res.reaction_forces[base + k];
            }
        }

        let diff_norm = ((reaction_sum[0] + f_total[0]).powi(2)
            + (reaction_sum[1] + f_total[1]).powi(2)
            + (reaction_sum[2] + f_total[2]).powi(2))
        .sqrt();
        let f_norm = (f_total[0].powi(2) + f_total[1].powi(2) + f_total[2].powi(2)).sqrt();
        let reaction_l1_norm: f64 = reaction_sum.iter().map(|r| r.abs()).sum();
        // Include the full constraint-reaction magnitude over translational
        // DOFs only (rotational reactions carry moment units and must not
        // enter the force equilibrium floor) so opposing reactions that cancel
        // in `reaction_sum` (e.g. pure prescribed-rotation cases with no
        // external load) still scale the equilibrium error properly.
        let mut reaction_translation_scale = 0.0_f64;
        for node in 0..n_nodes {
            let base = node * SHELL_DOF_PER_NODE;
            for reaction in &res.reaction_forces[base..base + 3] {
                reaction_translation_scale += reaction.abs();
            }
        }
        let denom = f_norm
            .max(0.5 * reaction_l1_norm)
            .max(0.5 * reaction_translation_scale)
            .max(1e-30);
        let force_relative_error = diff_norm / denom;
        // In the thin-shell limit the shear/bending penalty ratio makes internal
        // nodal-force terms many orders larger than the external load, so the
        // residual sum floor scales with `||K_ff||_F ||u_f|| + ||b_f||` rather
        // than with the external force alone. Accept a force-balanced result
        // when either the external-force-relative or stiffness-scaled check is
        // tight; report the tighter of the two dimensionless measures.
        let stiffness_scaled_error = if internal_force_scale > 0.0 {
            diff_norm / internal_force_scale
        } else {
            force_relative_error
        };
        let equilibrium_rel_error = force_relative_error.min(stiffness_scaled_error);
        if !equilibrium_rel_error.is_finite()
            || !(force_relative_error < 1e-10 || stiffness_scaled_error < 1e-12)
        {
            return Err(FemError::SolverFailed(
                "global force equilibrium check failed".into(),
            ));
        }

        let mut max_displacement_norm: f64 = 0.0;
        for node in 0..n_nodes {
            let base = node * SHELL_DOF_PER_NODE;
            let norm_sq = res.u_full[base].powi(2)
                + res.u_full[base + 1].powi(2)
                + res.u_full[base + 2].powi(2);
            max_displacement_norm = max_displacement_norm.max(norm_sq.sqrt());
        }

        let report = AnalysisReport {
            n_nodes,
            n_elements,
            n_total_dof: n_nodes * SHELL_DOF_PER_NODE,
            n_free_dof: res.n_free,
            relative_residual: res.relative_residual,
            equilibrium_rel_error,
            max_displacement_norm,
            reaction_sum,
        };
        let result = ShellAnalysisResult {
            report,
            u_full: res.u_full,
            reaction_forces: res.reaction_forces,
        };
        result.validate_contract()?;
        Ok(result)
    }

    pub fn run(mesh: &Mesh, cfg: &CaseConfig) -> Result<ShellAnalysisResult, FemError> {
        let result = Self::solve(mesh, cfg)?;
        let shell = cfg
            .shell
            .ok_or_else(|| FemError::Config("shell configuration block is required".into()))?;
        if let Some(out_path) = &cfg.output_vtu {
            write_shell_vtu_result(out_path, mesh, &result)?;
        }
        if let Some(out_path) = &cfg.output_json {
            write_shell_json_result(out_path, &result, &shell)?;
        }
        Ok(result)
    }
}

fn validate_shell_case(mesh: &Mesh, cfg: &CaseConfig) -> Result<(), FemError> {
    let issues = validate(mesh, cfg);
    if !issues.is_empty() {
        let details = issues
            .iter()
            .map(|issue| format!("{}: {}", issue.code, issue.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(FemError::Config(format!(
            "shell case validation failed: {details}"
        )));
    }
    if cfg.material.kind != ElasticityKind::Shell {
        return Err(FemError::Config(
            "shell analysis requires material.kind = \"Shell\"".into(),
        ));
    }
    Ok(())
}
