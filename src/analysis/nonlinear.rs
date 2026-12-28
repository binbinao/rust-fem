//! Nonlinear static analysis for J2 plasticity on 2D PlaneStrain (Tri3/Quad4)
//! and 3D ThreeDimensional (Tet4/Hex8) meshes.
//!
//! The solver is load-controlled: it applies proportional Dead Loads and scaled
//! non-zero Dirichlet values from load factor 0 to 1 using Newton–Raphson with
//! backtracking line search and consistent algorithmic tangents. Material
//! history is only committed after a load step converges.

use std::collections::BTreeMap;

use nalgebra::DMatrix;
use serde::{Deserialize, Serialize};

use crate::assembly::{
    NodalForce, SurfaceTraction, integrate_surface_traction, validate_vector_3d,
};
use crate::dof::DofMap;
use crate::element::element_for_cell;
use crate::error::FemError;
use crate::io::config::{CaseConfig, NonlinearConfig};
use crate::io::{write_nonlinear_json_result, write_nonlinear_vtu_result};
use crate::material::{
    ElasticityKind, J2Plasticity, J2State, LinearElastic, NeoHookean, ResolvedMaterial,
    von_mises_stress,
};
use crate::mesh::{CellType, Mesh};
use crate::solver::solve_spd_triplets;

use super::{AnalysisReport, build_dirichlet_dofs, traction_resultant};

const MAX_STRAIN_DIM: usize = 6;
const MAX_GRAD_COMPONENTS: usize = 9;
const ARMIJO_SLOPE: f64 = 1.0e-4;
const MAX_BACKTRACKS: usize = 30;

/// Summary of one converged load step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadStepSummary {
    pub load_factor: f64,
    pub iterations: usize,
    pub relative_residual: f64,
    pub displacement_increment_norm: f64,
    pub max_displacement_norm: f64,
}

/// Result of a nonlinear static analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct NonlinearAnalysisResult {
    pub report: AnalysisReport,
    pub u_full: Vec<f64>,
    pub reaction_forces: Vec<f64>,
    pub nodal_von_mises: Vec<f64>,
    pub nodal_equivalent_plastic_strain: Option<Vec<f64>>,
    pub load_steps: Vec<LoadStepSummary>,
    pub n_newton_iterations: usize,
    pub n_cutbacks: usize,
}

impl NonlinearAnalysisResult {
    /// JSON report shape emitted by the CLI: base [`AnalysisReport`] fields plus
    /// nonlinear load-step metadata.
    pub fn cli_report(&self) -> NonlinearCliReport {
        NonlinearCliReport {
            report: self.report.clone(),
            n_load_steps: self.load_steps.len(),
            n_newton_iterations: self.n_newton_iterations,
            n_cutbacks: self.n_cutbacks,
            final_load_factor: self
                .load_steps
                .last()
                .map(|step| step.load_factor)
                .unwrap_or(1.0),
            load_steps: self.load_steps.clone(),
        }
    }
}

/// CLI stdout report for a nonlinear analysis.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NonlinearCliReport {
    #[serde(flatten)]
    pub report: AnalysisReport,
    pub n_load_steps: usize,
    pub n_newton_iterations: usize,
    pub n_cutbacks: usize,
    pub final_load_factor: f64,
    pub load_steps: Vec<LoadStepSummary>,
}

/// Pure nonlinear static analysis entry point.
///
/// `solve` never reads or writes files; `run` delegates to `solve` and writes
/// the configured final-step VTU/JSON outputs only after a successful solve.
pub struct NonlinearStaticAnalysis;

impl NonlinearStaticAnalysis {
    pub fn solve(mesh: &Mesh, cfg: &CaseConfig) -> Result<NonlinearAnalysisResult, FemError> {
        let workspace = Workspace::new(mesh, cfg)?;
        workspace.solve(cfg)
    }

    pub fn run(mesh: &Mesh, cfg: &CaseConfig) -> Result<NonlinearAnalysisResult, FemError> {
        let result = Self::solve(mesh, cfg)?;
        if let Some(path) = &cfg.output_vtu {
            write_nonlinear_vtu_result(path, mesh, &result)?;
        }
        if let Some(path) = &cfg.output_json {
            write_nonlinear_json_result(path, &result)?;
        }
        Ok(result)
    }
}

struct GaussData {
    fac: f64,
    shape: Vec<f64>,
    b: DMatrix<f64>,
    /// Reference-configuration shape gradients `dN_a/dX_J` (2D uses `[dN/dX, dN/dY, 0]`).
    grads: Vec<[f64; 3]>,
}

struct ElementData {
    cell_id: usize,
    nodes: Vec<usize>,
    dofs: Vec<usize>,
    gauss: Vec<GaussData>,
}

#[derive(Clone, Copy)]
enum NonlinearMaterial {
    J2(J2Plasticity),
    NeoHookean(NeoHookean),
}

impl NonlinearMaterial {
    fn kind(&self) -> ElasticityKind {
        match self {
            Self::J2(material) => material.kind,
            Self::NeoHookean(material) => material.kind,
        }
    }
}

struct Workspace<'a> {
    mesh: &'a Mesh,
    material: NonlinearMaterial,
    strain_dim: usize,
    dof_map: DofMap,
    dirichlet: Vec<(usize, usize, f64)>,
    cells: Vec<ElementData>,
    max_edof: usize,
    n_gp: usize,
    f_ext_unit: Vec<f64>,
    f_ext_free_unit_norm: f64,
    nodal_forces: Vec<NodalForce>,
    tractions: Vec<SurfaceTraction>,
    body_force: [f64; 3],
    domain_vol: f64,
}

