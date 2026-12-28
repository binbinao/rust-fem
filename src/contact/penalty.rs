//! Active normal penalty contact contribution for 2D/3D NTS **Contact Pairs**.
//!
//! The reference geometry, master facet, projection weights and outward normal
//! are fixed by [`super::extract_contact_pair_geometry`] and
//! [`super::narrow_phase_projections`] (small sliding). For one selected
//! slave-node/master-facet **Node-to-Segment Contact** point the current normal
//! gap is
//!
//! $$g(u) = g_0 + \left(u_s - \sum_a N_a u_{m_a}\right)\cdot n,$$
//!
//! where `g_0` is the reference gap, `N_a` are the fixed master facet weights
//! at the reference closest point and `n` is the unit reference outward master
//! normal. Positive gaps are separation and negative gaps are penetration.
//!
//! ## Penalty force, pressure and tangent
//!
//! A contact point is active when `g` is at or below the documented closure
//! tolerance [`CONTACT_CLOSURE_TOLERANCE`] (penetrating or closed); open gaps
//! beyond the tolerance contribute zero residual and zero tangent. For an
//! active point let `p = max(0, -g)` be the **Penetration** and let `k_n` be
//! the resolved normal penalty stiffness. The scalar **Contact Pressure** is
//!
//! $$p_c = k_n p \ge 0.$$
//!
//! No tensile force is ever generated: active points with `g >= 0` carry zero
//! pressure. The contact potential is `0.5 k_n p^2`, so its internal-force
//! (residual) contribution `f = ∂Π/∂u` is
//!
//! - slave node: `-p_c n` (the physical force exerted by the master on the
//!   slave is `+p_c n`),
//! - master facet node `a`: `+p_c N_a n`.
//!
//! The slave and master contributions cancel exactly when `sum(N_a) = 1`, so
//! the contact contribution is self-equilibrated. The consistent tangent is
//! the symmetric positive semidefinite rank-one form
//! `k_n (n⊗n) ⊗ (v⊗v)` with `v = e_s - sum_a N_a e_{m_a}`, i.e.
//!
//! - slave/slave: `+k_n n⊗n`,
//! - slave/master and master/slave: `-k_n N_a n⊗n`,
//! - master/master: `+k_n N_a N_b n⊗n`.
//!
//! The contribution is assembled into full node-interleaved DOF vectors and
//! symmetric tangent entries: [`PenaltyContactModel::evaluate_sparse`] returns
//! lower-triangle scatter entries used directly by the production active-set
//! Newton/load-stepping path, while [`PenaltyContactModel::evaluate`] keeps a
//! dense tangent for contract testing and the shared material evaluation seam.
//! Jacobian positivity is owned by [`crate::workspace::FemWorkspace`] and
//! `det(J)` is never masked with `abs`.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use nalgebra::DMatrix;

use crate::dof::DofMap;
use crate::error::FemError;
use crate::io::config::ContactConfig;
use crate::material::{
    ConstitutiveModel, ElasticityKind, J2Plasticity, J2State, LinearElastic, ResolvedMaterial,
};
use crate::mesh::Mesh;
use crate::workspace::FemWorkspace;

use super::broad_phase::broad_phase_candidates;
use super::geometry::{ContactPairGeometry, extract_contact_pair_geometry};
use super::groups::{ContactGroupRole, resolve_contact_boundary_group};
use super::nts::{NtsProjection, narrow_phase_projections};
use super::{
    min_master_characteristic_size, resolve_penalty_stiffness, validate_penalty_stiffness,
};

/// Normal-gap closure tolerance for active-set classification.
///
/// A contact point is active when its current normal gap is at or below this
/// tolerance (`g <= CONTACT_CLOSURE_TOLERANCE`): penetrating (`g < 0`) or
/// closed within numerical tolerance. Open gaps larger than this tolerance are
/// separated and contribute zero residual and zero tangent. Active points with
/// `g >= 0` still carry zero contact pressure (no tensile penalty).
pub const CONTACT_CLOSURE_TOLERANCE: f64 = 1.0e-12;

/// Small-strain material supported with contact: `LinearElastic` or
/// `J2Plasticity` (PlaneStrain / ThreeDimensional).
///
/// `NeoHookean`, `Shell`, phase-field and J2 `PlaneStress` contact are rejected
/// by [`ContactMaterial::from_resolved`] / [`ContactMaterial::validate_for_dimension`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ContactMaterial {
    LinearElastic(LinearElastic),
    J2Plasticity(J2Plasticity),
}

