//! Structured diagnostics conversion and tree-target mapping for Check/Solve.

use rust_fem::error::FemError;
use rust_fem::io::CaseConfig;
use rust_fem::mesh::Mesh;
use rust_fem::validation::{
    ValidationCode, ValidationDetail, ValidationIssue, ValidationSeverity, ValidationTarget,
};

use crate::app::{Diagnostic, DiagnosticPhase, DiagnosticSeverity, TreeSelection};
use crate::gmsh::GmshError;

/// Convert one core validation issue into a structured Validate diagnostic.
pub(crate) fn validation_diagnostic(issue: &ValidationIssue) -> Diagnostic {
    let severity = match issue.severity {
        ValidationSeverity::Error => DiagnosticSeverity::Error,
        ValidationSeverity::Warning => DiagnosticSeverity::Warning,
    };
    let message = match recovery_suggestion(issue.code) {
        Some(suggestion) => format!("{} — {suggestion}", issue.message),
        None => issue.message.clone(),
    };
    Diagnostic {
        severity,
        phase: DiagnosticPhase::Validate,
        code: Some(issue.code.as_str().to_string()),
        message,
        target: Some(issue.target.clone()),
        detail: issue.detail.clone(),
    }
}

fn recovery_suggestion(code: ValidationCode) -> Option<&'static str> {
    match code {
        ValidationCode::MeshInvalidDimension => {
            Some("Load or generate a 2D/3D Mesh before running analysis.")
        }
        ValidationCode::MeshNoDomainCells => {
            Some("Check the Mesh dimension or regenerate the Mesh.")
        }
        ValidationCode::MeshInvalidConnectivity => {
            Some("Regenerate or re-import the Mesh to repair cell connectivity.")
        }
        ValidationCode::MeshNegativeJacobian => {
            Some("Check geometry/units or regenerate the Mesh.")
        }
        ValidationCode::MeshDuplicateDomain => {
            Some("Remove duplicate domain cells or regenerate the Mesh.")
        }
        ValidationCode::MeshDegenerateBoundary => {
            Some("Check boundary geometry or regenerate the Mesh.")
        }
        ValidationCode::DirichletConstraintConflict => {
            Some("Make duplicate Dirichlet constraints agree.")
        }
        _ => None,
    }
}

/// Convert a solver failure into a structured Solve diagnostic.
pub(crate) fn solve_diagnostic(error: &FemError) -> Diagnostic {
    let (code, suggestion) = match error {
        FemError::Mesh(_) => ("SOLVE_MESH_ERROR", None),
        FemError::GmshParse(_) => ("SOLVE_GMSH_PARSE", None),
        FemError::InvalidMaterial(_) => (
            "SOLVE_INVALID_MATERIAL",
            Some("Fix Material parameters before solving."),
        ),
        FemError::NegativeJacobian { .. } => (
            "SOLVE_NEGATIVE_JACOBIAN",
            Some("Check geometry/units or regenerate the Mesh."),
        ),
        FemError::ConflictingConstraint { .. } => (
            "SOLVE_CONFLICTING_CONSTRAINT",
            Some("Make duplicate Dirichlet constraints agree."),
        ),
        FemError::MissingConstraint(_) => (
            "SOLVE_MISSING_CONSTRAINT",
            Some("Add sufficient Boundary Conditions to constrain rigid-body modes."),
        ),
        FemError::SolverFailed(_) => (
            "SOLVE_FAILED",
            Some("Check Material, units, Mesh quality, and supports."),
        ),
        FemError::NonlinearSolveFailed { .. } => (
            "SOLVE_NONLINEAR_FAILED",
            Some("Check nonlinear solver settings, loading path, and supports."),
        ),
        FemError::Config(_) => ("SOLVE_CONFIG_ERROR", None),
        FemError::Io(_) => ("SOLVE_IO_ERROR", None),
    };
    let message = match suggestion {
        Some(suggestion) => format!("{error} — {suggestion}"),
        None => error.to_string(),
    };
    Diagnostic {
        severity: DiagnosticSeverity::Error,
        phase: DiagnosticPhase::Solve,
        code: Some(code.to_string()),
        message,
        target: None,
        detail: None,
    }
}

/// Convert a Gmsh adapter error into a structured Gmsh diagnostic.
pub(crate) fn gmsh_error_diagnostic(
    prefix: &str,
    error: &GmshError,
    severity: DiagnosticSeverity,
) -> Diagnostic {
    let message = if prefix.is_empty() {
        error.to_string()
    } else {
        format!("{prefix}: {error}")
    };
    Diagnostic {
        severity,
        phase: DiagnosticPhase::Gmsh,
        code: Some(error.code().to_string()),
        message,
        target: None,
        detail: None,
    }
}

