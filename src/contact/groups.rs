//! Shared resolution of configured master/slave **Contact Pair** boundary
//! groups.
//!
//! Both configuration validation (which maps failures to stable validation
//! codes) and solver pair resolution (which maps failures to
//! [`FemError::Config`]) use [`resolve_contact_boundary_group`], so group-name
//! trimming, numeric tag aliases, dimension checks and empty-boundary checks
//! have a single implementation and cannot drift.

use std::fmt;

use crate::error::FemError;
use crate::mesh::Mesh;

/// Role of a boundary group inside a configured **Contact Pair**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactGroupRole {
    Master,
    Slave,
}

impl ContactGroupRole {
    /// Configuration field role name (`"master"` or `"slave"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Master => "master",
            Self::Slave => "slave",
        }
    }
}

/// Structured reason a configured contact boundary group could not be
/// resolved against a mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContactGroupResolutionErrorKind {
    /// The configured value is empty or whitespace-only.
    Empty,
    /// No physical group or boundary cells match the configured name/tag.
    NotFound { name: String },
    /// The resolved physical group has the wrong dimension.
    WrongDimension {
        name: String,
        /// Present when the input was resolved as a numeric tag.
        tag: Option<i32>,
        dimension: usize,
        expected: usize,
    },
    /// The tag matches a boundary-dimension group (or raw boundary tag) with
    /// no non-empty boundary cells.
    InvalidBoundary {
        /// Present when the input was resolved by group name.
        name: Option<String>,
        tag: i32,
        detail: String,
    },
}

/// Structured contact boundary group resolution failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactGroupResolutionError {
    pub pair_index: usize,
    pub role: ContactGroupRole,
    pub kind: ContactGroupResolutionErrorKind,
}

impl fmt::Display for ContactGroupResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "contact.pairs[{}].{}",
            self.pair_index,
            self.role.as_str()
        )?;
        match &self.kind {
            ContactGroupResolutionErrorKind::Empty => f.write_str(" must not be empty"),
            ContactGroupResolutionErrorKind::NotFound { name } => {
                write!(f, " group '{name}' was not found")
            }
            ContactGroupResolutionErrorKind::WrongDimension {
                name,
                tag,
                dimension,
                expected,
            } => match tag {
                Some(tag) => write!(
                    f,
                    " numeric group tag {tag} has dimension {dimension} (must be boundary dimension {expected})"
                ),
                None => write!(
                    f,
                    " group '{name}' has dimension {dimension} (must be boundary dimension {expected})"
                ),
            },
            ContactGroupResolutionErrorKind::InvalidBoundary { name, tag, detail } => match name {
                Some(name) => write!(
                    f,
                    " group '{name}' cannot be resolved as a non-empty boundary group: {detail}"
                ),
                None => write!(
                    f,
                    " group tag {tag} cannot be resolved as a non-empty boundary group: {detail}"
                ),
            },
        }
    }
}

impl From<ContactGroupResolutionError> for FemError {
    fn from(error: ContactGroupResolutionError) -> Self {
        Self::Config(error.to_string())
    }
}

fn resolve_boundary_tag(
    mesh: &Mesh,
    pair_index: usize,
    role: ContactGroupRole,
    tag: i32,
    name: Option<String>,
) -> Result<i32, ContactGroupResolutionError> {
    match mesh.boundary_cells(tag) {
        Ok(_) => Ok(tag),
        Err(error) => Err(ContactGroupResolutionError {
            pair_index,
            role,
            kind: ContactGroupResolutionErrorKind::InvalidBoundary {
                name,
                tag,
                detail: error.to_string(),
            },
        }),
    }
}

/// Resolve one configured master/slave boundary group name or numeric tag to
/// its boundary physical-group tag.
///
/// Resolution order matches the rest of the boundary-condition validators:
/// trimmed boundary-dimension group name, any-dimension group name (wrong
/// dimension), numeric tag declared at the boundary dimension, numeric tag
/// declared at another dimension (wrong dimension), then an undeclared numeric
/// tag checked directly against boundary cells. Every result is checked for a
/// non-empty boundary cell set.
///
/// # Errors
/// - [`ContactGroupResolutionErrorKind::Empty`] for empty/whitespace input.
/// - [`ContactGroupResolutionErrorKind::NotFound`] for unknown names.
/// - [`ContactGroupResolutionErrorKind::WrongDimension`] for non-boundary
///   named or numeric groups.
/// - [`ContactGroupResolutionErrorKind::InvalidBoundary`] when the resolved
///   tag has no non-empty boundary cells.
pub fn resolve_contact_boundary_group(
    mesh: &Mesh,
    pair_index: usize,
    role: ContactGroupRole,
    value: &str,
) -> Result<i32, ContactGroupResolutionError> {
    let error = |kind| ContactGroupResolutionError {
        pair_index,
        role,
        kind,
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(error(ContactGroupResolutionErrorKind::Empty));
    }
    let boundary_dim = mesh.dim.saturating_sub(1);
    if let Some(group) = mesh
        .physical_groups
        .iter()
        .find(|group| group.dimension == boundary_dim && group.name.as_deref() == Some(trimmed))
    {
        return resolve_boundary_tag(mesh, pair_index, role, group.tag, Some(trimmed.to_string()));
    }
    if let Some(group) = mesh
        .physical_groups
        .iter()
        .find(|group| group.name.as_deref() == Some(trimmed))
    {
        return Err(error(ContactGroupResolutionErrorKind::WrongDimension {
            name: trimmed.to_string(),
            tag: None,
            dimension: group.dimension,
            expected: boundary_dim,
        }));
    }
    if let Ok(tag) = trimmed.parse::<i32>() {
        if let Some(group) = mesh
            .physical_groups
            .iter()
            .find(|group| group.tag == tag && group.dimension == boundary_dim)
        {
            return resolve_boundary_tag(mesh, pair_index, role, group.tag, None);
        }
        if let Some(group) = mesh.physical_groups.iter().find(|group| group.tag == tag) {
            return Err(error(ContactGroupResolutionErrorKind::WrongDimension {
                name: trimmed.to_string(),
                tag: Some(tag),
                dimension: group.dimension,
                expected: boundary_dim,
            }));
        }
        return resolve_boundary_tag(mesh, pair_index, role, tag, None);
    }
    Err(error(ContactGroupResolutionErrorKind::NotFound {
        name: trimmed.to_string(),
    }))
}