impl ContactMaterial {
    /// Resolve a configured material into a contact-compatible small-strain
    /// material.
    ///
    /// # Errors
    /// - [`FemError::Config`] for `NeoHookean` (contact supports only
    ///   `LinearElastic` and `J2Plasticity`).
    pub fn from_resolved(material: ResolvedMaterial) -> Result<Self, FemError> {
        match material {
            ResolvedMaterial::LinearElastic(material) => Ok(Self::LinearElastic(material)),
            ResolvedMaterial::J2Plasticity(material) => Ok(Self::J2Plasticity(material)),
            ResolvedMaterial::NeoHookean(_) => Err(FemError::Config(
                "contact configuration is not supported for NeoHookean materials; use LinearElastic or J2Plasticity"
                    .into(),
            )),
        }
    }

    /// Young's modulus used by the automatic penalty stiffness formula.
    pub fn youngs_modulus(&self) -> f64 {
        match self {
            Self::LinearElastic(material) => material.youngs_modulus,
            Self::J2Plasticity(material) => material.youngs_modulus,
        }
    }

    /// Constitutive kinematic kind.
    pub fn elasticity_kind(&self) -> ElasticityKind {
        match self {
            Self::LinearElastic(material) => material.kind,
            Self::J2Plasticity(material) => material.kind,
        }
    }

    /// Number of active Voigt strain components (3 for 2D, 6 for 3D).
    pub fn strain_dim(&self) -> usize {
        match self {
            Self::LinearElastic(material) => material.strain_dim(),
            Self::J2Plasticity(material) => material.strain_dim(),
        }
    }

    /// Validate material parameters and reject contact-incompatible models/kinds.
    pub fn validate(&self) -> Result<(), FemError> {
        match self {
            Self::LinearElastic(material) => {
                if material.kind == ElasticityKind::Shell {
                    return Err(FemError::Config(
                        "contact configuration is not supported for Shell materials".into(),
                    ));
                }
                LinearElastic::new(
                    material.youngs_modulus,
                    material.poisson_ratio,
                    material.kind,
                )?;
            }
            Self::J2Plasticity(material) => {
                if matches!(
                    material.kind,
                    ElasticityKind::PlaneStress | ElasticityKind::Shell
                ) {
                    return Err(FemError::Config(
                        "contact configuration does not support J2Plasticity with PlaneStress or Shell"
                            .into(),
                    ));
                }
                J2Plasticity::new(
                    material.youngs_modulus,
                    material.poisson_ratio,
                    material.kind,
                    material.yield_stress,
                    material.hardening_modulus,
                )?;
            }
        }
        Ok(())
    }

    /// Validate that this material is compatible with a `dim`-dimensional mesh.
    pub fn validate_for_dimension(&self, dim: usize) -> Result<(), FemError> {
        self.validate()?;
        let kind = self.elasticity_kind();
        let compatible = match dim {
            2 => matches!(
                kind,
                ElasticityKind::PlaneStress | ElasticityKind::PlaneStrain
            ),
            3 => kind == ElasticityKind::ThreeDimensional,
            _ => false,
        };
        if !compatible {
            return Err(FemError::Config(format!(
                "contact material kind {kind:?} is incompatible with mesh dimension {dim}"
            )));
        }
        Ok(())
    }

    /// Evaluate small-strain stress and consistent tangent at one material point.
    ///
    /// For `LinearElastic` this uses the existing constitutive `stress`/`tangent`
    /// contract; for `J2Plasticity` it uses the existing return-mapping
    /// `update` with the committed [`J2State`].
    pub fn evaluate_small_strain(
        &self,
        strain: &[f64],
        state: &J2State,
    ) -> Result<SmallStrainPointResponse, FemError> {
        match self {
            Self::LinearElastic(material) => {
                let strain_dim = material.strain_dim();
                if strain.len() != strain_dim {
                    return Err(FemError::InvalidMaterial(format!(
                        "LinearElastic expected {strain_dim} strain components for {:?}, got {}",
                        material.kind,
                        strain.len()
                    )));
                }
                if strain.iter().any(|value| !value.is_finite()) {
                    return Err(FemError::InvalidMaterial(
                        "LinearElastic strain contains a non-finite value".into(),
                    ));
                }
                let stress = material.stress(strain);
                let tangent = material.tangent();
                Ok(SmallStrainPointResponse {
                    stress,
                    tangent,
                    state: *state,
                })
            }
            Self::J2Plasticity(material) => {
                let point = material.update(strain, state)?;
                Ok(SmallStrainPointResponse {
                    stress: point.stress,
                    tangent: point.tangent,
                    state: point.state,
                })
            }
        }
    }
}

