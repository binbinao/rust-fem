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

use std::collections::BTreeMap;

use nalgebra::DMatrix;
use serde::{Deserialize, Serialize};

use crate::assembly::{
    NodalForce, SurfaceTraction, integrate_surface_traction, validate_vector_3d,
};
use crate::dof::DofMap;
use crate::element::element_for_cell;
use crate::error::FemError;
use crate::io::config::{CaseConfig, FractureConfig, NonlinearConfig};
use crate::io::{write_phase_field_json_result, write_phase_field_vtu_result};
use crate::material::{
    ElasticityKind, LinearElastic, PhaseFieldAT2, PhaseFieldState, von_mises_stress,
};
use crate::mesh::{CellType, Mesh};
use crate::solver::solve_spd_triplets;
use crate::validation::resolve_fracture_group_nodes;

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

struct GaussData {
    fac: f64,
    shape: Vec<f64>,
    b: DMatrix<f64>,
    grads: Vec<[f64; 3]>,
}

struct ElementData {
    cell_id: usize,
    nodes: Vec<usize>,
    dofs: Vec<usize>,
    gauss: Vec<GaussData>,
}

struct Workspace<'a> {
    mesh: &'a Mesh,
    material: PhaseFieldAT2,
    fracture: FractureConfig,
    mech_dof_map: DofMap,
    phase_dof_map: DofMap,
    dirichlet: Vec<(usize, usize, f64)>,
    cells: Vec<ElementData>,
    n_gp: usize,
    f_ext_unit: Vec<f64>,
    f_ext_free_unit_norm: f64,
    nodal_forces: Vec<NodalForce>,
    tractions: Vec<SurfaceTraction>,
    body_force: [f64; 3],
    domain_vol: f64,
}

