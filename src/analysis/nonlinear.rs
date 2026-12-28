//! Nonlinear static analysis for J2 plasticity on 2D PlaneStrain (Tri3/Quad4)
//! and 3D ThreeDimensional (Tet4/Hex8) meshes, plus the shared load-stepped
//! active-set penalty contact solver for `LinearElastic`/`J2Plasticity`.
//!
//! The solver is load-controlled: it applies proportional Dead Loads and scaled
//! non-zero Dirichlet values from load factor 0 to 1 using Newton–Raphson with
//! backtracking line search and consistent algorithmic tangents. Material
//! history is only committed after a load step converges.
//!
//! When contact is configured, frictionless NTS penalty contact is evaluated
//! fresh from the current displacement each Newton/contact iteration (active
//! set refresh, no contact history) and its residual/tangent are added to the
//! global equilibrium system until both the free-DOF equilibrium tolerances and
//! a stable active set are reached. Contact penalty stiffness is normal-contact
//! regularization only; Dirichlet boundary conditions remain free-DOF
//! elimination without penalty springs.

use serde::{Deserialize, Serialize};

use crate::assembly::{
    NodalForce, SurfaceTraction, integrate_surface_tractions, validate_vector_3d,
};
use crate::contact::{
    ContactDiagnostics, ContactMaterial, ContactTangentEntry, PenaltyContactModel,
};
use crate::dof::DofMap;
use crate::error::FemError;
use crate::io::config::{CaseConfig, NonlinearConfig};
use crate::io::{write_nonlinear_json_result, write_nonlinear_vtu_result};
use crate::material::{
    ConstitutiveModel, ElasticityKind, J2Plasticity, J2State, LinearElastic, NeoHookean,
    ResolvedMaterial, von_mises_stress,
};
use crate::mesh::{CellType, Mesh, MeshTopology};
use crate::parallel::{Parallelism, process_ordered};
use crate::solver::SpdSolver;
use crate::sparse::{
    FreeDofPattern, LowerCsrMatrix, NO_ENTRY, build_free_dof_pattern_with_extra_blocks,
};
use crate::workspace::{ElementData, FemWorkspace, with_element_scratch};

use super::{AnalysisReport, build_dirichlet_dofs, traction_resultant};

const MAX_STRAIN_DIM: usize = 6;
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

/// Contact diagnostics for one converged nonlinear load step.
///
/// Serialized as one entry of [`ContactSummary::load_steps`], aligned by index
/// with [`NonlinearAnalysisResult::load_steps`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactLoadStepSummary {
    /// Number of slave contact points active at the converged step state.
    pub n_active_contacts: usize,
    /// Maximum normal penetration over all contact constraints at the step.
    pub max_penetration: f64,
}

/// Optional contact summary attached to a nonlinear analysis result when the
/// case configures contact.
///
/// Serialized under `contact` in CLI stdout and JSON exports. The field is
/// omitted entirely for non-contact analyses so Phase 1–3 output is unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactSummary {
    /// Number of configured master/slave contact pairs.
    pub n_contact_pairs: usize,
    /// Final number of active (closed/penetrating) contact points.
    pub n_active_contacts: usize,
    /// Final maximum normal penetration (non-negative).
    pub max_penetration: f64,
    /// Per-load-step contact summaries, aligned with the main `load_steps`.
    #[serde(default)]
    pub load_steps: Vec<ContactLoadStepSummary>,
}

/// Result of a nonlinear static analysis.
///
/// # Contact result contract
/// When the case configures `contact`, `contact` and `nodal_contact_pressure`
/// are `Some` and serialized by CLI/JSON together with the existing nonlinear
/// fields:
/// - `contact.n_contact_pairs`: configured pair count.
/// - `contact.n_active_contacts`, `contact.max_penetration`: final active-set
///   diagnostics.
/// - `contact.load_steps`: per-converged-load-step active count and maximum
///   penetration, aligned with `load_steps`.
/// - `nodal_contact_pressure`: node scalar contact pressure (zero on free or
///   inactive nodes), emitted as VTU `ContactPressure` and JSON
///   `nodal_contact_pressure`.
///
/// Non-contact analyses keep `contact = None` and
/// `nodal_contact_pressure = None`; both fields are skipped from serialization
/// so existing Phase 1–3 CLI, VTU, and JSON outputs are unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NonlinearAnalysisResult {
    pub report: AnalysisReport,
    pub u_full: Vec<f64>,
    pub reaction_forces: Vec<f64>,
    pub nodal_von_mises: Vec<f64>,
    pub nodal_equivalent_plastic_strain: Option<Vec<f64>>,
    pub load_steps: Vec<LoadStepSummary>,
    pub n_newton_iterations: usize,
    pub n_cutbacks: usize,
    /// Contact summary; omitted from serialized output for non-contact cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<ContactSummary>,
    /// Nodal contact pressure scalar field (zero on non-contact/free nodes);
    /// omitted from serialized output for non-contact cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodal_contact_pressure: Option<Vec<f64>>,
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
            contact: self.contact.clone(),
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<ContactSummary>,
}