/// One material-point small-strain response.
#[derive(Debug, Clone, PartialEq)]
pub struct SmallStrainPointResponse {
    /// Stress in the active Voigt dimension (3 for 2D, 6 for 3D).
    pub stress: Vec<f64>,
    /// Consistent material tangent in the active Voigt dimension.
    pub tangent: DMatrix<f64>,
    /// Trial internal state (passthrough for `LinearElastic`).
    pub state: J2State,
}

/// Resolved frictionless penalty **Contact Pair**: fixed reference geometry
/// plus the resolved normal penalty stiffness `k_n`.
#[derive(Debug, Clone, PartialEq)]
pub struct PenaltyContactPair {
    pub geometry: ContactPairGeometry,
    pub penalty_stiffness: f64,
}

/// Resolve contact pairs from configuration using the existing group
/// resolution, reference geometry extraction and penalty stiffness helper.
///
/// The automatic penalty stiffness uses the harmonic mean of the master and
/// slave Young's moduli and the minimum master characteristic size:
/// `k_n = 10 E_ref / h_ref`. Because Phase 4C cases define a single global
/// material, `E_master = E_slave = material.youngs_modulus`.
///
/// # Errors
/// - [`FemError::Config`] for empty/invalid pairs, unresolved or malformed
///   boundary group names, same master/slave group, non-positive explicit
///   penalty, incompatible material/dimension, or automatic-penalty failures.
/// - [`FemError::Mesh`] from reference geometry extraction / characteristic
///   size validation.
pub fn resolve_penalty_contact_pairs(
    mesh: &Mesh,
    contact: &ContactConfig,
    material: &ContactMaterial,
) -> Result<Vec<PenaltyContactPair>, FemError> {
    material.validate_for_dimension(mesh.dim)?;
    if contact.pairs.is_empty() {
        return Err(FemError::Config("contact.pairs must be non-empty".into()));
    }
    if mesh.dim != 2 && mesh.dim != 3 {
        return Err(FemError::Config(format!(
            "contact configuration requires a 2D or 3D mesh, got mesh.dim = {}",
            mesh.dim
        )));
    }
    let topology = mesh.topology()?;
    let e_ref = material.youngs_modulus();
    let mut resolved = Vec::with_capacity(contact.pairs.len());
    for (pair_index, pair) in contact.pairs.iter().enumerate() {
        let master_tag = resolve_contact_boundary_group(
            mesh,
            pair_index,
            ContactGroupRole::Master,
            &pair.master,
        )?;
        let slave_tag =
            resolve_contact_boundary_group(mesh, pair_index, ContactGroupRole::Slave, &pair.slave)?;
        if master_tag == slave_tag {
            return Err(FemError::Config(format!(
                "contact.pairs[{pair_index}] master and slave must be distinct boundary groups, both resolve to group tag {master_tag}"
            )));
        }
        let geometry = extract_contact_pair_geometry(&topology, master_tag, slave_tag)?;
        let h_ref = min_master_characteristic_size(mesh, master_tag)?;
        let penalty_stiffness =
            resolve_penalty_stiffness(pair.penalty_stiffness, e_ref, e_ref, h_ref)?;
        resolved.push(PenaltyContactPair {
            geometry,
            penalty_stiffness,
        });
    }
    Ok(resolved)
}

/// One fixed reference-geometry NTS contact constraint: a slave node paired
/// with one master facet, its clamped reference weights/normal and penalty.
#[derive(Debug, Clone, PartialEq)]
pub struct PenaltyContactConstraint {
    /// Index into the configured contact pair list.
    pub pair_index: usize,
    pub slave_node: usize,
    pub master_facet: usize,
    pub master_nodes: Vec<usize>,
    pub master_weights: Vec<f64>,
    pub normal: [f64; 3],
    pub reference_gap: f64,
    pub penalty_stiffness: f64,
}

/// Prepared reference-geometry penalty contact model for all configured pairs.
///
/// Projection topology, master facet, weights and normal are selected once in
/// the reference configuration by deterministic closest-point distance (ties
/// favour the lower master facet index) and reused for all displacement states.
/// No contact history state is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct PenaltyContactModel {
    dim: usize,
    n_nodes: usize,
    n_contact_pairs: usize,
    constraints: Vec<PenaltyContactConstraint>,
}

