//! Small-strain frictionless penalty contact helpers, reference surface
//! extraction, deterministic AABB broad phase, and NTS projection/gap.
//!
//! Phase 4C uses explicit master/slave boundary **Contact Pair** groups and a
//! normal penalty stiffness that is either configured explicitly per pair or
//! derived deterministically from the harmonic mean Young's modulus and the
//! minimum master characteristic length:
//!
//! $$k_n = 10 \frac{E_{\text{ref}}}{h_{\text{ref}}}, \qquad
//! E_{\text{ref}} = \frac{2 E_m E_s}{E_m + E_s}.$$
//!
//! The penalty helpers are pure and shared by validation and the contact solver
//! so the automatic formula has a single implementation. Reference geometry is
//! fixed in the reference configuration (small sliding): master facets and
//! outward normals come from [`MeshTopology`], broad-phase candidates use
//! deterministic reference AABBs, and the narrow phase projects candidate
//! slave nodes onto closed master facets with a clamped closest-point
//! convention.

use crate::error::FemError;
use crate::mesh::{Mesh, MeshTopology};

mod broad_phase;
mod geometry;
mod groups;
mod nts;
mod penalty;

pub use broad_phase::{
    Aabb, CONTACT_SEARCH_MARGIN_FACTOR, ContactCandidate, broad_phase_candidates,
    broad_phase_candidates_with_margin_factor,
};
pub use geometry::{ContactPairGeometry, MasterFacet, extract_contact_pair_geometry};
pub use groups::{
    ContactGroupResolutionError, ContactGroupResolutionErrorKind, ContactGroupRole,
    resolve_contact_boundary_group,
};
pub use nts::{
    NtsProjection, PROJECTION_BOUNDARY_TOLERANCE, ProjectionLocation, narrow_phase_projections,
    project_candidate,
};
pub use penalty::{
    CONTACT_CLOSURE_TOLERANCE, ContactContribution, ContactDiagnostics, ContactMaterial,
    ContactTangentEntry, PenaltyContactConstraint, PenaltyContactModel, PenaltyContactPair,
    PenaltyContactState, SmallStrainPointResponse, SmallStrainWithContactEvaluation,
    SparseContactContribution, assemble_penalty_contact, evaluate_small_strain_with_contact,
    resolve_penalty_contact_pairs,
};

/// Factor applied to $E_{\text{ref}} / h_{\text{ref}}$ for the automatic
/// penalty stiffness.
pub const AUTO_PENALTY_FACTOR: f64 = 10.0;

/// Validate an explicit contact penalty stiffness.
///
/// The value must be finite and strictly positive.
pub fn validate_penalty_stiffness(value: f64) -> Result<f64, FemError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(FemError::Config(format!(
            "contact penalty_stiffness must be finite and positive, got {value}"
        )))
    }
}

/// Harmonic mean of the master and slave Young's moduli:
/// $E_{\text{ref}} = 2 E_m E_s / (E_m + E_s)$.
///
/// Both moduli must be finite and strictly positive, and the result must be a
/// finite positive value.
pub fn harmonic_mean_youngs_modulus(e_master: f64, e_slave: f64) -> Result<f64, FemError> {
    if !e_master.is_finite() || e_master <= 0.0 {
        return Err(FemError::Config(format!(
            "contact master Young's modulus must be finite and positive, got {e_master}"
        )));
    }
    if !e_slave.is_finite() || e_slave <= 0.0 {
        return Err(FemError::Config(format!(
            "contact slave Young's modulus must be finite and positive, got {e_slave}"
        )));
    }
    let e_ref = 2.0 * e_master * e_slave / (e_master + e_slave);
    if !e_ref.is_finite() || e_ref <= 0.0 {
        return Err(FemError::Config(format!(
            "contact harmonic mean Young's modulus must be finite and positive, got {e_ref} \
             (master {e_master}, slave {e_slave})"
        )));
    }
    Ok(e_ref)
}

/// Minimum positive characteristic length of the master boundary cells.
///
/// In 2D the characteristic length is the master edge length; in 3D it is the
/// characteristic length of each master face, `sqrt(face area)`. Degenerate,
/// missing, or non-finite boundary geometry returns a structured error.
pub fn min_master_characteristic_size(mesh: &Mesh, master_tag: i32) -> Result<f64, FemError> {
    if mesh.dim != 2 && mesh.dim != 3 {
        return Err(FemError::Mesh(format!(
            "contact master characteristic size requires a 2D or 3D mesh, got mesh.dim = {}",
            mesh.dim
        )));
    }
    let topology = MeshTopology::new(mesh)?;
    let boundary_cells = topology.boundary_cell_indices(master_tag)?;
    let mut min_size = f64::INFINITY;
    for cell_index in boundary_cells {
        let measure = topology.boundary_cell_size(cell_index)?;
        let characteristic_length = if mesh.dim == 2 {
            measure
        } else {
            measure.sqrt()
        };
        if !characteristic_length.is_finite() || characteristic_length <= 0.0 {
            let cell = &mesh.cells[cell_index];
            return Err(FemError::Mesh(format!(
                "contact master boundary cell {} ({:?}, nodes {:?}) has invalid characteristic length {characteristic_length} (measure {measure})",
                cell.id, cell.cell_type, cell.nodes
            )));
        }
        if characteristic_length < min_size {
            min_size = characteristic_length;
        }
    }
    if !min_size.is_finite() || min_size <= 0.0 {
        return Err(FemError::Mesh(format!(
            "contact master boundary tag {master_tag} has no positive characteristic size"
        )));
    }
    Ok(min_size)
}

/// Automatic contact penalty stiffness
/// $k_n = 10 E_{\text{ref}} / h_{\text{ref}}$.
///
/// All inputs are validated; invalid moduli or a non-positive/non-finite
/// reference size return structured errors.
pub fn automatic_penalty_stiffness(
    e_master: f64,
    e_slave: f64,
    h_ref: f64,
) -> Result<f64, FemError> {
    if !h_ref.is_finite() || h_ref <= 0.0 {
        return Err(FemError::Config(format!(
            "contact reference characteristic length must be finite and positive, got {h_ref}"
        )));
    }
    let e_ref = harmonic_mean_youngs_modulus(e_master, e_slave)?;
    let stiffness = AUTO_PENALTY_FACTOR * e_ref / h_ref;
    if !stiffness.is_finite() || stiffness <= 0.0 {
        return Err(FemError::Config(format!(
            "automatic contact penalty stiffness must be finite and positive, got {stiffness}"
        )));
    }
    Ok(stiffness)
}

/// Resolve an explicit contact penalty stiffness or fall back to the automatic
/// formula.
///
/// An explicit value is validated on its own and does not require valid
/// material moduli or reference size.
pub fn resolve_penalty_stiffness(
    explicit: Option<f64>,
    e_master: f64,
    e_slave: f64,
    h_ref: f64,
) -> Result<f64, FemError> {
    match explicit {
        Some(value) => validate_penalty_stiffness(value),
        None => automatic_penalty_stiffness(e_master, e_slave, h_ref),
    }
}