struct Evaluation {
    f_int: Vec<f64>,
    tangent_lower: Vec<(usize, usize, f64)>,
    trial_states: Vec<J2State>,
    gp_stress_3d: Vec<[f64; MAX_STRAIN_DIM]>,
}

struct LoadStepOutcome {
    u_full: Vec<f64>,
    trial_states: Vec<J2State>,
    iterations: usize,
    summary: LoadStepSummary,
}

struct LoadStepFailure {
    reason: String,
    relative_residual: f64,
    iterations: usize,
}

#[derive(Debug)]
struct AcceptedTrial {
    u: Vec<f64>,
    trial_states: Vec<J2State>,
    relative_residual: f64,
    increment_norm: f64,
    converged: bool,
}

struct LineSearchTrial {
    u: Vec<f64>,
    trial_states: Vec<J2State>,
    residual_norm: f64,
}

/// Backtracking line search over trial load-step states.
///
/// `trial_at` supplies the trial displacement, material trial states and free
/// residual norm for a given step length `alpha`. Invalid or non-finite trials
/// are rejected without touching the committed state.
fn backtracking_line_search<F, G>(
    residual_norm: f64,
    delta_norm: f64,
    denominator: f64,
    residual_tolerance: f64,
    displacement_tolerance: f64,
    mut trial_at: F,
    free_norm: G,
) -> Result<AcceptedTrial, String>
where
    F: FnMut(f64) -> Result<LineSearchTrial, String>,
    G: Fn(&[f64]) -> f64,
{
    let mut last_reason = "line search could not find an acceptable step".to_string();
    let mut alpha = 1.0_f64;
    for _ in 0..=MAX_BACKTRACKS {
        match trial_at(alpha) {
            Ok(trial) => {
                if trial.u.iter().any(|value| !value.is_finite()) {
                    last_reason = format!("trial displacement is non-finite at alpha={alpha:.3e}");
                } else if !trial.residual_norm.is_finite() || trial.residual_norm < 0.0 {
                    last_reason = format!("trial residual is non-finite at alpha={alpha:.3e}");
                } else {
                    let trial_relative_residual = trial.residual_norm / denominator;
                    if !trial_relative_residual.is_finite() {
                        last_reason =
                            format!("trial relative residual is non-finite at alpha={alpha:.3e}");
                    } else {
                        let increment_norm = alpha * delta_norm;
                        let u_norm = free_norm(&trial.u);
                        let displacement_ratio = increment_norm / u_norm.max(1e-30);
                        let converged = trial_relative_residual <= residual_tolerance
                            && displacement_ratio <= displacement_tolerance;
                        let armijo =
                            trial.residual_norm <= (1.0 - ARMIJO_SLOPE * alpha) * residual_norm;
                        if converged || armijo {
                            return Ok(AcceptedTrial {
                                u: trial.u,
                                trial_states: trial.trial_states,
                                relative_residual: trial_relative_residual,
                                increment_norm,
                                converged,
                            });
                        }
                        last_reason = format!(
                            "residual did not decrease sufficiently at alpha={alpha:.3e} (||R||={:.3e}, previous={residual_norm:.3e})",
                            trial.residual_norm
                        );
                    }
                }
            }
            Err(reason) => {
                last_reason = format!("trial state rejected at alpha={alpha:.3e}: {reason}");
            }
        }
        alpha *= 0.5;
    }
    Err(last_reason)
}

fn l2_norm(values: &[f64]) -> f64 {
    values.iter().map(|v| v * v).sum::<f64>().sqrt()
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
    if !nl.initial_increment.is_finite() || nl.initial_increment <= 0.0 {
        return Err(FemError::Config(format!(
            "nonlinear.initial_increment must be finite and positive, got {}",
            nl.initial_increment
        )));
    }
    if !nl.min_increment.is_finite() || nl.min_increment <= 0.0 {
        return Err(FemError::Config(format!(
            "nonlinear.min_increment must be finite and positive, got {}",
            nl.min_increment
        )));
    }
    if !nl.max_increment.is_finite()
        || nl.max_increment <= 0.0
        || nl.max_increment > 1.0
        || nl.min_increment > nl.max_increment
    {
        return Err(FemError::Config(format!(
            "nonlinear.max_increment must satisfy 0 < min_increment <= max_increment <= 1, got {}",
            nl.max_increment
        )));
    }
    if nl.initial_increment < nl.min_increment || nl.initial_increment > nl.max_increment {
        return Err(FemError::Config(format!(
            "nonlinear.initial_increment must lie in [min_increment, max_increment], got {}",
            nl.initial_increment
        )));
    }
    if nl.max_iterations < 1 {
        return Err(FemError::Config(format!(
            "nonlinear.max_iterations must be >= 1, got {}",
            nl.max_iterations
        )));
    }
    if nl.max_steps < 1 {
        return Err(FemError::Config(format!(
            "nonlinear.max_steps must be >= 1, got {}",
            nl.max_steps
        )));
    }
    if !nl.residual_tolerance.is_finite() || nl.residual_tolerance <= 0.0 {
        return Err(FemError::Config(format!(
            "nonlinear.residual_tolerance must be finite and positive, got {}",
            nl.residual_tolerance
        )));
    }
    if !nl.displacement_tolerance.is_finite() || nl.displacement_tolerance <= 0.0 {
        return Err(FemError::Config(format!(
            "nonlinear.displacement_tolerance must be finite and positive, got {}",
            nl.displacement_tolerance
        )));
    }
    Ok(())
}