impl PenaltyContactModel {
    /// Build a reference-geometry model from resolved pairs.
    ///
    /// Broad phase and narrow phase are evaluated on the reference mesh; each
    /// slave node keeps the closest master facet projection (minimum Euclidean
    /// distance to the clamped closest point, ties favour the lower facet
    /// index) so a single slave node contributes at most one constraint per
    /// contact pair.
    ///
    /// # Errors
    /// - [`FemError::Config`] for unsupported mesh dimensions or invalid pair
    ///   penalty stiffness.
    /// - [`FemError::Mesh`] propagated from broad-phase/narrow-phase geometry.
    pub fn new(mesh: &Mesh, pairs: &[PenaltyContactPair]) -> Result<Self, FemError> {
        if mesh.dim != 2 && mesh.dim != 3 {
            return Err(FemError::Config(format!(
                "contact model requires a 2D or 3D mesh, got mesh.dim = {}",
                mesh.dim
            )));
        }
        let mut constraints = Vec::new();
        for (pair_index, pair) in pairs.iter().enumerate() {
            validate_penalty_stiffness(pair.penalty_stiffness)?;
            if pair.geometry.dim != mesh.dim {
                return Err(FemError::Config(format!(
                    "contact pair {pair_index} geometry dimension {} does not match mesh dimension {}",
                    pair.geometry.dim, mesh.dim
                )));
            }
            let candidates = broad_phase_candidates(mesh, &pair.geometry)?;
            let projections = narrow_phase_projections(mesh, &pair.geometry, &candidates)?;
            let mut best: BTreeMap<usize, (f64, NtsProjection)> = BTreeMap::new();
            for projection in projections {
                let slave_point = *mesh.nodes.get(projection.slave_node).ok_or_else(|| {
                    FemError::Mesh(format!(
                        "contact slave node {} out of bounds (n_nodes = {})",
                        projection.slave_node,
                        mesh.nodes.len()
                    ))
                })?;
                let dx = slave_point[0] - projection.closest_point[0];
                let dy = slave_point[1] - projection.closest_point[1];
                let dz = slave_point[2] - projection.closest_point[2];
                let distance_sq = dx * dx + dy * dy + dz * dz;
                if !distance_sq.is_finite() {
                    return Err(FemError::Mesh(format!(
                        "contact slave node {} produced non-finite reference distance",
                        projection.slave_node
                    )));
                }
                let replace = match best.get(&projection.slave_node) {
                    None => true,
                    Some((best_distance_sq, best_projection)) => {
                        match distance_sq.total_cmp(best_distance_sq) {
                            Ordering::Less => true,
                            Ordering::Greater => false,
                            Ordering::Equal => {
                                projection.master_facet < best_projection.master_facet
                            }
                        }
                    }
                };
                if replace {
                    best.insert(projection.slave_node, (distance_sq, projection));
                }
            }
            for (slave_node, (_, projection)) in best {
                let facet = &pair.geometry.master_facets[projection.master_facet];
                if projection.master_weights.len() != facet.nodes.len() {
                    return Err(FemError::Mesh(format!(
                        "contact projection weights length {} does not match master facet {} node count {}",
                        projection.master_weights.len(),
                        projection.master_facet,
                        facet.nodes.len()
                    )));
                }
                if projection
                    .master_weights
                    .iter()
                    .any(|weight| !weight.is_finite())
                {
                    return Err(FemError::Mesh(format!(
                        "contact master facet {} produced non-finite shape weights",
                        projection.master_facet
                    )));
                }
                constraints.push(PenaltyContactConstraint {
                    pair_index,
                    slave_node,
                    master_facet: projection.master_facet,
                    master_nodes: facet.nodes.clone(),
                    master_weights: projection.master_weights,
                    normal: projection.normal,
                    reference_gap: projection.gap,
                    penalty_stiffness: pair.penalty_stiffness,
                });
            }
        }
        Ok(Self {
            dim: mesh.dim,
            n_nodes: mesh.nodes.len(),
            n_contact_pairs: pairs.len(),
            constraints,
        })
    }

    /// Resolve configured pairs and build the reference contact model.
    pub fn from_config(
        mesh: &Mesh,
        contact: &ContactConfig,
        material: &ContactMaterial,
    ) -> Result<Self, FemError> {
        let pairs = resolve_penalty_contact_pairs(mesh, contact, material)?;
        Self::new(mesh, &pairs)
    }

    /// Mesh topological dimension (2 or 3).
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Number of mesh nodes used by `evaluate`.
    pub fn n_nodes(&self) -> usize {
        self.n_nodes
    }

    /// Number of configured contact pairs.
    pub fn n_contact_pairs(&self) -> usize {
        self.n_contact_pairs
    }

    /// Selected deterministic reference constraints.
    pub fn constraints(&self) -> &[PenaltyContactConstraint] {
        &self.constraints
    }

