//! Quasi-static phase-field fracture analysis (AT2) with staggered alternate
//! minimization.
//!
//! The damage variable `d` is a continuous P1 scalar field on shared nodes.
//! Nodes referenced by `fracture.initial_crack_group` are fixed to `d = 1`
//! and excluded from the phase-field free degrees of freedom. Each load step
//! alternates between a mechanically equilibrated displacement solve at fixed
//! damage, an irreversible history-field update `H = max(H_old, psi+)`, and a
//! linear phase-field solve at fixed displacement and history until the
//! mechanical residual, displacement increment and damage change satisfy their
//! tolerances. Converged load steps grow the increment up to
//! `nonlinear.max_increment`; failed attempts roll back to the last converged
//! displacement, damage and history state and retry with a halved increment
//! bounded by `nonlinear.min_increment`.

use serde::{Deserialize, Serialize};

use crate::assembly::{
    NodalForce, SurfaceTraction, integrate_surface_tractions, validate_vector_3d,
};
use crate::dof::DofMap;
use crate::error::FemError;
use crate::io::config::{CaseConfig, FractureConfig, NonlinearConfig};
use crate::io::{write_phase_field_json_result, write_phase_field_vtu_result};
use crate::material::{ElasticityKind, PhaseFieldAT2, PhaseFieldState, von_mises_stress};
use crate::mesh::{CellType, Mesh, MeshTopology};
use crate::parallel::{Parallelism, process_ordered};
use crate::solver::SpdSolver;
use crate::sparse::{
    FreeDofPattern, LowerCsrMatrix, NO_ENTRY, build_free_dof_pattern,
    build_free_dof_pattern_for_workspace,
};
use crate::validation::resolve_fracture_group_nodes;
use crate::workspace::{ElementData, FemWorkspace, with_element_scratch};

use super::{AnalysisReport, build_dirichlet_dofs, traction_resultant};

const MAX_STRAIN_DIM: usize = 6;
const MAX_MECHANICAL_ITERATIONS: usize = 25;
/// Cap for the mechanical sub-solve tolerance. Solving each mechanical
/// sub-problem tighter than the outer relative-residual tolerance keeps the
/// global reaction resultant (`sum` over free residuals) below the equilibrium
/// check tolerance, while the outer convergence test still uses the configured
/// `nonlinear.residual_tolerance`.
const MECHANICAL_SUBSOLVE_TOLERANCE: f64 = 1.0e-12;

/// Summary of one converged phase-field load step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhaseFieldLoadStepSummary {
    pub load_factor: f64,
    pub staggers: usize,
    pub max_damage: f64,
    pub relative_residual: f64,
    pub displacement_increment_norm: f64,
    pub max_displacement_norm: f64,
}

/// Result of a phase-field fracture analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseFieldAnalysisResult {
    pub report: AnalysisReport,
    pub u_full: Vec<f64>,
    pub reaction_forces: Vec<f64>,
    pub nodal_von_mises: Vec<f64>,
    pub nodal_damage: Vec<f64>,
    pub load_steps: Vec<PhaseFieldLoadStepSummary>,
    pub n_staggers: usize,
    pub n_cutbacks: usize,
}

impl PhaseFieldAnalysisResult {
    /// JSON report shape emitted by the CLI: base [`AnalysisReport`] fields plus
    /// phase-field load-step and stagger metadata.
    pub fn cli_report(&self) -> PhaseFieldCliReport {
        PhaseFieldCliReport {
            report: self.report.clone(),
            n_load_steps: self.load_steps.len(),
            n_staggers: self.n_staggers,
            n_cutbacks: self.n_cutbacks,
            final_load_factor: self
                .load_steps
                .last()
                .map(|step| step.load_factor)
                .unwrap_or(1.0),
            max_damage: self.nodal_damage.iter().copied().fold(0.0_f64, f64::max),
            load_steps: self.load_steps.clone(),
        }
    }
}

/// CLI stdout report for a phase-field fracture analysis.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PhaseFieldCliReport {
    #[serde(flatten)]
    pub report: AnalysisReport,
    pub n_load_steps: usize,
    pub n_staggers: usize,
    pub n_cutbacks: usize,
    pub final_load_factor: f64,
    pub max_damage: f64,
    pub load_steps: Vec<PhaseFieldLoadStepSummary>,
}

/// Pure phase-field fracture analysis entry point.
///
/// `solve` never reads or writes files; `run` delegates to `solve` and writes
/// the configured final-step VTU/JSON outputs only after a successful solve.
pub struct PhaseFieldStaticAnalysis;

impl PhaseFieldStaticAnalysis {
    pub fn solve(mesh: &Mesh, cfg: &CaseConfig) -> Result<PhaseFieldAnalysisResult, FemError> {
        let workspace = Workspace::new(mesh, cfg)?;
        workspace.solve(cfg)
    }

    /// Crate-private entry point used by the opt-in benchmark and determinism
    /// tests to compare serial and parallel assembly on the same input.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn solve_with_parallelism(
        mesh: &Mesh,
        cfg: &CaseConfig,
        parallelism: Parallelism,
    ) -> Result<PhaseFieldAnalysisResult, FemError> {
        let workspace = Workspace::new_with_parallelism(mesh, cfg, parallelism)?;
        workspace.solve(cfg)
    }

    pub fn run(mesh: &Mesh, cfg: &CaseConfig) -> Result<PhaseFieldAnalysisResult, FemError> {
        let result = Self::solve(mesh, cfg)?;
        if let Some(path) = &cfg.output_vtu {
            write_phase_field_vtu_result(path, mesh, &result)?;
        }
        if let Some(path) = &cfg.output_json {
            write_phase_field_json_result(path, &result)?;
        }
        Ok(result)
    }
}

struct Workspace<'a> {
    mesh: &'a Mesh,
    workspace: FemWorkspace<'a>,
    boundary_topology: Option<MeshTopology<'a>>,
    material: PhaseFieldAT2,
    fracture: FractureConfig,
    mech_dof_map: DofMap,
    phase_dof_map: DofMap,
    mechanical_pattern: FreeDofPattern,
    phase_pattern: FreeDofPattern,
    dirichlet: Vec<(usize, usize, f64)>,
    f_ext_unit: Vec<f64>,
    f_ext_free_unit_norm: f64,
    nodal_forces: Vec<NodalForce>,
    tractions: Vec<SurfaceTraction>,
    body_force: [f64; 3],
    parallelism: Parallelism,
    cell_gp_offsets: Vec<usize>,
}