impl<'a> Workspace<'a> {
    fn new(mesh: &'a Mesh, cfg: &CaseConfig) -> Result<Self, FemError> {
        let material = match cfg.resolved_material()? {
            ResolvedMaterial::J2Plasticity(material) => NonlinearMaterial::J2(material),
            ResolvedMaterial::NeoHookean(material) => NonlinearMaterial::NeoHookean(material),
            ResolvedMaterial::LinearElastic(_) => {
                return Err(FemError::Config(
                    "NonlinearStaticAnalysis requires a nonlinear material model".into(),
                ));
            }
        };
        let kind = material.kind();
        let dimension_ok = matches!(
            (mesh.dim, kind),
            (2, ElasticityKind::PlaneStrain) | (3, ElasticityKind::ThreeDimensional)
        );
        if !dimension_ok {
            return Err(FemError::Config(format!(
                "nonlinear solver supports 2D PlaneStrain and 3D ThreeDimensional, got mesh.dim = {} and kind = {:?}",
                mesh.dim, kind
            )));
        }
        let domain_cells = mesh.domain_cells();
        if domain_cells.is_empty() {
            return Err(FemError::Config("mesh has no domain cells".into()));
        }
        for cell in &domain_cells {
            let supported = match mesh.dim {
                2 => matches!(cell.cell_type, CellType::Tri3 | CellType::Quad4),
                3 => matches!(cell.cell_type, CellType::Tet4 | CellType::Hex8),
                _ => false,
            };
            if !supported {
                return Err(FemError::Config(format!(
                    "nonlinear solver does not support {:?} elements for mesh.dim = {}",
                    cell.cell_type, mesh.dim
                )));
            }
        }
        let expected_strain_dim = if mesh.dim == 2 { 3 } else { 6 };
        let strain_dim = match material {
            NonlinearMaterial::J2(j2) => {
                let strain_dim = j2.strain_dim();
                if strain_dim != expected_strain_dim {
                    return Err(FemError::Config(format!(
                        "J2 material for mesh.dim = {} must have {expected_strain_dim} active strain components, got {strain_dim}",
                        mesh.dim
                    )));
                }
                strain_dim
            }
            NonlinearMaterial::NeoHookean(_) => expected_strain_dim,
        };

        let dirichlet = build_dirichlet_dofs(mesh, &cfg.dirichlet)?;
        let mut dof_map = DofMap::new(mesh.nodes.len(), mesh.dim);
        for &(node, comp, value) in &dirichlet {
            dof_map.add_dirichlet(node, comp, value)?;
        }
        dof_map.finalize();
        if dof_map.n_free == 0 {
            return Err(FemError::MissingConstraint(
                "no free degrees of freedom remain after applying Dirichlet constraints".into(),
            ));
        }

        let dummy = LinearElastic::new(1.0, 0.0, kind)?;
        let mut cells = Vec::with_capacity(domain_cells.len());
        let mut n_gp = 0usize;
        let mut max_edof = 0usize;
        let mut domain_vol = 0.0_f64;
        for cell in domain_cells {
            let elem = element_for_cell(cell.cell_type)?;
            if cell.nodes.len() != elem.n_nodes() {
                return Err(FemError::Mesh(format!(
                    "invalid {:?} connectivity: {:?}",
                    cell.cell_type, cell.nodes
                )));
            }
            if cell.nodes.iter().any(|&node| node >= mesh.nodes.len()) {
                return Err(FemError::Mesh(format!(
                    "cell {} references out-of-bounds node",
                    cell.id
                )));
            }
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
                    let g = match mesh.dim {
                        2 => [b[(0, 2 * a)], b[(1, 2 * a + 1)], 0.0],
                        3 => [b[(0, 3 * a)], b[(1, 3 * a + 1)], b[(2, 3 * a + 2)]],
                        _ => unreachable!("validated mesh dimension is 2 or 3"),
                    };
                    grads.push(g);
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
            max_edof = max_edof.max(dofs.len());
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

        let n_total = dof_map.n_total;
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
        for (free, &value) in dof_map.free_index.iter().zip(&f_ext_unit) {
            if free.is_some() {
                f_ext_free_unit_norm_sq += value * value;
            }
        }

        Ok(Self {
            mesh,
            material,
            strain_dim,
            dof_map,
            dirichlet,
            cells,
            max_edof,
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

    fn add_free_increment(&self, u: &mut [f64], delta_free: &[f64], alpha: f64) {
        for (value, free) in u.iter_mut().zip(&self.dof_map.free_index) {
            if let Some(free_index) = *free {
                *value += alpha * delta_free[free_index];
            }
        }
    }

    fn free_residual(&self, f_int: &[f64], lambda: f64) -> Vec<f64> {
        let mut residual = vec![0.0_f64; self.dof_map.n_free];
        for ((free, &f_int_value), &f_ext_value) in self
            .dof_map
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

    fn free_norm(&self, u: &[f64]) -> f64 {
        let mut sum_sq = 0.0_f64;
        for (free, &value) in self.dof_map.free_index.iter().zip(u) {
            if free.is_some() {
                sum_sq += value * value;
            }
        }
        sum_sq.sqrt()
    }

    fn evaluate(
        &self,
        u: &[f64],
        committed: &[J2State],
        need_tangent: bool,
        need_stress: bool,
    ) -> Result<Evaluation, FemError> {
        match &self.material {
            NonlinearMaterial::J2(material) => {
                self.evaluate_j2(material, u, committed, need_tangent, need_stress)
            }
            NonlinearMaterial::NeoHookean(material) => {
                self.evaluate_neo_hookean(material, u, need_tangent, need_stress)
            }
        }
    }

    fn evaluate_j2(
        &self,
        material: &J2Plasticity,
        u: &[f64],
        committed: &[J2State],
        need_tangent: bool,
        need_stress: bool,
    ) -> Result<Evaluation, FemError> {
        let n_total = self.dof_map.n_total;
        let n = self.strain_dim;
        let mut f_int = vec![0.0_f64; n_total];
        let mut trial_states = vec![J2State::default(); self.n_gp];
        let mut gp_stress_3d = if need_stress {
            vec![[0.0_f64; MAX_STRAIN_DIM]; self.n_gp]
        } else {
            Vec::new()
        };
        let mut k_lower: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        let mut db_buf = if need_tangent {
            vec![[0.0_f64; MAX_STRAIN_DIM]; self.max_edof]
        } else {
            Vec::new()
        };
        let mut gp_index = 0usize;

        for cell in &self.cells {
            let ndof = cell.dofs.len();
            for gp in &cell.gauss {
                let mut strain = [0.0_f64; MAX_STRAIN_DIM];
                for (row, strain_value) in strain.iter_mut().take(n).enumerate() {
                    let mut sum = 0.0_f64;
                    for col in 0..ndof {
                        sum += gp.b[(row, col)] * u[cell.dofs[col]];
                    }
                    *strain_value = sum;
                }
                let point = material
                    .update(&strain[..n], &committed[gp_index])
                    .map_err(|err| err.with_element_id(cell.cell_id))?;
                trial_states[gp_index] = point.state;
                if need_stress {
                    gp_stress_3d[gp_index] = point.stress_3d;
                }
                let fac = gp.fac;
                for col in 0..ndof {
                    let mut value = 0.0_f64;
                    for row in 0..n {
                        value += gp.b[(row, col)] * point.stress[row];
                    }
                    f_int[cell.dofs[col]] += value * fac;
                }
                if need_tangent {
                    for (col, db_col) in db_buf.iter_mut().take(ndof).enumerate() {
                        for (row, db_entry) in db_col.iter_mut().take(n).enumerate() {
                            let mut sum = 0.0_f64;
                            for inner in 0..n {
                                sum += point.tangent[(row, inner)] * gp.b[(inner, col)];
                            }
                            *db_entry = sum;
                        }
                    }
                    for i in 0..ndof {
                        let global_i = cell.dofs[i];
                        let Some(row_i) = self.dof_map.free_index[global_i] else {
                            continue;
                        };
                        for (j, db_col) in db_buf.iter().take(ndof).enumerate() {
                            let global_j = cell.dofs[j];
                            let Some(col_j) = self.dof_map.free_index[global_j] else {
                                continue;
                            };
                            if row_i < col_j {
                                continue;
                            }
                            let mut value = 0.0_f64;
                            for (row, &db_value) in db_col.iter().take(n).enumerate() {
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
        Ok(Evaluation {
            f_int,
            tangent_lower,
            trial_states,
            gp_stress_3d,
        })
    }

    fn evaluate_neo_hookean(
        &self,
        material: &NeoHookean,
        u: &[f64],
        need_tangent: bool,
        need_stress: bool,
    ) -> Result<Evaluation, FemError> {
        let dim = self.mesh.dim;
        let n_total = self.dof_map.n_total;
        let mut f_int = vec![0.0_f64; n_total];
        let mut gp_stress_3d = if need_stress {
            vec![[0.0_f64; MAX_STRAIN_DIM]; self.n_gp]
        } else {
            Vec::new()
        };
        let mut k_lower: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        let mut db_buf = if need_tangent {
            vec![[0.0_f64; MAX_GRAD_COMPONENTS]; self.max_edof]
        } else {
            Vec::new()
        };
        let mut gp_index = 0usize;

        for cell in &self.cells {
            let ndof = cell.dofs.len();
            let n_nodes = cell.nodes.len();
            for gp in &cell.gauss {
                // Total Lagrangian deformation gradient F = I + Grad_X u.
                let mut f = [[0.0_f64; 3]; 3];
                f[0][0] = 1.0;
                f[1][1] = 1.0;
                f[2][2] = 1.0;
                for a in 0..n_nodes {
                    let g = gp.grads[a];
                    for i in 0..dim {
                        let u_i = u[cell.dofs[a * dim + i]];
                        for j in 0..dim {
                            f[i][j] += u_i * g[j];
                        }
                    }
                }
                let response = if dim == 2 {
                    material
                        .evaluate_plane_strain(&[[f[0][0], f[0][1]], [f[1][0], f[1][1]]])
                        .map_err(|err| err.with_element_id(cell.cell_id))?
                } else {
                    material
                        .evaluate(&f)
                        .map_err(|err| err.with_element_id(cell.cell_id))?
                };
                let fac = gp.fac;

                for a in 0..n_nodes {
                    let g = gp.grads[a];
                    for i in 0..dim {
                        let mut value = 0.0_f64;
                        for (j, &g_j) in g.iter().enumerate().take(dim) {
                            value += g_j * response.pk1[i][j];
                        }
                        f_int[cell.dofs[a * dim + i]] += value * fac;
                    }
                }

                if need_stress {
                    let c = &response.cauchy;
                    gp_stress_3d[gp_index] = [c[0][0], c[1][1], c[2][2], c[0][1], c[1][2], c[2][0]];
                }

                if need_tangent {
                    // db_buf[col_b] stores A * g_b for spatial component k:
                    // sum_L A[(i,J),(k,L)] g_b[L], compact-indexed by i*dim+J.
                    for (col_b, db_col) in db_buf.iter_mut().enumerate().take(ndof) {
                        let b = col_b / dim;
                        let k = col_b % dim;
                        let gb = gp.grads[b];
                        for i in 0..dim {
                            for j in 0..dim {
                                let row = i * 3 + j;
                                let mut sum = 0.0_f64;
                                for (l, &g_l) in gb.iter().enumerate().take(dim) {
                                    sum += response.tangent[(row, k * 3 + l)] * g_l;
                                }
                                db_col[i * dim + j] = sum;
                            }
                        }
                    }
                    for i_local in 0..ndof {
                        let global_i = cell.dofs[i_local];
                        let Some(row_i) = self.dof_map.free_index[global_i] else {
                            continue;
                        };
                        let a = i_local / dim;
                        let i_comp = i_local % dim;
                        let ga = gp.grads[a];
                        for (j_local, db_col) in db_buf.iter().enumerate().take(ndof) {
                            let global_j = cell.dofs[j_local];
                            let Some(col_j) = self.dof_map.free_index[global_j] else {
                                continue;
                            };
                            if row_i < col_j {
                                continue;
                            }
                            let mut value = 0.0_f64;
                            for (j_ref, &ga_j) in ga.iter().enumerate().take(dim) {
                                value += ga_j * db_col[i_comp * dim + j_ref];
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
        Ok(Evaluation {
            f_int,
            tangent_lower,
            trial_states: Vec::new(),
            gp_stress_3d,
        })
    }

    fn solve(&self, cfg: &CaseConfig) -> Result<NonlinearAnalysisResult, FemError> {
        let nl = cfg.nonlinear_config();
        validate_solver_config(&nl)?;

        let mut lambda = 0.0_f64;
        let mut increment = nl.initial_increment.min(1.0);
        let mut u_full = vec![0.0_f64; self.dof_map.n_total];
        let mut committed = match self.material {
            NonlinearMaterial::J2(_) => vec![J2State::default(); self.n_gp],
            NonlinearMaterial::NeoHookean(_) => Vec::new(),
        };
        let mut load_steps = Vec::new();
        let mut n_newton_iterations = 0usize;
        let mut n_cutbacks = 0usize;
        let mut attempts = 0usize;
        let mut step_had_cutback = false;
        let mut last_relative_residual = 0.0_f64;
        let max_steps = nl.max_steps as usize;
        let max_iterations = nl.max_iterations as usize;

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
                    iterations: n_newton_iterations,
                    cutbacks: n_cutbacks,
                    relative_residual: last_relative_residual,
                    reason: format!(
                        "maximum number of load steps (max_steps = {}) reached before load factor {target:.6}",
                        nl.max_steps
                    ),
                });
            }
            attempts += 1;

            match self.solve_load_step(&u_full, &committed, target, &nl) {
                Ok(outcome) => {
                    n_newton_iterations += outcome.iterations;
                    last_relative_residual = outcome.summary.relative_residual;
                    u_full = outcome.u_full;
                    committed = outcome.trial_states;
                    lambda = target;
                    load_steps.push(outcome.summary);
                    if !step_had_cutback && outcome.iterations <= max_iterations / 2 {
                        increment = (increment * 2.0).min(nl.max_increment);
                    }
                    step_had_cutback = false;
                }
                Err(failure) => {
                    n_newton_iterations += failure.iterations;
                    last_relative_residual = failure.relative_residual;
                    // The failed attempt never mutated `u_full` or `committed`, so
                    // the previous converged displacement and J2 Gauss-point state
                    // remain intact when we reduce the increment and retry.
                    n_cutbacks += 1;
                    step_had_cutback = true;
                    let reduced_increment = increment * 0.5;
                    if reduced_increment < nl.min_increment {
                        return Err(FemError::NonlinearSolveFailed {
                            load_factor: target,
                            iterations: n_newton_iterations,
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

        let final_eval = self.evaluate(&u_full, &committed, false, true)?;
        let n_total = self.dof_map.n_total;
        let mut reaction_forces = vec![0.0_f64; n_total];
        for (dof, reaction) in reaction_forces.iter_mut().enumerate() {
            if self.dof_map.is_fixed[dof] {
                *reaction = final_eval.f_int[dof] - self.f_ext_unit[dof];
            }
        }

        let dim = self.mesh.dim;
        let n_nodes = self.mesh.nodes.len();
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
        let reaction_l1_norm: f64 = reaction_forces.iter().map(|value| value.abs()).sum();
        let denominator = f_norm.max(0.5 * reaction_l1_norm).max(1e-30);
        let equilibrium_rel_error = diff_norm / denominator;
        if !equilibrium_rel_error.is_finite() || equilibrium_rel_error > nl.residual_tolerance {
            return Err(FemError::NonlinearSolveFailed {
                load_factor: 1.0,
                iterations: n_newton_iterations,
                cutbacks: n_cutbacks,
                relative_residual: last_relative_residual,
                reason: format!(
                    "global force equilibrium relative error {equilibrium_rel_error:.3e} exceeds residual tolerance {:.3e}",
                    nl.residual_tolerance
                ),
            });
        }

        let (nodal_von_mises, nodal_equivalent_plastic_strain) =
            self.nodal_fields(&final_eval.gp_stress_3d, &committed);
        let report = AnalysisReport {
            n_nodes,
            n_elements: self.cells.len(),
            n_total_dof: n_total,
            n_free_dof: self.dof_map.n_free,
            relative_residual: last_relative_residual,
            equilibrium_rel_error,
            max_displacement_norm: max_displacement_norm(&u_full, dim),
            reaction_sum,
        };

        Ok(NonlinearAnalysisResult {
            report,
            u_full,
            reaction_forces,
            nodal_von_mises,
            nodal_equivalent_plastic_strain,
            load_steps,
            n_newton_iterations,
            n_cutbacks,
        })
    }

    fn solve_load_step(
        &self,
        u_prev: &[f64],
        committed: &[J2State],
        lambda: f64,
        nl: &NonlinearConfig,
    ) -> Result<LoadStepOutcome, LoadStepFailure> {
        let mut u = u_prev.to_vec();
        self.apply_prescribed(&mut u, lambda);

        let initial_eval =
            self.evaluate(&u, committed, false, false)
                .map_err(|err| LoadStepFailure {
                    reason: format!("failed to evaluate initial residual: {err}"),
                    relative_residual: f64::INFINITY,
                    iterations: 0,
                })?;
        let initial_residual = self.free_residual(&initial_eval.f_int, lambda);
        let r0_norm = l2_norm(&initial_residual);
        let f_ext_norm = lambda * self.f_ext_free_unit_norm;
        let denominator = f_ext_norm.max(r0_norm).max(1e-30);
        let mut relative_residual = r0_norm / denominator;
        if !relative_residual.is_finite() {
            return Err(LoadStepFailure {
                reason: "initial relative residual is non-finite".into(),
                relative_residual,
                iterations: 0,
            });
        }
        if relative_residual <= nl.residual_tolerance {
            let summary = LoadStepSummary {
                load_factor: lambda,
                iterations: 0,
                relative_residual,
                displacement_increment_norm: 0.0,
                max_displacement_norm: max_displacement_norm(&u, self.mesh.dim),
            };
            return Ok(LoadStepOutcome {
                u_full: u,
                trial_states: initial_eval.trial_states,
                iterations: 0,
                summary,
            });
        }

        let n_total = self.dof_map.n_total;
        let mut iterations = 0usize;
        let mut u_trial = vec![0.0_f64; n_total];
        while iterations < nl.max_iterations as usize {
            iterations += 1;
            let tangent_eval =
                self.evaluate(&u, committed, true, false)
                    .map_err(|err| LoadStepFailure {
                        reason: format!("failed to assemble tangent: {err}"),
                        relative_residual,
                        iterations,
                    })?;
            let residual = self.free_residual(&tangent_eval.f_int, lambda);
            let residual_norm = l2_norm(&residual);
            relative_residual = residual_norm / denominator;
            if !relative_residual.is_finite() {
                return Err(LoadStepFailure {
                    reason: "residual is non-finite".into(),
                    relative_residual,
                    iterations,
                });
            }
            let rhs: Vec<f64> = residual.iter().map(|value| -value).collect();
            let delta_free =
                solve_spd_triplets(self.dof_map.n_free, &tangent_eval.tangent_lower, &rhs)
                    .map_err(|err| LoadStepFailure {
                        reason: format!("reduced tangent solve failed: {err}"),
                        relative_residual,
                        iterations,
                    })?;
            if delta_free.iter().any(|value| !value.is_finite()) {
                return Err(LoadStepFailure {
                    reason: "Newton increment contains non-finite values".into(),
                    relative_residual,
                    iterations,
                });
            }
            let delta_norm = l2_norm(&delta_free);

            let trial = backtracking_line_search(
                residual_norm,
                delta_norm,
                denominator,
                nl.residual_tolerance,
                nl.displacement_tolerance,
                |alpha| {
                    u_trial.copy_from_slice(&u);
                    self.add_free_increment(&mut u_trial, &delta_free, alpha);
                    match self.evaluate(&u_trial, committed, false, false) {
                        Ok(trial_eval) => {
                            let trial_residual = self.free_residual(&trial_eval.f_int, lambda);
                            Ok(LineSearchTrial {
                                u: u_trial.clone(),
                                trial_states: trial_eval.trial_states,
                                residual_norm: l2_norm(&trial_residual),
                            })
                        }
                        Err(err) => Err(err.to_string()),
                    }
                },
                |trial_u| self.free_norm(trial_u),
            )
            .map_err(|reason| LoadStepFailure {
                reason: format!("backtracking line search failed: {reason}"),
                relative_residual,
                iterations,
            })?;

            u = trial.u;
            relative_residual = trial.relative_residual;
            if trial.converged {
                let summary = LoadStepSummary {
                    load_factor: lambda,
                    iterations,
                    relative_residual: trial.relative_residual,
                    displacement_increment_norm: trial.increment_norm,
                    max_displacement_norm: max_displacement_norm(&u, self.mesh.dim),
                };
                return Ok(LoadStepOutcome {
                    u_full: u,
                    trial_states: trial.trial_states,
                    iterations,
                    summary,
                });
            }
        }

        Err(LoadStepFailure {
            reason: format!(
                "Newton-Raphson did not converge within max_iterations = {}",
                nl.max_iterations
            ),
            relative_residual,
            iterations,
        })
    }

    fn nodal_fields(
        &self,
        gp_stress_3d: &[[f64; MAX_STRAIN_DIM]],
        committed: &[J2State],
    ) -> (Vec<f64>, Option<Vec<f64>>) {
        let n_nodes = self.mesh.nodes.len();
        let mut stress_sum = vec![[0.0_f64; MAX_STRAIN_DIM]; n_nodes];
        let mut peeq_sum = vec![0.0_f64; n_nodes];
        let mut weight_sum = vec![0.0_f64; n_nodes];
        let is_j2 = matches!(self.material, NonlinearMaterial::J2(_));
        let mut gp_index = 0usize;
        for cell in &self.cells {
            for gp in &cell.gauss {
                let weight = gp.fac;
                let stress = gp_stress_3d[gp_index];
                let gp_peeq = if is_j2 {
                    committed[gp_index].equivalent_plastic_strain
                } else {
                    0.0
                };
                for &node in &cell.nodes {
                    for component in 0..MAX_STRAIN_DIM {
                        stress_sum[node][component] += weight * stress[component];
                    }
                    peeq_sum[node] += weight * gp_peeq;
                    weight_sum[node] += weight;
                }
                gp_index += 1;
            }
        }
        let nodal_von_mises = stress_sum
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
            .collect();
        let nodal_peeq = is_j2.then(|| {
            peeq_sum
                .into_iter()
                .zip(&weight_sum)
                .map(|(sum, &weight)| if weight > 0.0 { sum / weight } else { 0.0 })
                .collect()
        });
        (nodal_von_mises, nodal_peeq)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_abs_diff_eq;

    fn state_with_peeq(peeq: f64) -> J2State {
        J2State {
            plastic_strain: [0.0; 6],
            equivalent_plastic_strain: peeq,
        }
    }

    #[test]
    fn line_search_rejects_invalid_trials_and_returns_only_accepted_state() {
        let mut seen_alphas = Vec::new();
        let accepted = backtracking_line_search(
            10.0,
            2.0,
            10.0,
            1.0e-8,
            1.0e-8,
            |alpha| {
                seen_alphas.push(alpha);
                if alpha == 1.0 {
                    Err("corrupted trial state".to_string())
                } else if alpha == 0.5 {
                    Ok(LineSearchTrial {
                        u: vec![f64::NAN],
                        trial_states: vec![state_with_peeq(99.0)],
                        residual_norm: 0.0,
                    })
                } else if alpha == 0.25 {
                    Ok(LineSearchTrial {
                        u: vec![1.0e12],
                        trial_states: vec![state_with_peeq(0.25)],
                        residual_norm: 0.0,
                    })
                } else {
                    panic!("unexpected alpha {alpha}");
                }
            },
            l2_norm,
        )
        .expect("valid trial must be accepted");

        assert_eq!(seen_alphas.len(), 3);
        assert_abs_diff_eq!(seen_alphas[0], 1.0, epsilon = 0.0);
        assert_abs_diff_eq!(seen_alphas[1], 0.5, epsilon = 0.0);
        assert_abs_diff_eq!(seen_alphas[2], 0.25, epsilon = 0.0);
        assert_eq!(accepted.u, vec![1.0e12]);
        assert_eq!(accepted.trial_states, vec![state_with_peeq(0.25)]);
        assert!(accepted.converged);
        assert_abs_diff_eq!(accepted.increment_norm, 0.5, epsilon = 1e-15);
        assert_abs_diff_eq!(accepted.relative_residual, 0.0, epsilon = 0.0);
    }

    #[test]
    fn line_search_fails_when_all_trials_are_rejected() {
        let err = backtracking_line_search(
            10.0,
            1.0,
            10.0,
            1.0e-8,
            1.0e-8,
            |_alpha| {
                Ok(LineSearchTrial {
                    u: vec![f64::INFINITY],
                    trial_states: vec![state_with_peeq(1.0)],
                    residual_norm: f64::NAN,
                })
            },
            l2_norm,
        )
        .expect_err("non-finite trials must be rejected");
        assert!(err.contains("non-finite"), "reason: {err}");

        let err = backtracking_line_search(
            10.0,
            1.0,
            10.0,
            1.0e-8,
            1.0e-8,
            |_alpha| Err("invalid strain state".to_string()),
            l2_norm,
        )
        .expect_err("errored trials must be rejected");
        assert!(err.contains("trial state rejected"), "reason: {err}");
    }

    fn neo_workspace(mesh: &Mesh, kind: ElasticityKind) -> Workspace<'_> {
        use crate::io::MaterialSpec;
        use crate::material::MaterialModel;
        let cfg = CaseConfig {
            mesh_path: "unused.msh".into(),
            material: MaterialSpec {
                model: MaterialModel::NeoHookean,
                youngs_modulus: 1000.0,
                poisson_ratio: 0.3,
                kind,
                yield_stress: None,
                hardening_modulus: None,
            },
            dirichlet: Vec::new(),
            surface_tractions: Vec::new(),
            nodal_forces: Vec::new(),
            body_force: [0.0, 0.0, 0.0],
            output_vtu: None,
            output_json: None,
            nonlinear: None,
        };
        Workspace::new(mesh, &cfg).expect("workspace construction")
    }

    fn nonuniform_displacement(mesh: &Mesh) -> Vec<f64> {
        let dim = mesh.dim;
        let mut u = vec![0.0_f64; mesh.nodes.len() * dim];
        for (node, p) in mesh.nodes.iter().enumerate() {
            let (x, y, z) = (p[0], p[1], p[2]);
            if dim == 2 {
                u[2 * node] = 0.05 * x + 0.02 * y + 0.03 * x * y;
                u[2 * node + 1] = -0.03 * y + 0.04 * x - 0.02 * y * y;
            } else {
                u[3 * node] = 0.04 * x + 0.01 * y - 0.02 * z + 0.02 * x * y;
                u[3 * node + 1] = -0.03 * y + 0.02 * x + 0.01 * z + 0.015 * y * z;
                u[3 * node + 2] = 0.05 * z + 0.01 * x - 0.015 * x * z + 0.01 * y;
            }
        }
        u
    }

    #[test]
    fn neo_hookean_assembled_tangent_matches_internal_force_finite_difference() {
        use crate::mesh::{structured_hex, structured_quad};

        let cases = [
            (
                structured_quad(1, 1, 1.0, 1.0, false),
                ElasticityKind::PlaneStrain,
            ),
            (
                structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false),
                ElasticityKind::ThreeDimensional,
            ),
        ];
        for (mesh, kind) in cases {
            let workspace = neo_workspace(&mesh, kind);
            let base_u = nonuniform_displacement(&mesh);
            let eval = workspace
                .evaluate(&base_u, &[], true, false)
                .expect("valid deformation must evaluate");
            let n_free = workspace.dof_map.n_free;
            let direction: Vec<f64> = (0..n_free)
                .map(|i| ((i as f64) * 0.37 + 0.5).sin())
                .collect();
            let mut full_direction = vec![0.0_f64; workspace.dof_map.n_total];
            for (global, &free) in workspace.dof_map.free_index.iter().enumerate() {
                if let Some(index) = free {
                    full_direction[global] = direction[index];
                }
            }
            let eps = 1.0e-6;
            let u_plus: Vec<f64> = base_u
                .iter()
                .zip(&full_direction)
                .map(|(u, d)| u + eps * d)
                .collect();
            let u_minus: Vec<f64> = base_u
                .iter()
                .zip(&full_direction)
                .map(|(u, d)| u - eps * d)
                .collect();
            let f_plus = workspace
                .evaluate(&u_plus, &[], false, false)
                .expect("plus perturbation")
                .f_int;
            let f_minus = workspace
                .evaluate(&u_minus, &[], false, false)
                .expect("minus perturbation")
                .f_int;
            let r_plus = workspace.free_residual(&f_plus, 0.0);
            let r_minus = workspace.free_residual(&f_minus, 0.0);
            let fd: Vec<f64> = r_plus
                .iter()
                .zip(&r_minus)
                .map(|(p, m)| (p - m) / (2.0 * eps))
                .collect();
            let mut kv = vec![0.0_f64; n_free];
            for &(row, col, value) in &eval.tangent_lower {
                kv[row] += value * direction[col];
                if row != col {
                    kv[col] += value * direction[row];
                }
            }
            let diff = fd
                .iter()
                .zip(&kv)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            let norm = kv.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-30);
            assert_abs_diff_eq!(diff / norm, 0.0, epsilon = 1e-5);
        }
    }

    #[test]
    fn neo_hookean_line_search_rejects_inverted_det_f_trials() {
        use crate::mesh::structured_quad;

        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let workspace = neo_workspace(&mesh, ElasticityKind::PlaneStrain);
        let base_u = vec![0.0_f64; mesh.nodes.len() * 2];
        let mut delta = vec![0.0_f64; mesh.nodes.len() * 2];
        for (node, p) in mesh.nodes.iter().enumerate() {
            delta[2 * node] = -2.0 * p[0];
        }
        let mut alphas = Vec::new();
        let accepted = backtracking_line_search(
            10.0,
            1.0,
            10.0,
            1e-8,
            1e-8,
            |alpha| {
                alphas.push(alpha);
                let u: Vec<f64> = base_u
                    .iter()
                    .zip(&delta)
                    .map(|(u, d)| u + alpha * d)
                    .collect();
                match workspace.evaluate(&u, &[], false, false) {
                    Ok(_) => Ok(LineSearchTrial {
                        u,
                        trial_states: Vec::new(),
                        residual_norm: 0.0,
                    }),
                    Err(err) => Err(err.to_string()),
                }
            },
            |_| 1.0e30,
        )
        .expect("first positive-det trial must be accepted");
        assert_eq!(alphas.len(), 3);
        for (got, want) in alphas.iter().zip([1.0, 0.5, 0.25]) {
            assert_abs_diff_eq!(*got, want, epsilon = 0.0);
        }
        assert_abs_diff_eq!(accepted.increment_norm, 0.25, epsilon = 1e-15);
        assert!(accepted.converged);
    }

    #[test]
    fn neo_hookean_workspace_rejects_invalid_trial_deformation_gradients() {
        use crate::mesh::{structured_hex, structured_quad};

        let cases = [
            (
                structured_quad(1, 1, 1.0, 1.0, false),
                ElasticityKind::PlaneStrain,
            ),
            (
                structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false),
                ElasticityKind::ThreeDimensional,
            ),
        ];
        for (mesh, kind) in cases {
            let workspace = neo_workspace(&mesh, kind);
            let dim = mesh.dim;
            let mut inverted = vec![0.0_f64; mesh.nodes.len() * dim];
            for (node, p) in mesh.nodes.iter().enumerate() {
                inverted[node * dim] = -2.0 * p[0];
            }
            let err = match workspace.evaluate(&inverted, &[], false, false) {
                Err(err) => err,
                Ok(_) => panic!("reflected deformation (det F < 0) must be rejected"),
            };
            assert!(err.to_string().contains("det F"), "unexpected error: {err}");

            let mut tiny = vec![0.0_f64; mesh.nodes.len() * dim];
            for (node, p) in mesh.nodes.iter().enumerate() {
                tiny[node * dim] = (1.0e-16 - 1.0) * p[0];
            }
            let err = match workspace.evaluate(&tiny, &[], false, false) {
                Err(err) => err,
                Ok(_) => panic!("det F <= 1e-14 must be rejected"),
            };
            assert!(err.to_string().contains("det F"), "unexpected error: {err}");

            let mut non_finite = vec![0.0_f64; mesh.nodes.len() * dim];
            non_finite[0] = f64::NAN;
            assert!(workspace.evaluate(&non_finite, &[], false, false).is_err());
        }
    }
}