    /// Evaluate the active normal penalty contact contribution at `u_full`.
    ///
    /// `u_full` is the full node-interleaved displacement vector of length
    /// `n_nodes * dim`. The returned residual is the contact internal-force
    /// contribution `∂Π_c/∂u` (`R = f_int - f_ext` convention) and the tangent
    /// is its symmetric positive semidefinite derivative.
    ///
    /// This dense contract seam is kept for standalone evaluation and tests;
    /// production Newton/line-search evaluation uses
    /// [`Self::evaluate_sparse`] so no `n_total x n_total` tangent is ever
    /// allocated for large contact meshes.
    ///
    /// # Errors
    /// - [`FemError::Config`] for wrong-length or non-finite displacement.
    /// - [`FemError::Mesh`] if an evaluated gap is non-finite.
    pub fn evaluate(&self, u_full: &[f64]) -> Result<ContactContribution, FemError> {
        let sparse = self.evaluate_sparse(u_full, true)?;
        let n_total = self.n_nodes * self.dim;
        let mut tangent = DMatrix::zeros(n_total, n_total);
        for entry in &sparse.tangent_entries {
            tangent[(entry.row, entry.col)] += entry.value;
            if entry.row != entry.col {
                tangent[(entry.col, entry.row)] += entry.value;
            }
        }
        Ok(ContactContribution {
            residual: sparse.residual,
            tangent,
            diagnostics: sparse.diagnostics,
        })
    }

    /// Evaluate the active normal penalty contact contribution at `u_full`
    /// with sparse tangent scatter entries.
    ///
    /// `u_full` is the full node-interleaved displacement vector of length
    /// `n_nodes * dim`. The residual is always assembled; when `need_tangent`
    /// is `false` no tangent work or storage is performed, so residual-only
    /// Newton/line-search evaluations stay `O(n_constraints * dim^2)` without
    /// any `n_total x n_total` allocation. When `need_tangent` is `true`,
    /// [`SparseContactContribution::tangent_entries`] lists lower-triangle
    /// (`row >= col`) symmetric tangent entries that scatter directly into the
    /// free-DOF CSR slots.
    ///
    /// # Errors
    /// - [`FemError::Config`] for wrong-length or non-finite displacement.
    /// - [`FemError::Mesh`] if an evaluated gap is non-finite.
    pub fn evaluate_sparse(
        &self,
        u_full: &[f64],
        need_tangent: bool,
    ) -> Result<SparseContactContribution, FemError> {
        let n_total = self.n_nodes * self.dim;
        if u_full.len() != n_total {
            return Err(FemError::Config(format!(
                "contact evaluation expected displacement length {n_total} (n_nodes={} * dim={}), got {}",
                self.n_nodes,
                self.dim,
                u_full.len()
            )));
        }
        if u_full.iter().any(|value| !value.is_finite()) {
            return Err(FemError::Config(
                "contact evaluation displacement contains a non-finite value".into(),
            ));
        }

        let mut residual = vec![0.0_f64; n_total];
        let mut tangent_entries = Vec::new();
        let mut nodal_contact_pressure = vec![0.0_f64; self.n_nodes];
        let mut contacts = Vec::with_capacity(self.constraints.len());
        let mut n_active_contacts = 0usize;
        let mut max_penetration = 0.0_f64;

        for constraint in &self.constraints {
            let dim = self.dim;
            let mut relative = 0.0_f64;
            for component in 0..dim {
                let slave_disp = u_full[constraint.slave_node * dim + component];
                let mut master_disp = 0.0_f64;
                for (&node, &weight) in constraint
                    .master_nodes
                    .iter()
                    .zip(&constraint.master_weights)
                {
                    master_disp += weight * u_full[node * dim + component];
                }
                relative += (slave_disp - master_disp) * constraint.normal[component];
            }
            let gap = constraint.reference_gap + relative;
            if !gap.is_finite() {
                return Err(FemError::Mesh(format!(
                    "contact pair {} slave node {} produced non-finite normal gap {gap}",
                    constraint.pair_index, constraint.slave_node
                )));
            }
            let active = gap <= CONTACT_CLOSURE_TOLERANCE;
            let penetration = if active { (-gap).max(0.0) } else { 0.0 };
            let pressure = if active {
                constraint.penalty_stiffness * penetration
            } else {
                0.0
            };

            if active {
                n_active_contacts += 1;
                if penetration > max_penetration {
                    max_penetration = penetration;
                }
                nodal_contact_pressure[constraint.slave_node] += pressure;

                let k_n = constraint.penalty_stiffness;
                let normal = constraint.normal;
                for component in 0..dim {
                    residual[constraint.slave_node * dim + component] -=
                        pressure * normal[component];
                    for (&node, &weight) in constraint
                        .master_nodes
                        .iter()
                        .zip(&constraint.master_weights)
                    {
                        residual[node * dim + component] += pressure * weight * normal[component];
                    }
                }

                if need_tangent {
                    // Symmetric PSD rank-one tangent k_n (v⊗v) with
                    // v = e_s - Σ N_a e_m_a in node-interleaved DOF order.
                    // Only the lower triangle is emitted once; shared DOFs
                    // between constraints accumulate as duplicate entries.
                    let mut coefficients: Vec<(usize, f64)> =
                        Vec::with_capacity((1 + constraint.master_nodes.len()) * dim);
                    for (component, &normal_component) in normal.iter().enumerate().take(dim) {
                        coefficients
                            .push((constraint.slave_node * dim + component, normal_component));
                    }
                    for (&node, &weight) in constraint
                        .master_nodes
                        .iter()
                        .zip(&constraint.master_weights)
                    {
                        for (component, &normal_component) in normal.iter().enumerate().take(dim) {
                            let dof = node * dim + component;
                            let coefficient = -weight * normal_component;
                            if let Some((_, existing)) = coefficients
                                .iter_mut()
                                .find(|(existing_dof, _)| *existing_dof == dof)
                            {
                                *existing += coefficient;
                            } else {
                                coefficients.push((dof, coefficient));
                            }
                        }
                    }
                    for i in 0..coefficients.len() {
                        let (dof_i, coeff_i) = coefficients[i];
                        for &(dof_j, coeff_j) in &coefficients[..=i] {
                            let value = k_n * coeff_i * coeff_j;
                            if value == 0.0 {
                                continue;
                            }
                            let (row, col) = if dof_i >= dof_j {
                                (dof_i, dof_j)
                            } else {
                                (dof_j, dof_i)
                            };
                            tangent_entries.push(ContactTangentEntry { row, col, value });
                        }
                    }
                }
            }

            contacts.push(PenaltyContactState {
                pair_index: constraint.pair_index,
                slave_node: constraint.slave_node,
                master_facet: constraint.master_facet,
                master_nodes: constraint.master_nodes.clone(),
                master_weights: constraint.master_weights.clone(),
                normal: constraint.normal,
                reference_gap: constraint.reference_gap,
                gap,
                penetration,
                active,
                pressure,
                penalty_stiffness: constraint.penalty_stiffness,
            });
        }

        let diagnostics = ContactDiagnostics {
            n_contact_pairs: self.n_contact_pairs,
            n_contact_points: contacts.len(),
            n_active_contacts,
            max_penetration,
            nodal_contact_pressure,
            contacts,
        };
        Ok(SparseContactContribution {
            residual,
            tangent_entries,
            diagnostics,
        })
    }
}