/// Map a validation issue target to the tree entity used for jump/tree markers.
pub(crate) fn target_selection(
    mesh: Option<&Mesh>,
    config: Option<&CaseConfig>,
    target: &ValidationTarget,
) -> Option<TreeSelection> {
    match target {
        ValidationTarget::ConfigField(field) if field.starts_with("material") => {
            Some(TreeSelection::Material)
        }
        ValidationTarget::ConfigField(field) if field == "body_force" => {
            Some(TreeSelection::BodyForce)
        }
        ValidationTarget::ConfigField(_)
        | ValidationTarget::Mesh
        | ValidationTarget::Cell { .. } => Some(TreeSelection::Mesh),
        ValidationTarget::Node { index, .. } => {
            if mesh.is_some_and(|mesh| *index < mesh.nodes.len()) {
                Some(TreeSelection::Node(*index))
            } else {
                Some(TreeSelection::Mesh)
            }
        }
        ValidationTarget::PhysicalGroup {
            dimension,
            tag,
            name,
        } => mesh
            .and_then(|mesh| {
                mesh.physical_groups.iter().position(|group| {
                    group.dimension == *dimension && group.tag == *tag && group.name == *name
                })
            })
            .map(TreeSelection::PhysicalGroup)
            .or(Some(TreeSelection::Mesh)),
        ValidationTarget::Dirichlet { index, .. } => {
            if config.is_some_and(|config| *index < config.dirichlet.len()) {
                Some(TreeSelection::Dirichlet(*index))
            } else {
                Some(TreeSelection::Mesh)
            }
        }
        ValidationTarget::SurfaceTraction { index, .. } => {
            if config.is_some_and(|config| *index < config.surface_tractions.len()) {
                Some(TreeSelection::SurfaceTraction(*index))
            } else {
                Some(TreeSelection::Mesh)
            }
        }
        ValidationTarget::NodalForce { index, .. } => {
            if config.is_some_and(|config| *index < config.nodal_forces.len()) {
                Some(TreeSelection::NodalForce(*index))
            } else {
                Some(TreeSelection::Mesh)
            }
        }
        ValidationTarget::BodyForce => Some(TreeSelection::BodyForce),
    }
}

/// Whether a validation target should mark the given tree selection.
pub(crate) fn target_matches_selection(
    mesh: Option<&Mesh>,
    config: Option<&CaseConfig>,
    target: &ValidationTarget,
    selection: TreeSelection,
) -> bool {
    match selection {
        TreeSelection::Mesh => match target {
            ValidationTarget::Mesh | ValidationTarget::Cell { .. } => true,
            ValidationTarget::ConfigField(field) => {
                field != "body_force" && !field.starts_with("material")
            }
            _ => false,
        },
        TreeSelection::Material => {
            matches!(target, ValidationTarget::ConfigField(field) if field.starts_with("material"))
        }
        TreeSelection::BodyForce => {
            matches!(target, ValidationTarget::BodyForce)
                || matches!(target, ValidationTarget::ConfigField(field) if field == "body_force")
        }
        TreeSelection::Dirichlet(index) => match target {
            ValidationTarget::Dirichlet {
                index: issue_index, ..
            } => *issue_index == index,
            ValidationTarget::PhysicalGroup { name, tag, .. } => config
                .and_then(|config| config.dirichlet.get(index))
                .and_then(|spec| spec.group.as_deref())
                .is_some_and(|reference| {
                    name.as_deref() == Some(reference)
                        || reference.trim().parse::<i32>().ok() == Some(*tag)
                }),
            _ => false,
        },
        TreeSelection::SurfaceTraction(index) => match target {
            ValidationTarget::SurfaceTraction {
                index: issue_index, ..
            } => *issue_index == index,
            ValidationTarget::PhysicalGroup { name, tag, .. } => config
                .and_then(|config| config.surface_tractions.get(index))
                .is_some_and(|spec| {
                    name.as_deref() == Some(spec.group.as_str())
                        || spec.group.trim().parse::<i32>().ok() == Some(*tag)
                }),
            _ => false,
        },
        TreeSelection::NodalForce(index) => {
            matches!(target, ValidationTarget::NodalForce { index: issue_index, .. } if *issue_index == index)
        }
        TreeSelection::PhysicalGroup(group_index) => match target {
            ValidationTarget::PhysicalGroup {
                dimension,
                tag,
                name,
            } => mesh
                .and_then(|mesh| mesh.physical_groups.get(group_index))
                .is_some_and(|group| {
                    group.dimension == *dimension && group.tag == *tag && group.name == *name
                }),
            _ => false,
        },
        TreeSelection::Node(node_index) => {
            matches!(target, ValidationTarget::Node { index, .. } if *index == node_index)
        }
        TreeSelection::Solve | TreeSelection::Results => false,
    }
}

/// Format a diagnostic row for the Diagnostics Drawer summary line.
pub(crate) fn format_diagnostic(diagnostic: &Diagnostic) -> String {
    let level = match diagnostic.severity {
        DiagnosticSeverity::Info => "INFO",
        DiagnosticSeverity::Warning => "WARN",
        DiagnosticSeverity::Error => "ERROR",
    };
    match (&diagnostic.phase, &diagnostic.code) {
        (DiagnosticPhase::General, _) => format!("[{level}] {}", diagnostic.message),
        (phase, Some(code)) => format!(
            "[{level}] {} {code}: {}",
            phase.as_str(),
            diagnostic.message
        ),
        (phase, None) => format!("[{level}] {}: {}", phase.as_str(), diagnostic.message),
    }
}

/// Collect the display fields for a ValidationDetail for optional UI hover text.
pub(crate) fn format_detail(detail: &ValidationDetail) -> String {
    match detail {
        ValidationDetail::Jacobian { det_j, threshold } => {
            format!("det_j = {det_j}, threshold = {threshold:e}")
        }
        ValidationDetail::BoundaryLength { length, threshold } => {
            format!("length = {length}, threshold = {threshold:e}")
        }
        ValidationDetail::BoundaryArea { area, threshold } => {
            format!("area = {area}, threshold = {threshold:e}")
        }
        ValidationDetail::DuplicateDomain {
            original_domain_index,
            original_cell_id,
        } => format!(
            "duplicate of domain index {original_domain_index} (cell id {original_cell_id})"
        ),
        ValidationDetail::ConstraintConflict {
            existing_value,
            new_value,
        } => format!("existing {existing_value} vs new {new_value}"),
    }
}