/// Pure nonlinear static analysis entry point.
///
/// `solve` never reads or writes files; `run` delegates to `solve` and writes
/// the configured final-step VTU/JSON outputs only after a successful solve.
pub struct NonlinearStaticAnalysis;

impl NonlinearStaticAnalysis {
    /// Solve the configured nonlinear/contact static problem.
    ///
    /// `J2Plasticity` and `NeoHookean` cases retain their existing behavior.
    /// When `cfg.contact` is present, `LinearElastic` and `J2Plasticity` cases
    /// are solved through the same load-stepped active-set contact Newton
    /// path; the returned result then populates `contact` and
    /// `nodal_contact_pressure` (otherwise both remain `None`).
    pub fn solve(mesh: &Mesh, cfg: &CaseConfig) -> Result<NonlinearAnalysisResult, FemError> {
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
    ) -> Result<NonlinearAnalysisResult, FemError> {
        let workspace = Workspace::new_with_parallelism(mesh, cfg, parallelism)?;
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

#[derive(Clone, Copy)]
enum NonlinearMaterial {
    J2(J2Plasticity),
    NeoHookean(NeoHookean),
    /// Small-strain `LinearElastic` used only by the contact active-set path.
    Linear(LinearElastic),
}

impl NonlinearMaterial {
    fn kind(&self) -> ElasticityKind {
        match self {
            Self::J2(material) => material.kind,
            Self::NeoHookean(material) => material.kind,
            Self::Linear(material) => material.kind,
        }
    }

    fn youngs_modulus(&self) -> f64 {
        match self {
            Self::J2(material) => material.youngs_modulus,
            Self::NeoHookean(material) => material.youngs_modulus,
            Self::Linear(material) => material.youngs_modulus,
        }
    }
}

#[derive(Clone, Copy)]
enum SmallStrainModel<'m> {
    J2(&'m J2Plasticity),
    Linear(&'m LinearElastic),
}

struct SmallStrainPointEvaluation {
    stress: Vec<f64>,
    stress_3d: [f64; MAX_STRAIN_DIM],
    tangent: nalgebra::DMatrix<f64>,
    state: J2State,
}

impl SmallStrainModel<'_> {
    fn is_j2(&self) -> bool {
        matches!(self, Self::J2(_))
    }

    /// Evaluate one Gauss point for the active small-strain constitutive model.
    fn evaluate_point(
        &self,
        strain: &[f64],
        committed: &J2State,
        element_id: usize,
    ) -> Result<SmallStrainPointEvaluation, FemError> {
        match self {
            Self::J2(material) => {
                let point = material
                    .update(strain, committed)
                    .map_err(|err| err.with_element_id(element_id))?;
                Ok(SmallStrainPointEvaluation {
                    stress: point.stress,
                    stress_3d: point.stress_3d,
                    tangent: point.tangent,
                    state: point.state,
                })
            }
            Self::Linear(material) => {
                let stress = material.stress(strain);
                let stress_3d = match material.kind {
                    ElasticityKind::PlaneStress => [stress[0], stress[1], 0.0, stress[2], 0.0, 0.0],
                    ElasticityKind::PlaneStrain => {
                        let szz = material.poisson_ratio * (stress[0] + stress[1]);
                        [stress[0], stress[1], szz, stress[2], 0.0, 0.0]
                    }
                    ElasticityKind::ThreeDimensional => [
                        stress[0], stress[1], stress[2], stress[3], stress[4], stress[5],
                    ],
                    ElasticityKind::Shell => {
                        return Err(FemError::Config(
                            "contact linear-elastic path does not support Shell".into(),
                        ));
                    }
                };
                Ok(SmallStrainPointEvaluation {
                    stress,
                    stress_3d,
                    tangent: material.tangent(),
                    state: *committed,
                })
            }
        }
    }
}

struct Workspace<'a> {
    mesh: &'a Mesh,
    workspace: FemWorkspace<'a>,
    boundary_topology: Option<MeshTopology<'a>>,
    material: NonlinearMaterial,
    /// Reference-geometry active-set penalty contact model. Fixed for the
    /// analysis; no contact history state is stored between iterations/steps.
    contact_model: Option<PenaltyContactModel>,
    strain_dim: usize,
    dof_map: DofMap,
    tangent_pattern: FreeDofPattern,
    dirichlet: Vec<(usize, usize, f64)>,
    f_ext_unit: Vec<f64>,
    f_ext_free_unit_norm: f64,
    nodal_forces: Vec<NodalForce>,
    tractions: Vec<SurfaceTraction>,
    body_force: [f64; 3],
    parallelism: Parallelism,
    cell_gp_offsets: Vec<usize>,
}

struct Evaluation {
    f_int: Vec<f64>,
    tangent: Option<LowerCsrMatrix>,
    trial_states: Vec<J2State>,
    gp_stress_3d: Vec<[f64; MAX_STRAIN_DIM]>,
    contact: Option<ContactDiagnostics>,
}

struct ElementEvaluation {
    f_int: Vec<f64>,
    tangent: Option<Vec<f64>>,
    trial_states: Vec<J2State>,
    gp_stress_3d: Vec<[f64; MAX_STRAIN_DIM]>,
}

struct LoadStepOutcome {
    u_full: Vec<f64>,
    trial_states: Vec<J2State>,
    iterations: usize,
    summary: LoadStepSummary,
    contact: Option<ContactDiagnostics>,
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
    contact_stable: bool,
    contact: Option<ContactDiagnostics>,
}

struct LineSearchTrial {
    u: Vec<f64>,
    trial_states: Vec<J2State>,
    residual_norm: f64,
    /// Whether the trial contact active set matches the active set used to
    /// assemble the current tangent (always `true` for non-contact analyses).
    contact_stable: bool,
    contact: Option<ContactDiagnostics>,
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
                        let residual_converged = trial_relative_residual <= residual_tolerance
                            && displacement_ratio <= displacement_tolerance;
                        let converged = residual_converged && trial.contact_stable;
                        let armijo =
                            trial.residual_norm <= (1.0 - ARMIJO_SLOPE * alpha) * residual_norm;
                        if converged || residual_converged || armijo {
                            return Ok(AcceptedTrial {
                                u: trial.u,
                                trial_states: trial.trial_states,
                                relative_residual: trial_relative_residual,
                                increment_norm,
                                converged,
                                contact_stable: trial.contact_stable,
                                contact: trial.contact,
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

/// Global force-equilibrium relative error reported by nonlinear solves.
///
/// With no net external load (e.g. prescribed-displacement patch cases), both
/// `f_total` and `reaction_sum` cancel to roundoff; fall back to the internal
/// force magnitude instead of dividing roundoff by roundoff. Only contact
/// analyses relax a fully stress-free state (for example opening frictionless
/// contact, which has only elastic-scale roundoff in both terms) to exactly
/// equilibrated; Phase 2/3 non-contact analyses keep their existing formula.
fn equilibrium_relative_error(
    diff_norm: f64,
    f_norm: f64,
    reaction_l1_norm: f64,
    internal_force_norm: f64,
    elastic_force_scale: f64,
    contact_configured: bool,
) -> f64 {
    let net_load_scale = f_norm.max(0.5 * reaction_l1_norm);
    let force_scale = f_norm
        .max(reaction_l1_norm)
        .max(internal_force_norm)
        .max(1e-30);
    if contact_configured && force_scale <= 1e-12 * elastic_force_scale.max(1e-30) {
        0.0
    } else {
        let denominator = if net_load_scale > 1e-8 * internal_force_norm {
            net_load_scale
        } else {
            net_load_scale.max(0.5 * internal_force_norm)
        }
        .max(1e-30);
        diff_norm / denominator
    }
}

/// Deterministic active-set flags from a contact evaluation.
fn contact_active_flags(diagnostics: &Option<ContactDiagnostics>) -> Option<Vec<bool>> {
    diagnostics
        .as_ref()
        .map(|diagnostics| diagnostics.contacts.iter().map(|c| c.active).collect())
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
fn merge_element_evaluation(
    cell: &ElementData,
    scatter: &[usize],
    gp_offset: usize,
    contribution: ElementEvaluation,
    f_int: &mut [f64],
    tangent: &mut Option<LowerCsrMatrix>,
    trial_states: &mut [J2State],
    gp_stress_3d: &mut [[f64; MAX_STRAIN_DIM]],
) {
    let ElementEvaluation {
        f_int: local_f,
        tangent: local_tangent,
        trial_states: local_states,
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
    if !local_states.is_empty() {
        trial_states[gp_offset..gp_offset + gp_len].copy_from_slice(&local_states);
    }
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
        let resolved = cfg.resolved_material()?;
        let contact_model = match &cfg.contact {
            Some(contact_config) => {
                let contact_material = ContactMaterial::from_resolved(resolved)?;
                contact_material.validate_for_dimension(mesh.dim)?;
                Some(PenaltyContactModel::from_config(
                    mesh,
                    contact_config,
                    &contact_material,
                )?)
            }
            None => None,
        };
        let material = match resolved {
            ResolvedMaterial::J2Plasticity(material) => NonlinearMaterial::J2(material),
            ResolvedMaterial::NeoHookean(material) => NonlinearMaterial::NeoHookean(material),
            ResolvedMaterial::LinearElastic(material) => {
                // LinearElastic is only accepted through the load-stepped
                // active-set contact path; non-contact linear cases keep
                // using LinearStaticAnalysis.
                if contact_model.is_some() {
                    NonlinearMaterial::Linear(material)
                } else {
                    return Err(FemError::Config(
                        "NonlinearStaticAnalysis requires a nonlinear material model".into(),
                    ));
                }
            }
        };
        let kind = material.kind();
        let dimension_ok = match &material {
            NonlinearMaterial::Linear(_) => matches!(
                (mesh.dim, kind),
                (2, ElasticityKind::PlaneStress | ElasticityKind::PlaneStrain)
                    | (3, ElasticityKind::ThreeDimensional)
            ),
            NonlinearMaterial::J2(_) | NonlinearMaterial::NeoHookean(_) => matches!(
                (mesh.dim, kind),
                (2, ElasticityKind::PlaneStrain) | (3, ElasticityKind::ThreeDimensional)
            ),
        };
        if !dimension_ok {
            return Err(FemError::Config(format!(
                "nonlinear solver supports 2D PlaneStrain (or 2D PlaneStress with contact) and 3D ThreeDimensional, got mesh.dim = {} and kind = {:?}",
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
        let strain_dim = match &material {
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
            NonlinearMaterial::Linear(linear) => {
                let strain_dim = linear.strain_dim();
                if strain_dim != expected_strain_dim {
                    return Err(FemError::Config(format!(
                        "LinearElastic material for mesh.dim = {} must have {expected_strain_dim} active strain components, got {strain_dim}",
                        mesh.dim
                    )));
                }
                strain_dim
            }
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

        let workspace = FemWorkspace::new(mesh)?;
        // Domain-element couplings plus contact slave/master facet couplings:
        // penalty contact connects interface nodes that may not share a domain
        // element, so their tangent entries need explicit structural slots.
        let contact_dof_blocks: Vec<Vec<usize>> = contact_model
            .as_ref()
            .map(|model| {
                model
                    .constraints()
                    .iter()
                    .map(|constraint| {
                        let mut nodes = Vec::with_capacity(1 + constraint.master_nodes.len());
                        nodes.push(constraint.slave_node);
                        for &node in &constraint.master_nodes {
                            if !nodes.contains(&node) {
                                nodes.push(node);
                            }
                        }
                        let mut dofs = Vec::with_capacity(nodes.len() * mesh.dim);
                        for node in nodes {
                            for component in 0..mesh.dim {
                                dofs.push(node * mesh.dim + component);
                            }
                        }
                        dofs
                    })
                    .collect()
            })
            .unwrap_or_default();
        let tangent_pattern = build_free_dof_pattern_with_extra_blocks(
            dof_map.n_free,
            workspace.cells().iter().map(|cell| cell.dofs.as_slice()),
            contact_dof_blocks.iter().map(|dofs| dofs.as_slice()),
            &dof_map.free_index,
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
        for (free, &value) in dof_map.free_index.iter().zip(&f_ext_unit) {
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
            contact_model,
            strain_dim,
            dof_map,
            tangent_pattern,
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
        let mut evaluation = match &self.material {
            NonlinearMaterial::J2(material) => self.evaluate_small_strain(
                SmallStrainModel::J2(material),
                u,
                committed,
                need_tangent,
                need_stress,
            )?,
            NonlinearMaterial::Linear(material) => self.evaluate_small_strain(
                SmallStrainModel::Linear(material),
                u,
                committed,
                need_tangent,
                need_stress,
            )?,
            NonlinearMaterial::NeoHookean(material) => {
                self.evaluate_neo_hookean(material, u, need_tangent, need_stress)?
            }
        };
        if let Some(model) = &self.contact_model {
            // Contact is an active-set normal penalty regularization evaluated
            // fresh from the current displacement at every Newton/contact
            // iteration. It is separate from Dirichlet free-DOF elimination and
            // stores no contact history. Residual-only evaluations skip
            // tangent construction entirely; tangent evaluations scatter
            // sparse lower-triangle entries directly into CSR slots.
            let need_contact_tangent = evaluation.tangent.is_some();
            let contribution = model.evaluate_sparse(u, need_contact_tangent)?;
            for (destination, value) in evaluation.f_int.iter_mut().zip(&contribution.residual) {
                *destination += *value;
            }
            if let Some(tangent) = evaluation.tangent.as_mut() {
                self.accumulate_contact_tangent(tangent, &contribution.tangent_entries)?;
            }
            evaluation.contact = Some(contribution.diagnostics);
        }
        Ok(evaluation)
    }

    /// Scatter active contact sparse lower-triangle tangent entries into the
    /// free-DOF lower-triangle CSR matrix using the structural slots created
    /// for the contact constraints.
    fn accumulate_contact_tangent(
        &self,
        tangent: &mut LowerCsrMatrix,
        entries: &[ContactTangentEntry],
    ) -> Result<(), FemError> {
        for entry in entries {
            if entry.value == 0.0 {
                continue;
            }
            let free_row = self.dof_map.free_index.get(entry.row).copied().flatten();
            let free_col = self.dof_map.free_index.get(entry.col).copied().flatten();
            let (Some(free_row), Some(free_col)) = (free_row, free_col) else {
                continue;
            };
            let (row, col) = if free_row >= free_col {
                (free_row, free_col)
            } else {
                (free_col, free_row)
            };
            let position = tangent.lookup(row, col).ok_or_else(|| {
                FemError::SolverFailed(format!(
                    "missing contact tangent pattern entry ({row}, {col})"
                ))
            })?;
            tangent.values_mut()[position] += entry.value;
        }
        Ok(())
    }

    fn evaluate_small_strain(
        &self,
        model: SmallStrainModel<'_>,
        u: &[f64],
        committed: &[J2State],
        need_tangent: bool,
        need_stress: bool,
    ) -> Result<Evaluation, FemError> {
        let n_total = self.dof_map.n_total;
        let n = self.strain_dim;
        let n_gp = self.workspace.n_gp();
        let is_j2 = model.is_j2();
        let mut f_int = vec![0.0_f64; n_total];
        let mut trial_states = if is_j2 {
            vec![J2State::default(); n_gp]
        } else {
            Vec::new()
        };
        let mut gp_stress_3d = if need_stress {
            vec![[0.0_f64; MAX_STRAIN_DIM]; n_gp]
        } else {
            Vec::new()
        };
        let mut tangent = need_tangent.then(|| self.tangent_pattern.zeros_matrix());
        let cells = self.workspace.cells();
        let max_edof = self.workspace.max_edof();
        let default_state = J2State::default();

        process_ordered(
            cells,
            self.parallelism,
            |cell, cell_index| {
                with_element_scratch(max_edof, |scratch| {
                    let scatter = self.tangent_pattern.scatter_for_cell(cell_index);
                    let gp_offset = self.cell_gp_offsets[cell_index];
                    let ndof = cell.dofs.len();
                    let mut local_f = vec![0.0_f64; ndof];
                    let mut local_tangent = need_tangent.then(|| vec![0.0_f64; ndof * ndof]);
                    let mut local_states = if is_j2 {
                        Vec::with_capacity(cell.gauss.len())
                    } else {
                        Vec::new()
                    };
                    let mut local_stress = if need_stress {
                        Vec::with_capacity(cell.gauss.len())
                    } else {
                        Vec::new()
                    };
                    let db_buf = &mut scratch[..ndof];

                    for (gp_local, gp) in cell.gauss.iter().enumerate() {
                        let gp_index = gp_offset + gp_local;
                        let mut strain = [0.0_f64; MAX_STRAIN_DIM];
                        for (row, strain_value) in strain.iter_mut().take(n).enumerate() {
                            let mut sum = 0.0_f64;
                            for col in 0..ndof {
                                sum += gp.b[(row, col)] * u[cell.dofs[col]];
                            }
                            *strain_value = sum;
                        }
                        let committed_state = if is_j2 {
                            &committed[gp_index]
                        } else {
                            &default_state
                        };
                        let point =
                            model.evaluate_point(&strain[..n], committed_state, cell.cell_id)?;
                        if is_j2 {
                            local_states.push(point.state);
                        }
                        if need_stress {
                            local_stress.push(point.stress_3d);
                        }
                        let fac = gp.fac;
                        for (col, local_f_col) in local_f.iter_mut().enumerate().take(ndof) {
                            let mut value = 0.0_f64;
                            for (row, &stress) in point.stress.iter().enumerate().take(n) {
                                value += gp.b[(row, col)] * stress;
                            }
                            *local_f_col += value * fac;
                        }
                        if let Some(local_tangent) = local_tangent.as_mut() {
                            for (col, db_col) in db_buf.iter_mut().enumerate().take(ndof) {
                                for (row, db_entry) in db_col.iter_mut().take(n).enumerate() {
                                    let mut sum = 0.0_f64;
                                    for inner in 0..n {
                                        sum += point.tangent[(row, inner)] * gp.b[(inner, col)];
                                    }
                                    *db_entry = sum;
                                }
                            }
                            for i in 0..ndof {
                                for (j, db_col) in db_buf.iter().enumerate().take(ndof) {
                                    let position = scatter[i * ndof + j];
                                    if position == NO_ENTRY {
                                        continue;
                                    }
                                    let mut value = 0.0_f64;
                                    for (row, &db_value) in db_col.iter().take(n).enumerate() {
                                        value += gp.b[(row, i)] * db_value;
                                    }
                                    if value != 0.0 {
                                        local_tangent[i * ndof + j] += value * fac;
                                    }
                                }
                            }
                        }
                    }

                    Ok(ElementEvaluation {
                        f_int: local_f,
                        tangent: local_tangent,
                        trial_states: local_states,
                        gp_stress_3d: local_stress,
                    })
                })
            },
            |cell_index, contribution| {
                let cell = &cells[cell_index];
                let scatter = self.tangent_pattern.scatter_for_cell(cell_index);
                let gp_offset = self.cell_gp_offsets[cell_index];
                merge_element_evaluation(
                    cell,
                    scatter,
                    gp_offset,
                    contribution,
                    &mut f_int,
                    &mut tangent,
                    &mut trial_states,
                    &mut gp_stress_3d,
                );
                Ok(())
            },
        )?;

        Ok(Evaluation {
            f_int,
            tangent,
            trial_states,
            gp_stress_3d,
            contact: None,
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
        let n_gp = self.workspace.n_gp();
        let mut f_int = vec![0.0_f64; n_total];
        let mut gp_stress_3d = if need_stress {
            vec![[0.0_f64; MAX_STRAIN_DIM]; n_gp]
        } else {
            Vec::new()
        };
        let mut tangent = need_tangent.then(|| self.tangent_pattern.zeros_matrix());
        let cells = self.workspace.cells();
        let max_edof = self.workspace.max_edof();

        process_ordered(
            cells,
            self.parallelism,
            |cell, cell_index| {
                with_element_scratch(max_edof, |scratch| {
                    let scatter = self.tangent_pattern.scatter_for_cell(cell_index);
                    let ndof = cell.dofs.len();
                    let n_nodes = cell.nodes.len();
                    let mut local_f = vec![0.0_f64; ndof];
                    let mut local_tangent = need_tangent.then(|| vec![0.0_f64; ndof * ndof]);
                    let mut local_stress = if need_stress {
                        Vec::with_capacity(cell.gauss.len())
                    } else {
                        Vec::new()
                    };
                    let db_buf = &mut scratch[..ndof];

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
                                local_f[a * dim + i] += value * fac;
                            }
                        }

                        if need_stress {
                            let c = &response.cauchy;
                            local_stress
                                .push([c[0][0], c[1][1], c[2][2], c[0][1], c[1][2], c[2][0]]);
                        }

                        if let Some(local_tangent) = local_tangent.as_mut() {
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
                                let a = i_local / dim;
                                let i_comp = i_local % dim;
                                let ga = gp.grads[a];
                                for (j_local, db_col) in db_buf.iter().enumerate().take(ndof) {
                                    let position = scatter[i_local * ndof + j_local];
                                    if position == NO_ENTRY {
                                        continue;
                                    }
                                    let mut value = 0.0_f64;
                                    for (j_ref, &ga_j) in ga.iter().enumerate().take(dim) {
                                        value += ga_j * db_col[i_comp * dim + j_ref];
                                    }
                                    if value != 0.0 {
                                        local_tangent[i_local * ndof + j_local] += value * fac;
                                    }
                                }
                            }
                        }
                    }

                    Ok(ElementEvaluation {
                        f_int: local_f,
                        tangent: local_tangent,
                        trial_states: Vec::new(),
                        gp_stress_3d: local_stress,
                    })
                })
            },
            |cell_index, contribution| {
                let cell = &cells[cell_index];
                let scatter = self.tangent_pattern.scatter_for_cell(cell_index);
                let gp_offset = self.cell_gp_offsets[cell_index];
                merge_element_evaluation(
                    cell,
                    scatter,
                    gp_offset,
                    contribution,
                    &mut f_int,
                    &mut tangent,
                    &mut Vec::new(),
                    &mut gp_stress_3d,
                );
                Ok(())
            },
        )?;

        Ok(Evaluation {
            f_int,
            tangent,
            trial_states: Vec::new(),
            gp_stress_3d,
            contact: None,
        })
    }

    fn solve(&self, cfg: &CaseConfig) -> Result<NonlinearAnalysisResult, FemError> {
        let nl = cfg.nonlinear_config();
        validate_solver_config(&nl)?;

        let mut lambda = 0.0_f64;
        let mut increment = nl.initial_increment.min(1.0);
        let mut u_full = vec![0.0_f64; self.dof_map.n_total];
        let mut committed = match self.material {
            NonlinearMaterial::J2(_) => vec![J2State::default(); self.workspace.n_gp()],
            NonlinearMaterial::NeoHookean(_) | NonlinearMaterial::Linear(_) => Vec::new(),
        };
        let mut load_steps = Vec::new();
        let mut contact_load_steps = Vec::new();
        let mut n_newton_iterations = 0usize;
        let mut n_cutbacks = 0usize;
        let mut solver = SpdSolver::new();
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

            match self.solve_load_step(&u_full, &committed, target, &nl, &mut solver) {
                Ok(outcome) => {
                    let LoadStepOutcome {
                        u_full: next_u_full,
                        trial_states: next_committed,
                        iterations,
                        summary,
                        contact,
                    } = outcome;
                    n_newton_iterations += iterations;
                    last_relative_residual = summary.relative_residual;
                    u_full = next_u_full;
                    committed = next_committed;
                    lambda = target;
                    if let Some(diagnostics) = &contact {
                        contact_load_steps.push(ContactLoadStepSummary {
                            n_active_contacts: diagnostics.n_active_contacts,
                            max_penetration: diagnostics.max_penetration,
                        });
                    }
                    load_steps.push(summary);
                    if !step_had_cutback && iterations <= max_iterations / 2 {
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
            self.material.youngs_modulus() * max_disp_norm * self.workspace.domain_volume().sqrt();
        let equilibrium_rel_error = equilibrium_relative_error(
            diff_norm,
            f_norm,
            reaction_l1_norm,
            internal_force_norm,
            elastic_force_scale,
            self.contact_model.is_some(),
        );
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
            n_elements: self.workspace.cells().len(),
            n_total_dof: n_total,
            n_free_dof: self.dof_map.n_free,
            relative_residual: last_relative_residual,
            equilibrium_rel_error,
            max_displacement_norm: max_displacement_norm(&u_full, dim),
            reaction_sum,
        };

        let contact = match (&self.contact_model, &final_eval.contact) {
            (Some(model), Some(diagnostics)) => Some(ContactSummary {
                n_contact_pairs: model.n_contact_pairs(),
                n_active_contacts: diagnostics.n_active_contacts,
                max_penetration: diagnostics.max_penetration,
                load_steps: contact_load_steps,
            }),
            _ => None,
        };
        let nodal_contact_pressure = final_eval
            .contact
            .as_ref()
            .map(|diagnostics| diagnostics.nodal_contact_pressure.clone());

        Ok(NonlinearAnalysisResult {
            report,
            u_full,
            reaction_forces,
            nodal_von_mises,
            nodal_equivalent_plastic_strain,
            load_steps,
            n_newton_iterations,
            n_cutbacks,
            contact,
            nodal_contact_pressure,
        })
    }

    fn solve_load_step(
        &self,
        u_prev: &[f64],
        committed: &[J2State],
        lambda: f64,
        nl: &NonlinearConfig,
        solver: &mut SpdSolver,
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
                contact: initial_eval.contact,
            });
        }

        let n_total = self.dof_map.n_total;
        let mut iterations = 0usize;
        let mut u_trial = vec![0.0_f64; n_total];
        let mut last_contact_stable = true;
        while iterations < nl.max_iterations as usize {
            iterations += 1;
            let tangent_eval =
                self.evaluate(&u, committed, true, false)
                    .map_err(|err| LoadStepFailure {
                        reason: format!("failed to assemble tangent: {err}"),
                        relative_residual,
                        iterations,
                    })?;
            // Active set at the linearization point; used for the stable-set
            // convergence check against each trial displacement.
            let current_active = contact_active_flags(&tangent_eval.contact);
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
            let tangent = tangent_eval
                .tangent
                .as_ref()
                .ok_or_else(|| LoadStepFailure {
                    reason: "tangent matrix was not assembled".into(),
                    relative_residual,
                    iterations,
                })?;
            let delta_free = solver.solve(tangent, &rhs).map_err(|err| LoadStepFailure {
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
                            let trial_active = contact_active_flags(&trial_eval.contact);
                            let contact_stable = match (&current_active, &trial_active) {
                                (Some(current), Some(trial)) => current == trial,
                                (None, None) => true,
                                _ => false,
                            };
                            Ok(LineSearchTrial {
                                u: u_trial.clone(),
                                trial_states: trial_eval.trial_states,
                                residual_norm: l2_norm(&trial_residual),
                                contact_stable,
                                contact: trial_eval.contact,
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
            last_contact_stable = trial.contact_stable;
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
                    contact: trial.contact,
                });
            }
        }

        let reason = if !last_contact_stable && relative_residual <= nl.residual_tolerance {
            format!(
                "contact active set did not stabilize within max_iterations = {}",
                nl.max_iterations
            )
        } else {
            format!(
                "Newton-Raphson did not converge within max_iterations = {}",
                nl.max_iterations
            )
        };
        Err(LoadStepFailure {
            reason,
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
        for cell in self.workspace.cells() {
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
    use crate::material::MaterialModel;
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
                        contact_stable: true,
                        contact: None,
                    })
                } else if alpha == 0.25 {
                    Ok(LineSearchTrial {
                        u: vec![1.0e12],
                        trial_states: vec![state_with_peeq(0.25)],
                        residual_norm: 0.0,
                        contact_stable: true,
                        contact: None,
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
        assert_eq!(accepted.u.len(), 1);
        assert_abs_diff_eq!(accepted.u[0], 1.0e12, epsilon = 0.0);
        assert_eq!(accepted.trial_states.len(), 1);
        for (got, want) in accepted.trial_states[0].plastic_strain.iter().zip([0.0; 6]) {
            assert_abs_diff_eq!(*got, want, epsilon = 0.0);
        }
        assert_abs_diff_eq!(
            accepted.trial_states[0].equivalent_plastic_strain,
            0.25,
            epsilon = 0.0
        );
        assert!(accepted.converged);
        assert_abs_diff_eq!(accepted.increment_norm, 0.5, epsilon = 1e-15);
        assert_abs_diff_eq!(accepted.relative_residual, 0.0, epsilon = 0.0);
    }

    #[test]
    fn equilibrium_relaxation_is_gated_to_contact_analyses() {
        let elastic_scale = 1.0_f64;
        let roundoff = 1.0e-18_f64;

        let contact = equilibrium_relative_error(roundoff, 0.0, 0.0, 0.0, elastic_scale, true);
        assert_abs_diff_eq!(contact, 0.0, epsilon = 0.0);

        let non_contact = equilibrium_relative_error(roundoff, 0.0, 0.0, 0.0, elastic_scale, false);
        assert!(
            non_contact.is_finite() && non_contact > 0.0,
            "non-contact analyses must keep the existing equilibrium error formula"
        );
        assert_abs_diff_eq!(non_contact, roundoff / 1.0e-30, epsilon = 1e-6);

        let contact_real = equilibrium_relative_error(1.0, 10.0, 0.0, 10.0, elastic_scale, true);
        let non_contact_real =
            equilibrium_relative_error(1.0, 10.0, 0.0, 10.0, elastic_scale, false);
        assert_abs_diff_eq!(contact_real, non_contact_real, epsilon = 1e-15);
        assert_abs_diff_eq!(contact_real, 0.1, epsilon = 1e-15);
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
                    contact_stable: true,
                    contact: None,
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
            fracture: None,
            shell: None,
            contact: None,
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
            let tangent = eval.tangent.as_ref().expect("tangent was requested");
            for (row, col, value) in tangent.iter_lower() {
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
                        contact_stable: true,
                        contact: None,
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

    fn affine_dirichlet_for_test(
        mesh: &Mesh,
        strain_2d: [f64; 3],
        strain_3d: [f64; 6],
    ) -> Vec<crate::io::config::DirichletSpec> {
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
                specs.push(crate::io::config::DirichletSpec {
                    group: None,
                    node: Some(node),
                    components: vec![comp],
                    value: Some(value),
                });
            }
        }
        specs
    }

    fn nonlinear_case_config(
        model: MaterialModel,
        kind: ElasticityKind,
        mesh: &Mesh,
        strain_2d: [f64; 3],
        strain_3d: [f64; 6],
    ) -> CaseConfig {
        use crate::io::config::MaterialSpec;
        let is_j2 = matches!(model, MaterialModel::J2Plasticity);
        CaseConfig {
            mesh_path: "unused.msh".into(),
            material: MaterialSpec {
                model,
                youngs_modulus: 200_000.0,
                poisson_ratio: 0.3,
                kind,
                yield_stress: is_j2.then_some(250.0),
                hardening_modulus: is_j2.then_some(10_000.0),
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
            fracture: None,
            shell: None,
            contact: None,
        }
    }

    fn assert_nonlinear_results_agree(
        serial: &NonlinearAnalysisResult,
        parallel: &NonlinearAnalysisResult,
    ) {
        assert_eq!(serial.n_newton_iterations, parallel.n_newton_iterations);
        assert_eq!(serial.n_cutbacks, parallel.n_cutbacks);
        assert_eq!(serial.load_steps.len(), parallel.load_steps.len());
        assert_eq!(serial.u_full.len(), parallel.u_full.len());
        for (got, expected) in parallel.u_full.iter().zip(&serial.u_full) {
            assert_abs_diff_eq!(*got, *expected, epsilon = 1e-10);
        }
        for (got, expected) in parallel.reaction_forces.iter().zip(&serial.reaction_forces) {
            assert_abs_diff_eq!(*got, *expected, epsilon = 1e-6);
        }
        for (got, expected) in parallel.nodal_von_mises.iter().zip(&serial.nodal_von_mises) {
            assert_abs_diff_eq!(*got, *expected, epsilon = 1e-6);
        }
        match (
            &parallel.nodal_equivalent_plastic_strain,
            &serial.nodal_equivalent_plastic_strain,
        ) {
            (Some(got), Some(expected)) => {
                assert_eq!(got.len(), expected.len());
                for (got, expected) in got.iter().zip(expected) {
                    assert_abs_diff_eq!(*got, *expected, epsilon = 1e-10);
                }
            }
            (None, None) => {}
            other => panic!("plastic-strain presence mismatch: {other:?}"),
        }
        for (got, expected) in parallel.load_steps.iter().zip(&serial.load_steps) {
            assert_abs_diff_eq!(got.load_factor, expected.load_factor, epsilon = 1e-14);
            assert_eq!(got.iterations, expected.iterations);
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
    fn serial_and_parallel_nonlinear_j2_and_neo_hookean_agree() {
        use crate::mesh::{structured_hex, structured_quad};

        let quad = structured_quad(8, 8, 1.0, 1.0, false);
        let hex = structured_hex(4, 4, 4, 1.0, 1.0, 1.0, false);
        type NonlinearCase = (MaterialModel, ElasticityKind, Mesh, [f64; 3], [f64; 6]);
        let cases: Vec<NonlinearCase> = vec![
            (
                MaterialModel::J2Plasticity,
                ElasticityKind::PlaneStrain,
                quad.clone(),
                [0.002, -0.0005, 0.0005],
                [0.0; 6],
            ),
            (
                MaterialModel::J2Plasticity,
                ElasticityKind::ThreeDimensional,
                hex.clone(),
                [0.0; 3],
                [0.002, -0.0005, -0.0005, 0.0005, 0.0, 0.0],
            ),
            (
                MaterialModel::NeoHookean,
                ElasticityKind::PlaneStrain,
                quad,
                [0.02, -0.005, 0.005],
                [0.0; 6],
            ),
            (
                MaterialModel::NeoHookean,
                ElasticityKind::ThreeDimensional,
                hex,
                [0.0; 3],
                [0.02, -0.005, -0.005, 0.002, 0.0, 0.0],
            ),
        ];

        for (model, kind, mesh, strain_2d, strain_3d) in cases {
            let cfg = nonlinear_case_config(model, kind, &mesh, strain_2d, strain_3d);
            let serial =
                NonlinearStaticAnalysis::solve_with_parallelism(&mesh, &cfg, Parallelism::Serial)
                    .unwrap_or_else(|err| panic!("serial {model:?} solve failed: {err}"));
            let parallel =
                NonlinearStaticAnalysis::solve_with_parallelism(&mesh, &cfg, Parallelism::Parallel)
                    .unwrap_or_else(|err| panic!("parallel {model:?} solve failed: {err}"));
            assert_nonlinear_results_agree(&serial, &parallel);

            let parallel_repeat =
                NonlinearStaticAnalysis::solve_with_parallelism(&mesh, &cfg, Parallelism::Parallel)
                    .unwrap_or_else(|err| panic!("repeat parallel {model:?} solve failed: {err}"));
            assert_nonlinear_results_agree(&parallel, &parallel_repeat);
        }
    }
}