struct MechanicalEvaluation {
    f_int: Vec<f64>,
    tangent: Option<LowerCsrMatrix>,
    psi_plus: Vec<f64>,
    gp_stress_3d: Vec<[f64; MAX_STRAIN_DIM]>,
}

struct MechanicalElementEvaluation {
    f_int: Vec<f64>,
    tangent: Option<Vec<f64>>,
    psi_plus: Vec<f64>,
    gp_stress_3d: Vec<[f64; MAX_STRAIN_DIM]>,
}

struct PhaseElementContribution {
    matrix: Vec<f64>,
    rhs: Vec<f64>,
    elim: Vec<f64>,
}

struct MechanicalOutcome {
    u: Vec<f64>,
    relative_residual: f64,
    psi_plus: Vec<f64>,
}

struct LoadStepOutcome {
    u_full: Vec<f64>,
    damage: Vec<f64>,
    history: Vec<f64>,
    summary: PhaseFieldLoadStepSummary,
}

struct LoadStepFailure {
    reason: String,
    relative_residual: f64,
    staggers: usize,
}

struct FieldSolvers {
    mechanical: SpdSolver,
    phase: SpdSolver,
}

impl FieldSolvers {
    fn new() -> Self {
        Self {
            mechanical: SpdSolver::new(),
            phase: SpdSolver::new(),
        }
    }
}

fn l2_norm(values: &[f64]) -> f64 {
    values.iter().map(|value| value * value).sum::<f64>().sqrt()
}

fn max_displacement_norm(u_full: &[f64], dim: usize) -> f64 {
    let mut max_norm = 0.0_f64;
    for node in u_full.chunks_exact(dim) {
        let mut norm_sq = 0.0_f64;
        for &value in node {
            norm_sq += value * value;
        }
        max_norm = max_norm.max(norm_sq.sqrt());
    }
    max_norm
}