/// Current kinematic and force state of one NTS contact point.
#[derive(Debug, Clone, PartialEq)]
pub struct PenaltyContactState {
    pub pair_index: usize,
    pub slave_node: usize,
    pub master_facet: usize,
    pub master_nodes: Vec<usize>,
    pub master_weights: Vec<f64>,
    pub normal: [f64; 3],
    pub reference_gap: f64,
    /// Current normal gap including the small-sliding displacement term.
    pub gap: f64,
    /// Non-negative penetration `max(0, -gap)` on active points.
    pub penetration: f64,
    /// Active-set status (`gap <= CONTACT_CLOSURE_TOLERANCE`).
    pub active: bool,
    /// Non-negative scalar contact pressure `k_n * penetration`.
    pub pressure: f64,
    pub penalty_stiffness: f64,
}

impl PenaltyContactState {
    /// Physical contact force exerted by the master on the slave node:
    /// `+pressure * normal` on active points, zero on inactive points.
    pub fn slave_contact_force(&self) -> [f64; 3] {
        if self.active {
            [
                self.pressure * self.normal[0],
                self.pressure * self.normal[1],
                self.pressure * self.normal[2],
            ]
        } else {
            [0.0; 3]
        }
    }
}

/// Contact pressure/penetration diagnostics for one evaluated displacement state.
#[derive(Debug, Clone, PartialEq)]
pub struct ContactDiagnostics {
    pub n_contact_pairs: usize,
    /// Number of resolved NTS slave-node/master-facet constraints evaluated.
    pub n_contact_points: usize,
    pub n_active_contacts: usize,
    pub max_penetration: f64,
    /// Nodal scalar contact pressure field (length `n_nodes`): accumulated
    /// active slave-node pressure, zero on non-contact/free nodes.
    pub nodal_contact_pressure: Vec<f64>,
    /// Deterministic per-contact current states.
    pub contacts: Vec<PenaltyContactState>,
}