struct MechanicalEvaluation {
    f_int: Vec<f64>,
    tangent_lower: Vec<(usize, usize, f64)>,
    psi_plus: Vec<f64>,
    gp_stress_3d: Vec<[f64; MAX_STRAIN_DIM]>,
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

impl<'a> Workspace<'a> {
    fn new(mesh: &'a Mesh, cfg: &CaseConfig) -> Result<Self, FemError> {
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

        let dummy_kind = match mesh.dim {
            2 => ElasticityKind::PlaneStrain,
            _ => ElasticityKind::ThreeDimensional,
        };
        let dummy = LinearElastic::new(1.0, 0.0, dummy_kind)?;
        let strain_dim = material.strain_dim();
        let mut cells = Vec::with_capacity(domain_cells.len());
        let mut n_gp = 0usize;
        let mut domain_vol = 0.0_f64;
        for cell in domain_cells {
            let elem = element_for_cell(cell.cell_type)?;
            let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&node| mesh.nodes[node]).collect();
            let resp = elem
                .compute(&coords, &dummy)
                .map_err(|err| err.with_element_id(cell.id))?;
            let mut gauss = Vec::with_capacity(resp.gauss.len());
            for gp in &resp.gauss {
                let b = elem
                    .strain_disp_at(&gp.local_coords, &coords)
                    .map_err(|err| err.with_element_id(cell.id))?;
                let shape = elem.shape_at(&gp.local_coords);
                let expected_edof = cell.nodes.len() * mesh.dim;
                if b.nrows() != strain_dim
                    || b.ncols() != expected_edof
                    || shape.len() != cell.nodes.len()
                {
                    return Err(FemError::Config(format!(
                        "element {:?} produced incompatible field dimensions",
                        cell.cell_type
                    )));
                }
                let fac = gp.weight * gp.det_j;
                if !fac.is_finite() || fac <= 0.0 {
                    return Err(FemError::NegativeJacobian {
                        element_id: cell.id,
                        det_j: gp.det_j,
                    });
                }
                let mut grads = Vec::with_capacity(cell.nodes.len());
                for a in 0..cell.nodes.len() {
                    let mut grad = [0.0_f64; 3];
                    for axis in 0..mesh.dim {
                        grad[axis] = b[(axis, mesh.dim * a + axis)];
                    }
                    grads.push(grad);
                }
                domain_vol += fac;
                gauss.push(GaussData {
                    fac,
                    shape,
                    b,
                    grads,
                });
            }
            let mut dofs = Vec::with_capacity(cell.nodes.len() * mesh.dim);
            for &node in &cell.nodes {
                for comp in 0..mesh.dim {
                    dofs.push(node * mesh.dim + comp);
                }
            }
            n_gp += gauss.len();
            cells.push(ElementData {
                cell_id: cell.id,
                nodes: cell.nodes.clone(),
                dofs,
                gauss,
            });
        }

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
        for st in &tractions {
            integrate_surface_traction(mesh, st, &mut f_ext_unit)?;
        }
        validate_vector_3d(&cfg.body_force, mesh.dim, "body force")?;
        for cell in &cells {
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

        Ok(Self {
            mesh,
            material,
            fracture,
            mech_dof_map,
            phase_dof_map,
            dirichlet,
            cells,
            n_gp,
            f_ext_unit,
            f_ext_free_unit_norm: f_ext_free_unit_norm_sq.sqrt(),
            nodal_forces,
            tractions,
            body_force: cfg.body_force,
            domain_vol,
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
        let mut f_int = vec![0.0_f64; n_total];
        let mut psi_plus = vec![0.0_f64; self.n_gp];
        let mut gp_stress_3d = if need_stress {
            vec![[0.0_f64; MAX_STRAIN_DIM]; self.n_gp]
        } else {
            Vec::new()
        };
        let mut k_lower: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        let max_edof = self
            .cells
            .iter()
            .map(|cell| cell.dofs.len())
            .max()
            .unwrap_or(0);
        let strain_dim = self.material.strain_dim();
        let mut db_buf = if need_tangent {
            vec![[0.0_f64; MAX_STRAIN_DIM]; max_edof]
        } else {
            Vec::new()
        };
        let mut gp_index = 0usize;

        for cell in &self.cells {
            let ndof = cell.dofs.len();
            for gp in &cell.gauss {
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
                let point = self
                    .material
                    .update(&strain[..strain_dim], damage_gp, &state)
                    .map_err(|err| err.with_element_id(cell.cell_id))?;
                psi_plus[gp_index] = point.psi_plus;
                if need_stress {
                    gp_stress_3d[gp_index] = point.stress_3d;
                }
                let fac = gp.fac;
                for col in 0..ndof {
                    let mut value = 0.0_f64;
                    for row in 0..strain_dim {
                        value += gp.b[(row, col)] * point.stress[row];
                    }
                    f_int[cell.dofs[col]] += value * fac;
                }
                if need_tangent {
                    let tangent = self
                        .material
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
                        let global_i = cell.dofs[i];
                        let Some(row_i) = self.mech_dof_map.free_index[global_i] else {
                            continue;
                        };
                        for (j, db_col) in db_buf.iter().enumerate().take(ndof) {
                            let global_j = cell.dofs[j];
                            let Some(col_j) = self.mech_dof_map.free_index[global_j] else {
                                continue;
                            };
                            if row_i < col_j {
                                continue;
                            }
                            let mut value = 0.0_f64;
                            for (row, &db_value) in db_col.iter().take(strain_dim).enumerate() {
                                value += gp.b[(row, i)] * db_value;
                            }
                            if value != 0.0 {
                                *k_lower.entry((row_i, col_j)).or_insert(0.0) += value * fac;
                            }
                        }
                    }
                }
                gp_index += 1;
            }
        }

        let tangent_lower = if need_tangent {
            k_lower
                .into_iter()
                .map(|((row, col), value)| (row, col, value))
                .collect()
        } else {
            Vec::new()
        };
        Ok(MechanicalEvaluation {
            f_int,
            tangent_lower,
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
            * self.domain_vol.sqrt();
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
            let delta =
                solve_spd_triplets(self.mech_dof_map.n_free, &tangent_eval.tangent_lower, &rhs)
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

    fn solve_phase_field(&self, history: &[f64]) -> Result<Vec<f64>, FemError> {
        let n_nodes = self.mesh.nodes.len();
        let n_free = self.phase_dof_map.n_free;
        if n_free == 0 {
            return Ok(self.phase_dof_map.prescribed_value.clone());
        }
        let gc_over_l = self.material.critical_energy_release_rate / self.material.length_scale;
        let gc_l = self.material.critical_energy_release_rate * self.material.length_scale;
        let mut k_lower: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        let mut rhs = vec![0.0_f64; n_free];
        let mut elim_rhs = vec![0.0_f64; n_free];
        let mut gp_index = 0usize;

        for cell in &self.cells {
            let n = cell.nodes.len();
            for gp in &cell.gauss {
                let history_gp = history[gp_index];
                let reaction = 2.0 * history_gp + gc_over_l;
                let fac = gp.fac;
                for a in 0..n {
                    let node_a = cell.nodes[a];
                    let shape_a = gp.shape[a];
                    let grad_a = gp.grads[a];
                    let free_a = self.phase_dof_map.free_index[node_a];
                    if let Some(ri) = free_a {
                        rhs[ri] += 2.0 * history_gp * shape_a * fac;
                    }
                    for b in 0..n {
                        let node_b = cell.nodes[b];
                        let grad_b = gp.grads[b];
                        let mut grad_dot = 0.0_f64;
                        for axis in 0..self.mesh.dim {
                            grad_dot += grad_a[axis] * grad_b[axis];
                        }
                        let local = (reaction * shape_a * gp.shape[b] + gc_l * grad_dot) * fac;
                        match (free_a, self.phase_dof_map.free_index[node_b]) {
                            (Some(ri), Some(col_j)) => {
                                if ri >= col_j {
                                    *k_lower.entry((ri, col_j)).or_insert(0.0) += local;
                                }
                            }
                            (Some(ri), None) => {
                                elim_rhs[ri] -= local * self.phase_dof_map.prescribed_value[node_b];
                            }
                            _ => {}
                        }
                    }
                }
                gp_index += 1;
            }
        }

        for i in 0..n_free {
            rhs[i] += elim_rhs[i];
        }
        let triplets: Vec<(usize, usize, f64)> = k_lower
            .into_iter()
            .map(|((row, col), value)| (row, col, value))
            .collect();
        let damage_free = solve_spd_triplets(n_free, &triplets, &rhs)?;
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
        let mut history = vec![0.0_f64; self.n_gp];
        let mut load_steps: Vec<PhaseFieldLoadStepSummary> = Vec::new();
        let mut n_staggers = 0usize;
        let mut n_cutbacks = 0usize;
        let mut lambda = 0.0_f64;
        let mut increment = nl.initial_increment.min(1.0);
        let max_steps = nl.max_steps as usize;
        let max_iterations = nl.max_iterations as usize;
        let mut attempts = 0usize;
        let mut step_had_cutback = false;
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

            match self.solve_load_step(&u_full, &damage, &history, target, &nl) {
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

        let mut f_total = traction_resultant(self.mesh, &self.tractions)?;
        for nf in &self.nodal_forces {
            for (component, &value) in f_total.iter_mut().take(dim).zip(nf.force.iter()) {
                *component += value;
            }
        }
        for (component, &value) in f_total.iter_mut().take(dim).zip(self.body_force.iter()) {
            *component += value * self.domain_vol;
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
            self.material.youngs_modulus * max_disp_norm * self.domain_vol.sqrt();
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
            n_elements: self.cells.len(),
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
                .solve_mechanical(&u, &damage, &history, lambda, nl)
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
                .solve_phase_field(&history)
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
                    .solve_mechanical(&u, &damage, &history, lambda, nl)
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
        for cell in &self.cells {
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