fn validate_solver_config(nl: &NonlinearConfig) -> Result<(), FemError> {
    if let Some(violation) = nl.invariant_violations().into_iter().next() {
        return Err(FemError::Config(violation.message));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn merge_mechanical_evaluation(
    cell: &ElementData,
    scatter: &[usize],
    gp_offset: usize,
    contribution: MechanicalElementEvaluation,
    f_int: &mut [f64],
    tangent: &mut Option<LowerCsrMatrix>,
    psi_plus: &mut [f64],
    gp_stress_3d: &mut [[f64; MAX_STRAIN_DIM]],
) {
    let MechanicalElementEvaluation {
        f_int: local_f,
        tangent: local_tangent,
        psi_plus: local_psi_plus,
        gp_stress_3d: local_stress,
    } = contribution;
    let ndof = cell.dofs.len();
    for (col, &value) in local_f.iter().enumerate() {
        f_int[cell.dofs[col]] += value;
    }
    if let (Some(tangent_matrix), Some(local_tangent)) = (tangent.as_mut(), local_tangent) {
        for i in 0..ndof {
            for j in 0..ndof {
                let position = scatter[i * ndof + j];
                if position == NO_ENTRY {
                    continue;
                }
                let value = local_tangent[i * ndof + j];
                if value != 0.0 {
                    tangent_matrix.values_mut()[position] += value;
                }
            }
        }
    }
    let gp_len = cell.gauss.len();
    psi_plus[gp_offset..gp_offset + gp_len].copy_from_slice(&local_psi_plus);
    if !local_stress.is_empty() {
        gp_stress_3d[gp_offset..gp_offset + gp_len].copy_from_slice(&local_stress);
    }
}

impl<'a> Workspace<'a> {
    fn new(mesh: &'a Mesh, cfg: &CaseConfig) -> Result<Self, FemError> {
        Self::new_with_parallelism(mesh, cfg, Parallelism::Parallel)
    }

    fn new_with_parallelism(
        mesh: &'a Mesh,
        cfg: &CaseConfig,
        parallelism: Parallelism,
    ) -> Result<Self, FemError> {
        let fracture = cfg.fracture.clone().ok_or_else(|| {
            FemError::Config(
                "PhaseFieldStaticAnalysis requires a fracture configuration block".into(),
            )
        })?;
        if !fracture.model.is_supported() {
            return Err(FemError::Config(format!(
                "fracture.model must be \"PhaseFieldAT2\", got {:?}",
                fracture.model
            )));
        }
        if !fracture.damage_tolerance.is_finite() || fracture.damage_tolerance <= 0.0 {
            return Err(FemError::Config(format!(
                "fracture.damage_tolerance must be finite and positive, got {}",
                fracture.damage_tolerance
            )));
        }

        let linear = cfg.material()?;
        let material = PhaseFieldAT2::new(
            linear.youngs_modulus,
            linear.poisson_ratio,
            linear.kind,
            fracture.critical_energy_release_rate,
            fracture.length_scale,
            fracture.residual_stiffness,
        )?;
        let dimension_kind_supported = matches!(
            (mesh.dim, material.kind),
            (2, ElasticityKind::PlaneStrain) | (3, ElasticityKind::ThreeDimensional)
        );
        if !dimension_kind_supported {
            return Err(FemError::Config(format!(
                "phase-field solver supports 2D PlaneStrain (Tri3/Quad4) and 3D ThreeDimensional (Tet4/Hex8), got mesh.dim = {} and kind = {:?}",
                mesh.dim, material.kind
            )));
        }

        let domain_cells = mesh.domain_cells();
        if domain_cells.is_empty() {
            return Err(FemError::Config("mesh has no domain cells".into()));
        }
        for cell in &domain_cells {
            let supported_cell = matches!(
                (mesh.dim, cell.cell_type),
                (2, CellType::Tri3 | CellType::Quad4) | (3, CellType::Tet4 | CellType::Hex8)
            );
            if !supported_cell {
                return Err(FemError::Config(format!(
                    "phase-field solver does not support {:?} elements for mesh.dim = {}",
                    cell.cell_type, mesh.dim
                )));
            }
            if cell.nodes.len() != cell.cell_type.node_count()
                || cell.nodes.iter().any(|&node| node >= mesh.nodes.len())
            {
                return Err(FemError::Mesh(format!(
                    "invalid {:?} connectivity: {:?}",
                    cell.cell_type, cell.nodes
                )));
            }
        }

        let dirichlet = build_dirichlet_dofs(mesh, &cfg.dirichlet)?;
        let mut mech_dof_map = DofMap::new(mesh.nodes.len(), mesh.dim);
        for &(node, comp, value) in &dirichlet {
            mech_dof_map.add_dirichlet(node, comp, value)?;
        }
        mech_dof_map.finalize();
        if mech_dof_map.n_free == 0 {
            return Err(FemError::MissingConstraint(
                "no free degrees of freedom remain after applying Dirichlet constraints".into(),
            ));
        }

        let crack_nodes = match &fracture.initial_crack_group {
            Some(name) => resolve_fracture_group_nodes(mesh, name).map_err(|reason| {
                FemError::Config(format!(
                    "invalid fracture.initial_crack_group '{name}': {reason}"
                ))
            })?,
            None => Default::default(),
        };
        let mut phase_dof_map = DofMap::new(mesh.nodes.len(), 1);
        for node in crack_nodes {
            phase_dof_map.add_dirichlet(node, 0, 1.0)?;
        }
        phase_dof_map.finalize();

        let workspace = FemWorkspace::new(mesh)?;
        let mechanical_pattern = build_free_dof_pattern_for_workspace(
            &workspace,
            mech_dof_map.n_free,
            &mech_dof_map.free_index,
        )?;
        let phase_pattern = build_free_dof_pattern(
            phase_dof_map.n_free,
            workspace.cells().iter().map(|cell| cell.nodes.as_slice()),
            &phase_dof_map.free_index,
        )?;

        let nodal_forces: Vec<NodalForce> = cfg
            .nodal_forces
            .iter()
            .map(|nf| NodalForce {
                node: nf.node,
                force: nf.force,
            })
            .collect();
        let tractions: Vec<SurfaceTraction> = cfg
            .surface_tractions
            .iter()
            .map(|st| SurfaceTraction {
                physical_name_or_tag: st.group.clone(),
                traction: st.traction,
            })
            .collect();

        let boundary_topology = if tractions.is_empty() {
            None
        } else {
            Some(MeshTopology::for_analysis(mesh)?)
        };

        let n_total = mech_dof_map.n_total;
        let mut f_ext_unit = vec![0.0_f64; n_total];
        for nf in &nodal_forces {
            if nf.node >= mesh.nodes.len() {
                return Err(FemError::Mesh(format!(
                    "nodal force node index {} out of bounds (n_nodes = {})",
                    nf.node,
                    mesh.nodes.len()
                )));
            }
            validate_vector_3d(&nf.force, mesh.dim, "nodal force")?;
            for comp in 0..mesh.dim {
                f_ext_unit[nf.node * mesh.dim + comp] += nf.force[comp];
            }
        }
        integrate_surface_tractions(
            mesh,
            boundary_topology.as_ref(),
            &tractions,
            &mut f_ext_unit,
        )?;
        validate_vector_3d(&cfg.body_force, mesh.dim, "body force")?;
        for cell in workspace.cells() {
            for gp in &cell.gauss {
                for a in 0..cell.nodes.len() {
                    for comp in 0..mesh.dim {
                        f_ext_unit[cell.dofs[a * mesh.dim + comp]] +=
                            gp.shape[a] * cfg.body_force[comp] * gp.fac;
                    }
                }
            }
        }

        let mut f_ext_free_unit_norm_sq = 0.0_f64;
        for (free, &value) in mech_dof_map.free_index.iter().zip(&f_ext_unit) {
            if free.is_some() {
                f_ext_free_unit_norm_sq += value * value;
            }
        }
        let mut cell_gp_offsets = Vec::with_capacity(workspace.cells().len());
        let mut gp_offset = 0usize;
        for cell in workspace.cells() {
            cell_gp_offsets.push(gp_offset);
            gp_offset += cell.gauss.len();
        }

        Ok(Self {
            mesh,
            workspace,
            boundary_topology,
            material,
            fracture,
            mech_dof_map,
            phase_dof_map,
            mechanical_pattern,
            phase_pattern,
            dirichlet,
            f_ext_unit,
            f_ext_free_unit_norm: f_ext_free_unit_norm_sq.sqrt(),
            nodal_forces,
            tractions,
            body_force: cfg.body_force,
            parallelism,
            cell_gp_offsets,
        })
    }

    fn apply_prescribed(&self, u: &mut [f64], lambda: f64) {
        let dim = self.mesh.dim;
        for &(node, comp, value) in &self.dirichlet {
            u[node * dim + comp] = lambda * value;
        }
    }

    fn add_free_increment(&self, u: &mut [f64], delta_free: &[f64]) {
        for (value, free) in u.iter_mut().zip(&self.mech_dof_map.free_index) {
            if let Some(free_index) = *free {
                *value += delta_free[free_index];
            }
        }
    }

    fn free_residual(&self, f_int: &[f64], lambda: f64) -> Vec<f64> {
        let mut residual = vec![0.0_f64; self.mech_dof_map.n_free];
        for ((free, &f_int_value), &f_ext_value) in self
            .mech_dof_map
            .free_index
            .iter()
            .zip(f_int)
            .zip(&self.f_ext_unit)
        {
            if let Some(free_index) = *free {
                residual[free_index] = f_int_value - lambda * f_ext_value;
            }
        }
        residual
    }

    fn free_displacement_increment_norm(&self, new_u: &[f64], old_u: &[f64]) -> f64 {
        let mut sum_sq = 0.0_f64;
        for ((&new_value, &old_value), free) in
            new_u.iter().zip(old_u).zip(&self.mech_dof_map.free_index)
        {
            if free.is_some() {
                let diff = new_value - old_value;
                sum_sq += diff * diff;
            }
        }
        sum_sq.sqrt()
    }

    fn evaluate_mechanical(
        &self,
        u: &[f64],
        nodal_damage: &[f64],
        history: &[f64],
        need_tangent: bool,
        need_stress: bool,
    ) -> Result<MechanicalEvaluation, FemError> {
        let n_total = self.mech_dof_map.n_total;
        let n_gp = self.workspace.n_gp();
        let mut f_int = vec![0.0_f64; n_total];
        let mut psi_plus = vec![0.0_f64; n_gp];
        let mut gp_stress_3d = if need_stress {
            vec![[0.0_f64; MAX_STRAIN_DIM]; n_gp]
        } else {
            Vec::new()
        };
        let mut tangent = need_tangent.then(|| self.mechanical_pattern.zeros_matrix());
        let strain_dim = self.material.strain_dim();
        let material = &self.material;
        let cells = self.workspace.cells();
        let max_edof = self.workspace.max_edof();

        process_ordered(
            cells,
            self.parallelism,
            |cell, cell_index| {
                with_element_scratch(max_edof, |scratch| {
                    let scatter = self.mechanical_pattern.scatter_for_cell(cell_index);
                    let gp_offset = self.cell_gp_offsets[cell_index];
                    let ndof = cell.dofs.len();
                    let mut local_f = vec![0.0_f64; ndof];
                    let mut local_tangent = need_tangent.then(|| vec![0.0_f64; ndof * ndof]);
                    let mut local_psi_plus = Vec::with_capacity(cell.gauss.len());
                    let mut local_stress = if need_stress {
                        Vec::with_capacity(cell.gauss.len())
                    } else {
                        Vec::new()
                    };
                    let db_buf = &mut scratch[..ndof];

                    for (gp_local, gp) in cell.gauss.iter().enumerate() {
                        let gp_index = gp_offset + gp_local;
                        let mut strain = [0.0_f64; MAX_STRAIN_DIM];
                        for (row, strain_value) in strain.iter_mut().take(strain_dim).enumerate() {
                            let mut sum = 0.0_f64;
                            for col in 0..ndof {
                                sum += gp.b[(row, col)] * u[cell.dofs[col]];
                            }
                            *strain_value = sum;
                        }
                        let mut damage_gp = 0.0_f64;
                        for a in 0..cell.nodes.len() {
                            damage_gp += gp.shape[a] * nodal_damage[cell.nodes[a]];
                        }
                        let damage_gp = damage_gp.clamp(0.0, 1.0);
                        let state = PhaseFieldState {
                            history: history[gp_index],
                        };
                        let point = material
                            .update(&strain[..strain_dim], damage_gp, &state)
                            .map_err(|err| err.with_element_id(cell.cell_id))?;
                        local_psi_plus.push(point.psi_plus);
                        if need_stress {
                            local_stress.push(point.stress_3d);
                        }
                        let fac = gp.fac;
                        for (col, local_f_col) in local_f.iter_mut().enumerate().take(ndof) {
                            let mut value = 0.0_f64;
                            for row in 0..strain_dim {
                                value += gp.b[(row, col)] * point.stress[row];
                            }
                            *local_f_col += value * fac;
                        }
                        if let Some(local_tangent) = local_tangent.as_mut() {
                            let tangent = material
                                .tangent(&strain[..strain_dim], damage_gp)
                                .map_err(|err| err.with_element_id(cell.cell_id))?;
                            for (col, db_col) in db_buf.iter_mut().enumerate().take(ndof) {
                                for row in 0..strain_dim {
                                    let mut sum = 0.0_f64;
                                    for inner in 0..strain_dim {
                                        sum += tangent[(row, inner)] * gp.b[(inner, col)];
                                    }
                                    db_col[row] = sum;
                                }
                            }
                            for i in 0..ndof {
                                for (j, db_col) in db_buf.iter().enumerate().take(ndof) {
                                    let position = scatter[i * ndof + j];
                                    if position == NO_ENTRY {
                                        continue;
                                    }
                                    let mut value = 0.0_f64;
                                    for (row, &db_value) in
                                        db_col.iter().take(strain_dim).enumerate()
                                    {
                                        value += gp.b[(row, i)] * db_value;
                                    }
                                    if value != 0.0 {
                                        local_tangent[i * ndof + j] += value * fac;
                                    }
                                }
                            }
                        }
                    }

                    Ok(MechanicalElementEvaluation {
                        f_int: local_f,
                        tangent: local_tangent,
                        psi_plus: local_psi_plus,
                        gp_stress_3d: local_stress,
                    })
                })
            },
            |cell_index, contribution| {
                let cell = &cells[cell_index];
                let scatter = self.mechanical_pattern.scatter_for_cell(cell_index);
                let gp_offset = self.cell_gp_offsets[cell_index];
                merge_mechanical_evaluation(
                    cell,
                    scatter,
                    gp_offset,
                    contribution,
                    &mut f_int,
                    &mut tangent,
                    &mut psi_plus,
                    &mut gp_stress_3d,
                );
                Ok(())
            },
        )?;

        Ok(MechanicalEvaluation {
            f_int,
            tangent,
            psi_plus,
            gp_stress_3d,
        })
    }

    fn solve_mechanical(
        &self,
        u_start: &[f64],
        nodal_damage: &[f64],
        history: &[f64],
        lambda: f64,
        nl: &NonlinearConfig,
        solver: &mut SpdSolver,
    ) -> Result<MechanicalOutcome, String> {
        let mut u = u_start.to_vec();
        let mut evaluation = self
            .evaluate_mechanical(&u, nodal_damage, history, false, false)
            .map_err(|err| err.to_string())?;
        let initial_residual = self.free_residual(&evaluation.f_int, lambda);
        let r0_norm = l2_norm(&initial_residual);
        let f_ext_norm = lambda * self.f_ext_free_unit_norm;
        let elastic_force_scale = self.material.youngs_modulus
            * max_displacement_norm(&u, self.mesh.dim)
            * self.workspace.domain_volume().sqrt();
        let internal_force_norm = l2_norm(&evaluation.f_int);
        let roundoff_force_scale = if internal_force_norm <= 1e-12 * elastic_force_scale {
            elastic_force_scale
        } else {
            0.0
        };
        let denominator = f_ext_norm
            .max(r0_norm)
            .max(internal_force_norm)
            .max(roundoff_force_scale)
            .max(1e-30);
        let mut relative_residual = r0_norm / denominator;
        if !relative_residual.is_finite() {
            return Err("initial mechanical relative residual is non-finite".into());
        }

        let mechanical_tolerance = nl.residual_tolerance.min(MECHANICAL_SUBSOLVE_TOLERANCE);
        let mut iterations = 0usize;
        while relative_residual > mechanical_tolerance {
            if iterations >= MAX_MECHANICAL_ITERATIONS {
                return Err(format!(
                    "mechanical sub-solve did not converge within {MAX_MECHANICAL_ITERATIONS} iterations"
                ));
            }
            iterations += 1;
            let tangent_eval = self
                .evaluate_mechanical(&u, nodal_damage, history, true, false)
                .map_err(|err| format!("failed to assemble mechanical tangent: {err}"))?;
            let residual = self.free_residual(&tangent_eval.f_int, lambda);
            let residual_norm = l2_norm(&residual);
            relative_residual = residual_norm / denominator;
            if !relative_residual.is_finite() {
                return Err("mechanical relative residual is non-finite".into());
            }
            if relative_residual <= mechanical_tolerance {
                evaluation = tangent_eval;
                break;
            }
            let rhs: Vec<f64> = residual.iter().map(|value| -value).collect();
            let tangent = tangent_eval
                .tangent
                .as_ref()
                .ok_or_else(|| "mechanical tangent matrix was not assembled".to_string())?;
            let delta = solver
                .solve(tangent, &rhs)
                .map_err(|err| format!("reduced mechanical tangent solve failed: {err}"))?;
            if delta.iter().any(|value| !value.is_finite()) {
                return Err("mechanical increment contains non-finite values".into());
            }
            self.add_free_increment(&mut u, &delta);
            evaluation = self
                .evaluate_mechanical(&u, nodal_damage, history, false, false)
                .map_err(|err| err.to_string())?;
            let updated_residual = self.free_residual(&evaluation.f_int, lambda);
            relative_residual = l2_norm(&updated_residual) / denominator;
            if !relative_residual.is_finite() {
                return Err("mechanical relative residual is non-finite".into());
            }
        }

        Ok(MechanicalOutcome {
            u,
            relative_residual,
            psi_plus: evaluation.psi_plus,
        })
    }

    fn solve_phase_field(
        &self,
        history: &[f64],
        solver: &mut SpdSolver,
    ) -> Result<Vec<f64>, FemError> {
        let n_nodes = self.mesh.nodes.len();
        let n_free = self.phase_dof_map.n_free;
        if n_free == 0 {
            return Ok(self.phase_dof_map.prescribed_value.clone());
        }
        let gc_over_l = self.material.critical_energy_release_rate / self.material.length_scale;
        let gc_l = self.material.critical_energy_release_rate * self.material.length_scale;
        let mut matrix = self.phase_pattern.zeros_matrix();
        let mut rhs = vec![0.0_f64; n_free];
        let mut elim_rhs = vec![0.0_f64; n_free];
        let phase_dof_map = &self.phase_dof_map;
        let dim = self.mesh.dim;
        let cells = self.workspace.cells();

        process_ordered(
            cells,
            self.parallelism,
            |cell, cell_index| {
                let scatter = self.phase_pattern.scatter_for_cell(cell_index);
                let gp_offset = self.cell_gp_offsets[cell_index];
                let n = cell.nodes.len();
                let mut local_matrix = vec![0.0_f64; n * n];
                let mut local_rhs = vec![0.0_f64; n];
                let mut local_elim = vec![0.0_f64; n];

                for (gp_local, gp) in cell.gauss.iter().enumerate() {
                    let history_gp = history[gp_offset + gp_local];
                    let reaction = 2.0 * history_gp + gc_over_l;
                    let fac = gp.fac;
                    for a in 0..n {
                        let node_a = cell.nodes[a];
                        let shape_a = gp.shape[a];
                        let grad_a = gp.grads[a];
                        let free_a = phase_dof_map.free_index[node_a];
                        if free_a.is_some() {
                            local_rhs[a] += 2.0 * history_gp * shape_a * fac;
                        }
                        for b in 0..n {
                            let node_b = cell.nodes[b];
                            let grad_b = gp.grads[b];
                            let mut grad_dot = 0.0_f64;
                            for axis in 0..dim {
                                grad_dot += grad_a[axis] * grad_b[axis];
                            }
                            let local = (reaction * shape_a * gp.shape[b] + gc_l * grad_dot) * fac;
                            match (free_a, phase_dof_map.free_index[node_b]) {
                                (Some(_), Some(_)) => {
                                    let position = scatter[a * n + b];
                                    if position != NO_ENTRY {
                                        local_matrix[a * n + b] += local;
                                    }
                                }
                                (Some(_), None) => {
                                    local_elim[a] -= local * phase_dof_map.prescribed_value[node_b];
                                }
                                _ => {}
                            }
                        }
                    }
                }

                Ok(PhaseElementContribution {
                    matrix: local_matrix,
                    rhs: local_rhs,
                    elim: local_elim,
                })
            },
            |cell_index, contribution| {
                let cell = &cells[cell_index];
                let scatter = self.phase_pattern.scatter_for_cell(cell_index);
                let n = cell.nodes.len();
                for a in 0..n {
                    let node_a = cell.nodes[a];
                    let free_a = phase_dof_map.free_index[node_a];
                    if let Some(ri) = free_a {
                        rhs[ri] += contribution.rhs[a];
                        elim_rhs[ri] += contribution.elim[a];
                    }
                    for b in 0..n {
                        let node_b = cell.nodes[b];
                        if free_a.is_some() && phase_dof_map.free_index[node_b].is_some() {
                            let position = scatter[a * n + b];
                            if position != NO_ENTRY {
                                let value = contribution.matrix[a * n + b];
                                if value != 0.0 {
                                    matrix.values_mut()[position] += value;
                                }
                            }
                        }
                    }
                }
                Ok(())
            },
        )?;

        for i in 0..n_free {
            rhs[i] += elim_rhs[i];
        }
        let damage_free = solver.solve(&matrix, &rhs)?;
        let mut damage = vec![0.0_f64; n_nodes];
        for (node, value) in damage.iter_mut().enumerate() {
            if self.phase_dof_map.is_fixed[node] {
                *value = self.phase_dof_map.prescribed_value[node];
            } else if let Some(free_index) = self.phase_dof_map.free_index[node] {
                *value = damage_free[free_index].clamp(0.0, 1.0);
            }
        }
        Ok(damage)
    }

    fn solve(&self, cfg: &CaseConfig) -> Result<PhaseFieldAnalysisResult, FemError> {
        let nl = cfg.nonlinear_config();
        validate_solver_config(&nl)?;

        let dim = self.mesh.dim;
        let n_nodes = self.mesh.nodes.len();
        let mut u_full = vec![0.0_f64; self.mech_dof_map.n_total];
        let mut damage = self.phase_dof_map.prescribed_value.clone();
        let mut history = vec![0.0_f64; self.workspace.n_gp()];
        let mut load_steps: Vec<PhaseFieldLoadStepSummary> = Vec::new();
        let mut n_staggers = 0usize;
        let mut n_cutbacks = 0usize;
        let mut lambda = 0.0_f64;
        let mut increment = nl.initial_increment.min(1.0);
        let max_steps = nl.max_steps as usize;
        let max_iterations = nl.max_iterations as usize;
        let mut attempts = 0usize;
        let mut step_had_cutback = false;
        let mut solvers = FieldSolvers::new();
        let mut last_relative_residual = 0.0_f64;

        loop {
            if lambda >= 1.0 - 1e-12 {
                break;
            }
            let mut target = (lambda + increment).min(1.0);
            if 1.0 - target <= 1e-12 {
                target = 1.0;
            }
            if attempts >= max_steps {
                return Err(FemError::NonlinearSolveFailed {
                    load_factor: target,
                    iterations: n_staggers,
                    cutbacks: n_cutbacks,
                    relative_residual: last_relative_residual,
                    reason: format!(
                        "maximum number of load steps (max_steps = {}) reached before load factor {target:.6}",
                        nl.max_steps
                    ),
                });
            }
            attempts += 1;

            match self.solve_load_step(&u_full, &damage, &history, target, &nl, &mut solvers) {
                Ok(outcome) => {
                    let staggers = outcome.summary.staggers;
                    n_staggers += staggers;
                    last_relative_residual = outcome.summary.relative_residual;
                    u_full = outcome.u_full;
                    damage = outcome.damage;
                    history = outcome.history;
                    lambda = target;
                    load_steps.push(outcome.summary);
                    if !step_had_cutback && staggers <= max_iterations / 2 {
                        increment = (increment * 2.0).min(nl.max_increment);
                    }
                    step_had_cutback = false;
                }
                Err(failure) => {
                    n_staggers += failure.staggers;
                    last_relative_residual = failure.relative_residual;
                    // The failed attempt only mutated locals inside
                    // `solve_load_step`, so `u_full`, `damage` and `history`
                    // still hold the last converged state.
                    n_cutbacks += 1;
                    step_had_cutback = true;
                    let reduced_increment = increment * 0.5;
                    if reduced_increment < nl.min_increment {
                        return Err(FemError::NonlinearSolveFailed {
                            load_factor: target,
                            iterations: n_staggers,
                            cutbacks: n_cutbacks,
                            relative_residual: failure.relative_residual,
                            reason: format!(
                                "load step failed at load factor {target:.6}: {}; increment reduced to {reduced_increment:.3e}, below min_increment {:.3e}",
                                failure.reason, nl.min_increment
                            ),
                        });
                    }
                    increment = reduced_increment;
                }
            }
        }

        let final_eval = self.evaluate_mechanical(&u_full, &damage, &history, false, true)?;
        let n_total = self.mech_dof_map.n_total;
        let mut reaction_forces = vec![0.0_f64; n_total];
        for (dof, reaction) in reaction_forces.iter_mut().enumerate() {
            if self.mech_dof_map.is_fixed[dof] {
                *reaction = final_eval.f_int[dof] - self.f_ext_unit[dof];
            }
        }

        let mut reaction_sum = [0.0_f64; 3];
        for node in 0..n_nodes {
            for (component, reaction) in reaction_sum.iter_mut().enumerate().take(dim) {
                *reaction += reaction_forces[node * dim + component];
            }
        }

        let mut f_total = match &self.boundary_topology {
            Some(topology) => traction_resultant(topology, &self.tractions)?,
            None => [0.0_f64; 3],
        };
        for nf in &self.nodal_forces {
            for (component, &value) in f_total.iter_mut().take(dim).zip(nf.force.iter()) {
                *component += value;
            }
        }
        for (component, &value) in f_total.iter_mut().take(dim).zip(self.body_force.iter()) {
            *component += value * self.workspace.domain_volume();
        }
        let diff_norm = ((reaction_sum[0] + f_total[0]).powi(2)
            + (reaction_sum[1] + f_total[1]).powi(2)
            + (reaction_sum[2] + f_total[2]).powi(2))
        .sqrt();
        let f_norm = (f_total[0].powi(2) + f_total[1].powi(2) + f_total[2].powi(2)).sqrt();
        let reaction_l1_norm: f64 = reaction_sum.iter().map(|r| r.abs()).sum();
        let internal_force_norm = l2_norm(&final_eval.f_int);
        let max_disp_norm = max_displacement_norm(&u_full, dim);
        let elastic_force_scale =
            self.material.youngs_modulus * max_disp_norm * self.workspace.domain_volume().sqrt();
        let force_scale = f_norm
            .max(reaction_l1_norm)
            .max(internal_force_norm)
            .max(1e-30);
        let equilibrium_rel_error = if force_scale <= 1e-12 * elastic_force_scale.max(1e-30) {
            0.0
        } else {
            let net_load_scale = f_norm.max(0.5 * reaction_l1_norm);
            let denominator = if net_load_scale > 1e-8 * internal_force_norm {
                net_load_scale
            } else {
                net_load_scale.max(0.5 * internal_force_norm)
            }
            .max(1e-30);
            diff_norm / denominator
        };
        if !equilibrium_rel_error.is_finite() || equilibrium_rel_error > nl.residual_tolerance {
            return Err(FemError::NonlinearSolveFailed {
                load_factor: 1.0,
                iterations: n_staggers,
                cutbacks: n_cutbacks,
                relative_residual: last_relative_residual,
                reason: format!(
                    "global force equilibrium relative error {equilibrium_rel_error:.3e} exceeds residual tolerance {:.3e}",
                    nl.residual_tolerance
                ),
            });
        }

        let nodal_von_mises = self.nodal_von_mises(&final_eval.gp_stress_3d);
        let report = AnalysisReport {
            n_nodes,
            n_elements: self.workspace.cells().len(),
            n_total_dof: n_total,
            n_free_dof: self.mech_dof_map.n_free,
            relative_residual: last_relative_residual,
            equilibrium_rel_error,
            max_displacement_norm: max_disp_norm,
            reaction_sum,
        };

        Ok(PhaseFieldAnalysisResult {
            report,
            u_full,
            reaction_forces,
            nodal_von_mises,
            nodal_damage: damage,
            load_steps,
            n_staggers,
            n_cutbacks,
        })
    }

    fn solve_load_step(
        &self,
        u_prev: &[f64],
        damage_prev: &[f64],
        history_prev: &[f64],
        lambda: f64,
        nl: &NonlinearConfig,
        solvers: &mut FieldSolvers,
    ) -> Result<LoadStepOutcome, LoadStepFailure> {
        let mut u = u_prev.to_vec();
        self.apply_prescribed(&mut u, lambda);
        let mut damage = damage_prev.to_vec();
        let mut history = history_prev.to_vec();
        let max_iterations = nl.max_iterations as usize;
        let mut staggers = 0usize;
        let mut last_relative_residual = 0.0_f64;

        loop {
            if staggers >= max_iterations {
                return Err(LoadStepFailure {
                    reason: format!(
                        "staggered alternate minimization did not converge within max_iterations = {}",
                        nl.max_iterations
                    ),
                    relative_residual: last_relative_residual,
                    staggers,
                });
            }
            staggers += 1;

            let mechanical = self
                .solve_mechanical(&u, &damage, &history, lambda, nl, &mut solvers.mechanical)
                .map_err(|reason| LoadStepFailure {
                    reason: format!("mechanical sub-solve failed: {reason}"),
                    relative_residual: last_relative_residual,
                    staggers,
                })?;
            let displacement_increment_norm =
                self.free_displacement_increment_norm(&mechanical.u, &u);
            u = mechanical.u;
            last_relative_residual = mechanical.relative_residual;
            for (history_value, &psi_plus) in history.iter_mut().zip(&mechanical.psi_plus) {
                if psi_plus > *history_value {
                    *history_value = psi_plus;
                }
            }

            let new_damage = self
                .solve_phase_field(&history, &mut solvers.phase)
                .map_err(|err| LoadStepFailure {
                    reason: format!("phase-field sub-solve failed: {err}"),
                    relative_residual: last_relative_residual,
                    staggers,
                })?;
            let max_damage_change = damage
                .iter()
                .zip(&new_damage)
                .map(|(old, new)| (old - new).abs())
                .fold(0.0_f64, f64::max);
            if !max_damage_change.is_finite() {
                return Err(LoadStepFailure {
                    reason: "damage change is non-finite".into(),
                    relative_residual: last_relative_residual,
                    staggers,
                });
            }
            damage = new_damage;

            let converged = last_relative_residual <= nl.residual_tolerance
                && displacement_increment_norm <= nl.displacement_tolerance
                && max_damage_change <= self.fracture.damage_tolerance;
            if converged {
                // Final mechanical polish at the accepted damage makes the
                // reported displacement, reactions and degraded nodal stress
                // fields mutually consistent at equilibrium.
                let polish = self
                    .solve_mechanical(&u, &damage, &history, lambda, nl, &mut solvers.mechanical)
                    .map_err(|reason| LoadStepFailure {
                        reason: format!("mechanical polish failed: {reason}"),
                        relative_residual: last_relative_residual,
                        staggers,
                    })?;
                u = polish.u;
                last_relative_residual = polish.relative_residual;
                for (history_value, &psi_plus) in history.iter_mut().zip(&polish.psi_plus) {
                    if psi_plus > *history_value {
                        *history_value = psi_plus;
                    }
                }
                let max_damage = damage.iter().copied().fold(0.0_f64, f64::max);
                let summary = PhaseFieldLoadStepSummary {
                    load_factor: lambda,
                    staggers,
                    max_damage,
                    relative_residual: last_relative_residual,
                    displacement_increment_norm,
                    max_displacement_norm: max_displacement_norm(&u, self.mesh.dim),
                };
                return Ok(LoadStepOutcome {
                    u_full: u,
                    damage,
                    history,
                    summary,
                });
            }
        }
    }

    fn nodal_von_mises(&self, gp_stress_3d: &[[f64; MAX_STRAIN_DIM]]) -> Vec<f64> {
        let n_nodes = self.mesh.nodes.len();
        let mut stress_sum = vec![[0.0_f64; MAX_STRAIN_DIM]; n_nodes];
        let mut weight_sum = vec![0.0_f64; n_nodes];
        let mut gp_index = 0usize;
        for cell in self.workspace.cells() {
            for gp in &cell.gauss {
                let weight = gp.fac;
                let stress = gp_stress_3d[gp_index];
                for &node in &cell.nodes {
                    for component in 0..MAX_STRAIN_DIM {
                        stress_sum[node][component] += weight * stress[component];
                    }
                    weight_sum[node] += weight;
                }
                gp_index += 1;
            }
        }
        stress_sum
            .into_iter()
            .zip(&weight_sum)
            .map(|(stress, &weight)| {
                if weight > 0.0 {
                    let avg = [
                        stress[0] / weight,
                        stress[1] / weight,
                        stress[2] / weight,
                        stress[3] / weight,
                        stress[4] / weight,
                        stress[5] / weight,
                    ];
                    von_mises_stress(avg[0], avg[1], avg[2], avg[3], avg[4], avg[5])
                } else {
                    0.0
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::config::{DirichletSpec, FractureConfig, FractureModel, MaterialSpec};
    use crate::material::MaterialModel;
    use crate::mesh::{structured_hex, structured_quad};
    use approx::assert_abs_diff_eq;

    fn affine_dirichlet_for_test(
        mesh: &Mesh,
        strain_2d: [f64; 3],
        strain_3d: [f64; 6],
    ) -> Vec<DirichletSpec> {
        let mut specs = Vec::new();
        for (node, p) in mesh.nodes.iter().enumerate() {
            let on_boundary = if mesh.dim == 2 {
                p[0].abs() < 1e-12
                    || (p[0] - 1.0).abs() < 1e-12
                    || p[1].abs() < 1e-12
                    || (p[1] - 1.0).abs() < 1e-12
            } else {
                p[0].abs() < 1e-12
                    || (p[0] - 1.0).abs() < 1e-12
                    || p[1].abs() < 1e-12
                    || (p[1] - 1.0).abs() < 1e-12
                    || p[2].abs() < 1e-12
                    || (p[2] - 1.0).abs() < 1e-12
            };
            if !on_boundary {
                continue;
            }
            let displacement = if mesh.dim == 2 {
                [
                    strain_2d[0] * p[0] + 0.5 * strain_2d[2] * p[1],
                    strain_2d[1] * p[1] + 0.5 * strain_2d[2] * p[0],
                    0.0,
                ]
            } else {
                [
                    strain_3d[0] * p[0] + 0.5 * strain_3d[3] * p[1] + 0.5 * strain_3d[5] * p[2],
                    strain_3d[1] * p[1] + 0.5 * strain_3d[3] * p[0] + 0.5 * strain_3d[4] * p[2],
                    strain_3d[2] * p[2] + 0.5 * strain_3d[4] * p[1] + 0.5 * strain_3d[5] * p[0],
                ]
            };
            for (comp, &value) in displacement.iter().enumerate().take(mesh.dim) {
                specs.push(DirichletSpec {
                    group: None,
                    node: Some(node),
                    components: vec![comp],
                    value: Some(value),
                });
            }
        }
        specs
    }

    fn phase_field_case_config(
        kind: ElasticityKind,
        mesh: &Mesh,
        strain_2d: [f64; 3],
        strain_3d: [f64; 6],
    ) -> CaseConfig {
        CaseConfig {
            mesh_path: "unused.msh".into(),
            material: MaterialSpec {
                model: MaterialModel::LinearElastic,
                youngs_modulus: 210_000.0,
                poisson_ratio: 0.3,
                kind,
                yield_stress: None,
                hardening_modulus: None,
            },
            dirichlet: affine_dirichlet_for_test(mesh, strain_2d, strain_3d),
            surface_tractions: Vec::new(),
            nodal_forces: Vec::new(),
            body_force: [0.0, 0.0, 0.0],
            output_vtu: None,
            output_json: None,
            nonlinear: Some(NonlinearConfig {
                initial_increment: 0.25,
                ..NonlinearConfig::default()
            }),
            fracture: Some(FractureConfig {
                model: FractureModel::PhaseFieldAT2,
                critical_energy_release_rate: 2.7,
                length_scale: 0.1,
                residual_stiffness: 1.0e-8,
                initial_crack_group: None,
                damage_tolerance: 1.0e-6,
            }),
            shell: None,
            contact: None,
        }
    }

    fn assert_phase_field_results_agree(
        serial: &PhaseFieldAnalysisResult,
        parallel: &PhaseFieldAnalysisResult,
    ) {
        assert_eq!(serial.n_staggers, parallel.n_staggers);
        assert_eq!(serial.n_cutbacks, parallel.n_cutbacks);
        assert_eq!(serial.load_steps.len(), parallel.load_steps.len());
        for (got, expected) in parallel.u_full.iter().zip(&serial.u_full) {
            assert_abs_diff_eq!(*got, *expected, epsilon = 1e-10);
        }
        for (got, expected) in parallel.reaction_forces.iter().zip(&serial.reaction_forces) {
            assert_abs_diff_eq!(*got, *expected, epsilon = 1e-6);
        }
        for (got, expected) in parallel.nodal_von_mises.iter().zip(&serial.nodal_von_mises) {
            assert_abs_diff_eq!(*got, *expected, epsilon = 1e-6);
        }
        for (got, expected) in parallel.nodal_damage.iter().zip(&serial.nodal_damage) {
            assert_abs_diff_eq!(*got, *expected, epsilon = 1e-12);
        }
        for (got, expected) in parallel.load_steps.iter().zip(&serial.load_steps) {
            assert_abs_diff_eq!(got.load_factor, expected.load_factor, epsilon = 1e-14);
            assert_eq!(got.staggers, expected.staggers);
            assert_abs_diff_eq!(got.max_damage, expected.max_damage, epsilon = 1e-12);
            assert_abs_diff_eq!(
                got.relative_residual,
                expected.relative_residual,
                epsilon = 1e-12
            );
            assert_abs_diff_eq!(
                got.displacement_increment_norm,
                expected.displacement_increment_norm,
                epsilon = 1e-10
            );
            assert_abs_diff_eq!(
                got.max_displacement_norm,
                expected.max_displacement_norm,
                epsilon = 1e-10
            );
        }
        assert_abs_diff_eq!(
            parallel.report.relative_residual,
            serial.report.relative_residual,
            epsilon = 1e-12
        );
        assert_abs_diff_eq!(
            parallel.report.equilibrium_rel_error,
            serial.report.equilibrium_rel_error,
            epsilon = 1e-12
        );
    }

    #[test]
    fn serial_and_parallel_phase_field_assembly_agrees_in_2d_and_3d() {
        let quad = structured_quad(8, 8, 1.0, 1.0, false);
        let hex = structured_hex(4, 4, 4, 1.0, 1.0, 1.0, false);
        let cases: Vec<(ElasticityKind, Mesh, [f64; 3], [f64; 6])> = vec![
            (
                ElasticityKind::PlaneStrain,
                quad,
                [0.0005, -0.0001, 0.0001],
                [0.0; 6],
            ),
            (
                ElasticityKind::ThreeDimensional,
                hex,
                [0.0; 3],
                [0.0005, -0.0001, -0.0001, 0.0001, 0.0, 0.0],
            ),
        ];

        for (kind, mesh, strain_2d, strain_3d) in cases {
            let cfg = phase_field_case_config(kind, &mesh, strain_2d, strain_3d);
            let serial =
                PhaseFieldStaticAnalysis::solve_with_parallelism(&mesh, &cfg, Parallelism::Serial)
                    .unwrap_or_else(|err| panic!("serial phase-field solve failed: {err}"));
            let parallel = PhaseFieldStaticAnalysis::solve_with_parallelism(
                &mesh,
                &cfg,
                Parallelism::Parallel,
            )
            .unwrap_or_else(|err| panic!("parallel phase-field solve failed: {err}"));
            assert_phase_field_results_agree(&serial, &parallel);

            let parallel_repeat = PhaseFieldStaticAnalysis::solve_with_parallelism(
                &mesh,
                &cfg,
                Parallelism::Parallel,
            )
            .unwrap_or_else(|err| panic!("repeat parallel phase-field solve failed: {err}"));
            assert_phase_field_results_agree(&parallel, &parallel_repeat);
        }
    }
}