/// One lower-triangle (`row >= col`) sparse contact tangent entry in global
/// node-interleaved DOF order.
///
/// Dense consumers symmetrize an entry into `(row, col)` and `(col, row)` when
/// `row != col`. Multiple active constraints may emit duplicate entries for
/// shared master-facet DOFs; consumers sum all entries.
#[derive(Debug, Clone, PartialEq)]
pub struct ContactTangentEntry {
    pub row: usize,
    pub col: usize,
    pub value: f64,
}

/// Contact internal-force residual, sparse symmetric tangent entries and
/// diagnostics for one evaluated displacement state.
#[derive(Debug, Clone, PartialEq)]
pub struct SparseContactContribution {
    /// Contact internal force `∂Π_c/∂u` (length `n_nodes * dim`).
    pub residual: Vec<f64>,
    /// Lower-triangle tangent entries; empty when evaluated residual-only.
    pub tangent_entries: Vec<ContactTangentEntry>,
    pub diagnostics: ContactDiagnostics,
}

/// Contact internal-force residual and symmetric tangent contribution in full
/// node-interleaved DOF order.
#[derive(Debug, Clone, PartialEq)]
pub struct ContactContribution {
    /// Contact internal force `∂Π_c/∂u` (length `n_nodes * dim`).
    pub residual: Vec<f64>,
    /// Symmetric positive semidefinite contact tangent (`n_total x n_total`).
    pub tangent: DMatrix<f64>,
    pub diagnostics: ContactDiagnostics,
}

impl ContactContribution {
    /// Add this contribution into an existing full residual vector and tangent.
    ///
    /// # Errors
    /// - [`FemError::Config`] when destination dimensions do not match.
    pub fn accumulate_into(
        &self,
        residual: &mut [f64],
        tangent: &mut DMatrix<f64>,
    ) -> Result<(), FemError> {
        let n_total = self.residual.len();
        if residual.len() != n_total || tangent.nrows() != n_total || tangent.ncols() != n_total {
            return Err(FemError::Config(format!(
                "contact contribution dimensions ({n_total}) do not match destination residual length {} and tangent {}x{}",
                residual.len(),
                tangent.nrows(),
                tangent.ncols()
            )));
        }
        for (destination, contribution) in residual.iter_mut().zip(&self.residual) {
            *destination += *contribution;
        }
        for (destination, contribution) in tangent.iter_mut().zip(self.tangent.iter()) {
            *destination += *contribution;
        }
        Ok(())
    }

    /// Restrict the contact residual to the free-DOF equations of `dof_map`.
    pub fn free_residual(&self, dof_map: &DofMap) -> Result<Vec<f64>, FemError> {
        if dof_map.n_total != self.residual.len() {
            return Err(FemError::Config(format!(
                "contact residual length {} does not match DOF map total {}",
                self.residual.len(),
                dof_map.n_total
            )));
        }
        let mut free_residual = vec![0.0_f64; dof_map.n_free];
        for (global, free) in dof_map.free_index.iter().enumerate() {
            if let Some(index) = free {
                free_residual[*index] = self.residual[global];
            }
        }
        Ok(free_residual)
    }

    /// Restrict the contact tangent to the free-DOF block of `dof_map`.
    pub fn free_tangent(&self, dof_map: &DofMap) -> Result<DMatrix<f64>, FemError> {
        if dof_map.n_total != self.tangent.nrows() || dof_map.n_total != self.tangent.ncols() {
            return Err(FemError::Config(format!(
                "contact tangent dimension {}x{} does not match DOF map total {}",
                self.tangent.nrows(),
                self.tangent.ncols(),
                dof_map.n_total
            )));
        }
        let mut free_tangent = DMatrix::zeros(dof_map.n_free, dof_map.n_free);
        for (global_row, free_row) in dof_map.free_index.iter().enumerate() {
            let Some(row) = free_row else { continue };
            for (global_col, free_col) in dof_map.free_index.iter().enumerate() {
                let Some(col) = free_col else { continue };
                free_tangent[(*row, *col)] = self.tangent[(global_row, global_col)];
            }
        }
        Ok(free_tangent)
    }
}

/// Convenience one-shot evaluation of resolved penalty pairs at `u_full`.
pub fn assemble_penalty_contact(
    mesh: &Mesh,
    pairs: &[PenaltyContactPair],
    u_full: &[f64],
) -> Result<ContactContribution, FemError> {
    let model = PenaltyContactModel::new(mesh, pairs)?;
    model.evaluate(u_full)
}

/// Total small-strain material + contact internal force/tangent at one state.
#[derive(Debug, Clone, PartialEq)]
pub struct SmallStrainWithContactEvaluation {
    /// Total internal force `f_material + f_contact` (full DOF).
    pub residual: Vec<f64>,
    /// Total consistent tangent `K_material + K_contact` (full DOF, symmetric).
    pub tangent: DMatrix<f64>,
    /// Contact-only contribution with pressure/penetration diagnostics.
    pub contact: ContactContribution,
    /// Trial J2 states in workspace Gauss-point order (empty for LinearElastic).
    pub trial_j2_states: Vec<J2State>,
}

/// Evaluate `LinearElastic` or `J2Plasticity` small-strain domain response and
/// add the active penalty contact contribution at `u_full`.
///
/// This is a pure evaluation seam (no Newton iteration or load stepping): it
/// reuses [`FemWorkspace`] geometry/`B` matrices (which reject `det(J) <=
/// 1e-14` without `abs` masking), the existing material evaluation contracts,
/// and [`PenaltyContactModel::evaluate`].
///
/// `committed_j2_states` is ignored for `LinearElastic` and must match the
/// workspace Gauss-point count for `J2Plasticity`.
pub fn evaluate_small_strain_with_contact(
    mesh: &Mesh,
    material: &ContactMaterial,
    model: &PenaltyContactModel,
    u_full: &[f64],
    committed_j2_states: &[J2State],
) -> Result<SmallStrainWithContactEvaluation, FemError> {
    material.validate_for_dimension(mesh.dim)?;
    let dim = mesh.dim;
    let n_nodes = mesh.nodes.len();
    let n_total = n_nodes * dim;
    if u_full.len() != n_total {
        return Err(FemError::Config(format!(
            "small-strain contact evaluation expected displacement length {n_total}, got {}",
            u_full.len()
        )));
    }
    if u_full.iter().any(|value| !value.is_finite()) {
        return Err(FemError::Config(
            "small-strain contact evaluation displacement contains a non-finite value".into(),
        ));
    }
    if model.dim() != dim || model.n_nodes() != n_nodes {
        return Err(FemError::Config(format!(
            "contact model (dim={}, n_nodes={}) does not match mesh (dim={dim}, n_nodes={n_nodes})",
            model.dim(),
            model.n_nodes()
        )));
    }

    let workspace = FemWorkspace::new(mesh)?;
    let strain_dim = material.strain_dim();
    let is_j2 = matches!(material, ContactMaterial::J2Plasticity(_));
    if is_j2 && committed_j2_states.len() != workspace.n_gp() {
        return Err(FemError::Config(format!(
            "J2 contact evaluation expected {} committed Gauss-point states, got {}",
            workspace.n_gp(),
            committed_j2_states.len()
        )));
    }
    let default_state = J2State::default();
    let mut trial_j2_states = if is_j2 {
        vec![J2State::default(); workspace.n_gp()]
    } else {
        Vec::new()
    };
    let mut residual = vec![0.0_f64; n_total];
    let mut tangent = DMatrix::zeros(n_total, n_total);

    let mut gp_index = 0usize;
    for cell in workspace.cells() {
        let ndof = cell.dofs.len();
        for gauss in &cell.gauss {
            let mut strain = vec![0.0_f64; strain_dim];
            for (row, value) in strain.iter_mut().enumerate() {
                let mut sum = 0.0_f64;
                for col in 0..ndof {
                    sum += gauss.b[(row, col)] * u_full[cell.dofs[col]];
                }
                *value = sum;
            }
            let state = if is_j2 {
                &committed_j2_states[gp_index]
            } else {
                &default_state
            };
            let point = material.evaluate_small_strain(&strain, state)?;
            if is_j2 {
                trial_j2_states[gp_index] = point.state;
            }
            let fac = gauss.fac;
            for col in 0..ndof {
                let mut value = 0.0_f64;
                for row in 0..strain_dim {
                    value += gauss.b[(row, col)] * point.stress[row];
                }
                residual[cell.dofs[col]] += value * fac;
            }
            for i in 0..ndof {
                for j in 0..ndof {
                    let mut value = 0.0_f64;
                    for row in 0..strain_dim {
                        let b_i = gauss.b[(row, i)];
                        if b_i == 0.0 {
                            continue;
                        }
                        for col in 0..strain_dim {
                            value += b_i * point.tangent[(row, col)] * gauss.b[(col, j)];
                        }
                    }
                    tangent[(cell.dofs[i], cell.dofs[j])] += value * fac;
                }
            }
            gp_index += 1;
        }
    }

    let contact = model.evaluate(u_full)?;
    contact.accumulate_into(&mut residual, &mut tangent)?;
    Ok(SmallStrainWithContactEvaluation {
        residual,
        tangent,
        contact,
        trial_j2_states,
    })
}
