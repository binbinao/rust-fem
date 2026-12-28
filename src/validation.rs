use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use crate::contact::{
    automatic_penalty_stiffness, min_master_characteristic_size, validate_penalty_stiffness,
};
use crate::element::element_for_cell;
use crate::error::FemError;
use crate::io::config::CaseConfig;
use crate::material::{
    ElasticityKind, LinearElastic, MaterialModel, is_valid_poisson_ratio, is_valid_youngs_modulus,
    poisson_upper_bound,
};
use crate::mesh::topology::{
    boundary_face_point, boundary_face_quadrature, boundary_line_length_2d,
};
use crate::mesh::{Cell, CellType, Mesh, PhysicalGroup};

/// Validation threshold for element Jacobian determinants.
pub const JACOBIAN_THRESHOLD: f64 = 1e-14;

/// Validation threshold for degenerate boundary edges/faces.
pub const BOUNDARY_DEGENERACY_THRESHOLD: f64 = 1e-14;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValidationCode {
    MaterialYoungsModulusInvalid,
    MaterialPoissonRatioInvalid,
    MaterialKindIncompatible,
    MaterialYieldStressInvalid,
    MaterialHardeningModulusInvalid,
    MaterialModelKindUnsupported,
    NonlinearConfigInvalid,
    NonlinearConfigNotApplicable,
    FractureConfigInvalid,
    FractureNotApplicable,
    FracturePlaneStressUnsupported,
    FractureInitialCrackGroupInvalid,
    ShellConfigInvalid,
    ShellNotApplicable,
    ShellMeshUnsupported,
    ShellLoadUnsupported,
    ContactConfigInvalid,
    ContactNotApplicable,
    ContactPairInvalid,
    ContactGroupInvalid,
    MeshInvalidDimension,
    MeshNoDomainCells,
    MeshInvalidConnectivity,
    MeshNegativeJacobian,
    MeshDuplicateDomain,
    MeshDegenerateBoundary,
    DirichletInvalidReference,
    DirichletGroupNotFound,
    DirichletGroupInvalidDimension,
    DirichletNodeOutOfBounds,
    DirichletComponentsEmpty,
    DirichletComponentOutOfBounds,
    DirichletValueNotFinite,
    DirichletConstraintConflict,
    SurfaceTractionGroupNotFound,
    SurfaceTractionGroupInvalidDimension,
    SurfaceTractionNotFinite,
    SurfaceTractionOutOfPlane,
    NodalForceNodeOutOfBounds,
    NodalForceNotFinite,
    NodalForceOutOfPlane,
    BodyForceNotFinite,
    BodyForceOutOfPlane,
}

impl ValidationCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MaterialYoungsModulusInvalid => "MATERIAL_YOUNGS_MODULUS_INVALID",
            Self::MaterialPoissonRatioInvalid => "MATERIAL_POISSON_RATIO_INVALID",
            Self::MaterialKindIncompatible => "MATERIAL_KIND_INCOMPATIBLE",
            Self::MaterialYieldStressInvalid => "MATERIAL_YIELD_STRESS_INVALID",
            Self::MaterialHardeningModulusInvalid => "MATERIAL_HARDENING_MODULUS_INVALID",
            Self::MaterialModelKindUnsupported => "MATERIAL_MODEL_KIND_UNSUPPORTED",
            Self::NonlinearConfigInvalid => "NONLINEAR_CONFIG_INVALID",
            Self::NonlinearConfigNotApplicable => "NONLINEAR_CONFIG_NOT_APPLICABLE",
            Self::FractureConfigInvalid => "FRACTURE_CONFIG_INVALID",
            Self::FractureNotApplicable => "FRACTURE_NOT_APPLICABLE",
            Self::FracturePlaneStressUnsupported => "FRACTURE_PLANE_STRESS_UNSUPPORTED",
            Self::FractureInitialCrackGroupInvalid => "FRACTURE_INITIAL_CRACK_GROUP_INVALID",
            Self::ShellConfigInvalid => "SHELL_CONFIG_INVALID",
            Self::ShellNotApplicable => "SHELL_NOT_APPLICABLE",
            Self::ShellMeshUnsupported => "SHELL_MESH_UNSUPPORTED",
            Self::ShellLoadUnsupported => "SHELL_LOAD_UNSUPPORTED",
            Self::ContactConfigInvalid => "CONTACT_CONFIG_INVALID",
            Self::ContactNotApplicable => "CONTACT_NOT_APPLICABLE",
            Self::ContactPairInvalid => "CONTACT_PAIR_INVALID",
            Self::ContactGroupInvalid => "CONTACT_GROUP_INVALID",
            Self::MeshInvalidDimension => "MESH_INVALID_DIMENSION",
            Self::MeshNoDomainCells => "MESH_NO_DOMAIN_CELLS",
            Self::MeshInvalidConnectivity => "MESH_INVALID_CONNECTIVITY",
            Self::MeshNegativeJacobian => "MESH_NEGATIVE_JACOBIAN",
            Self::MeshDuplicateDomain => "MESH_DUPLICATE_DOMAIN",
            Self::MeshDegenerateBoundary => "MESH_DEGENERATE_BOUNDARY",
            Self::DirichletInvalidReference => "DIRICHLET_INVALID_REFERENCE",
            Self::DirichletGroupNotFound => "DIRICHLET_GROUP_NOT_FOUND",
            Self::DirichletGroupInvalidDimension => "DIRICHLET_GROUP_INVALID_DIMENSION",
            Self::DirichletNodeOutOfBounds => "DIRICHLET_NODE_OUT_OF_BOUNDS",
            Self::DirichletComponentsEmpty => "DIRICHLET_COMPONENTS_EMPTY",
            Self::DirichletComponentOutOfBounds => "DIRICHLET_COMPONENT_OUT_OF_BOUNDS",
            Self::DirichletValueNotFinite => "DIRICHLET_VALUE_NOT_FINITE",
            Self::DirichletConstraintConflict => "DIRICHLET_CONSTRAINT_CONFLICT",
            Self::SurfaceTractionGroupNotFound => "SURFACE_TRACTION_GROUP_NOT_FOUND",
            Self::SurfaceTractionGroupInvalidDimension => {
                "SURFACE_TRACTION_GROUP_INVALID_DIMENSION"
            }
            Self::SurfaceTractionNotFinite => "SURFACE_TRACTION_NOT_FINITE",
            Self::SurfaceTractionOutOfPlane => "SURFACE_TRACTION_OUT_OF_PLANE",
            Self::NodalForceNodeOutOfBounds => "NODAL_FORCE_NODE_OUT_OF_BOUNDS",
            Self::NodalForceNotFinite => "NODAL_FORCE_NOT_FINITE",
            Self::NodalForceOutOfPlane => "NODAL_FORCE_OUT_OF_PLANE",
            Self::BodyForceNotFinite => "BODY_FORCE_NOT_FINITE",
            Self::BodyForceOutOfPlane => "BODY_FORCE_OUT_OF_PLANE",
        }
    }
}

impl fmt::Display for ValidationCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ValidationTarget {
    ConfigField(String),
    Mesh,
    Node {
        index: usize,
        component: Option<usize>,
    },
    Cell {
        cell_type: CellType,
        domain_index: Option<usize>,
        cell_id: usize,
        nodes: Vec<usize>,
    },
    PhysicalGroup {
        dimension: usize,
        tag: i32,
        name: Option<String>,
    },
    Dirichlet {
        index: usize,
        group: Option<String>,
        node: Option<usize>,
    },
    SurfaceTraction {
        index: usize,
        group: String,
    },
    NodalForce {
        index: usize,
        node: usize,
    },
    BodyForce,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ValidationDetail {
    Jacobian {
        det_j: f64,
        threshold: f64,
    },
    BoundaryLength {
        length: f64,
        threshold: f64,
    },
    BoundaryArea {
        area: f64,
        threshold: f64,
    },
    DuplicateDomain {
        original_domain_index: usize,
        original_cell_id: usize,
    },
    ConstraintConflict {
        existing_value: f64,
        new_value: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidationIssue {
    pub code: ValidationCode,
    pub severity: ValidationSeverity,
    pub message: String,
    pub target: ValidationTarget,
    pub detail: Option<ValidationDetail>,
}

fn issue(
    code: ValidationCode,
    message: impl Into<String>,
    target: ValidationTarget,
    detail: Option<ValidationDetail>,
) -> ValidationIssue {
    ValidationIssue {
        code,
        severity: ValidationSeverity::Error,
        message: message.into(),
        target,
        detail,
    }
}

fn validate_material(mesh_dim: usize, cfg: &CaseConfig, issues: &mut Vec<ValidationIssue>) {
    let material = &cfg.material;
    if material.model == MaterialModel::Unsupported {
        issues.push(issue(
            ValidationCode::MaterialModelKindUnsupported,
            "material.model is not supported".to_string(),
            ValidationTarget::ConfigField("material.model".into()),
            None,
        ));
    }
    if !is_valid_youngs_modulus(material.youngs_modulus) {
        issues.push(issue(
            ValidationCode::MaterialYoungsModulusInvalid,
            format!(
                "material.youngs_modulus must be finite and positive, got {}",
                material.youngs_modulus
            ),
            ValidationTarget::ConfigField("material.youngs_modulus".into()),
            None,
        ));
    }

    let nu = material.poisson_ratio;
    if !is_valid_poisson_ratio(nu, material.kind) {
        let upper = poisson_upper_bound(material.kind);
        issues.push(issue(
            ValidationCode::MaterialPoissonRatioInvalid,
            format!(
                "material.poisson_ratio must be in (-1, {upper}) for {:?}, got {nu}",
                material.kind
            ),
            ValidationTarget::ConfigField("material.poisson_ratio".into()),
            None,
        ));
    }

    if mesh_dim == 2 || mesh_dim == 3 {
        let kind_ok = match material.kind {
            // Shell mesh/material compatibility (2D surface mesh with Quad4
            // domain cells) is validated by the shell-specific rules.
            ElasticityKind::Shell => true,
            ElasticityKind::PlaneStress | ElasticityKind::PlaneStrain => mesh_dim == 2,
            ElasticityKind::ThreeDimensional => mesh_dim == 3,
        };
        if !kind_ok {
            issues.push(issue(
                ValidationCode::MaterialKindIncompatible,
                format!(
                    "material.kind {:?} is incompatible with mesh dimension {mesh_dim}",
                    material.kind
                ),
                ValidationTarget::ConfigField("material.kind".into()),
                None,
            ));
        }
    }

    if material.model.is_nonlinear() && material.kind == ElasticityKind::PlaneStress {
        issues.push(issue(
            ValidationCode::MaterialModelKindUnsupported,
            format!(
                "material.model {:?} does not support PlaneStress; use PlaneStrain or ThreeDimensional",
                material.model
            ),
            ValidationTarget::ConfigField("material.kind".into()),
            None,
        ));
    }

    if material.model == MaterialModel::J2Plasticity {
        match material.yield_stress {
            Some(value) if value.is_finite() && value > 0.0 => {}
            Some(value) => issues.push(issue(
                ValidationCode::MaterialYieldStressInvalid,
                format!("material.yield_stress must be finite and positive, got {value}"),
                ValidationTarget::ConfigField("material.yield_stress".into()),
                None,
            )),
            None => issues.push(issue(
                ValidationCode::MaterialYieldStressInvalid,
                "material.yield_stress is required for J2Plasticity".to_string(),
                ValidationTarget::ConfigField("material.yield_stress".into()),
                None,
            )),
        }
        match material.hardening_modulus {
            Some(value) if value.is_finite() && value >= 0.0 => {}
            Some(value) => issues.push(issue(
                ValidationCode::MaterialHardeningModulusInvalid,
                format!("material.hardening_modulus must be finite and non-negative, got {value}"),
                ValidationTarget::ConfigField("material.hardening_modulus".into()),
                None,
            )),
            None => issues.push(issue(
                ValidationCode::MaterialHardeningModulusInvalid,
                "material.hardening_modulus is required for J2Plasticity".to_string(),
                ValidationTarget::ConfigField("material.hardening_modulus".into()),
                None,
            )),
        }
    }
}

fn validate_nonlinear_config(cfg: &CaseConfig, issues: &mut Vec<ValidationIssue>) {
    let Some(nl) = cfg.nonlinear else {
        return;
    };
    if cfg.material.model.is_linear_elastic() && cfg.fracture.is_none() && cfg.contact.is_none() {
        issues.push(issue(
            ValidationCode::NonlinearConfigNotApplicable,
            "nonlinear configuration block is not applicable to LinearElastic material without contact".to_string(),
            ValidationTarget::ConfigField("nonlinear".into()),
            None,
        ));
    }
    for violation in nl.invariant_violations() {
        issues.push(issue(
            ValidationCode::NonlinearConfigInvalid,
            violation.message,
            ValidationTarget::ConfigField(format!("nonlinear.{}", violation.field)),
            None,
        ));
    }
}

pub(crate) fn resolve_fracture_group_nodes(
    mesh: &Mesh,
    name: &str,
) -> Result<BTreeSet<usize>, String> {
    if name.trim().is_empty() {
        return Err("group name must not be empty".to_string());
    }
    let mut node_set = BTreeSet::new();
    let named: Vec<&PhysicalGroup> = mesh
        .physical_groups
        .iter()
        .filter(|group| group.name.as_deref() == Some(name))
        .collect();
    if !named.is_empty() {
        let mut named = named;
        named.sort_by_key(|group| {
            (
                group.dimension != mesh.dim - 1,
                std::cmp::Reverse(group.dimension),
                group.tag,
            )
        });
        let group = named[0];
        if group.dimension >= mesh.dim {
            return Err(format!(
                "group '{name}' has dimension {} (must be < mesh.dim {})",
                group.dimension, mesh.dim
            ));
        }
        cell_group_nodes(mesh, group.dimension, group.tag, &mut node_set);
    } else if let Ok(tag) = name.trim().parse::<i32>() {
        cell_group_nodes(mesh, mesh.dim - 1, tag, &mut node_set);
        if node_set.is_empty() {
            cell_group_nodes(mesh, 0, tag, &mut node_set);
        }
        if node_set.is_empty() {
            return Err(format!(
                "numeric group tag {tag} has no boundary or point cells"
            ));
        }
    } else {
        return Err(format!("group '{name}' was not found"));
    }

    if let Some(&bad_node) = node_set.iter().find(|&&node| node >= mesh.nodes.len()) {
        return Err(format!(
            "group '{name}' references node {bad_node} out of bounds (n_nodes = {})",
            mesh.nodes.len()
        ));
    }
    if node_set.is_empty() {
        return Err(format!("group '{name}' has no cells/nodes"));
    }
    Ok(node_set)
}

fn validate_fracture(
    mesh: &Mesh,
    cfg: &CaseConfig,
    dim_valid: bool,
    issues: &mut Vec<ValidationIssue>,
) {
    let Some(fracture) = &cfg.fracture else {
        return;
    };

    if !cfg.material.model.is_linear_elastic() {
        issues.push(issue(
            ValidationCode::FractureNotApplicable,
            format!(
                "fracture configuration is not applicable to {:?} material; only LinearElastic supports PhaseFieldAT2",
                cfg.material.model
            ),
            ValidationTarget::ConfigField("fracture".into()),
            None,
        ));
    }
    if cfg.material.kind == ElasticityKind::PlaneStress {
        issues.push(issue(
            ValidationCode::FracturePlaneStressUnsupported,
            "fracture configuration does not support PlaneStress; use PlaneStrain or ThreeDimensional"
                .to_string(),
            ValidationTarget::ConfigField("material.kind".into()),
            None,
        ));
    }
    if !fracture.model.is_supported() {
        issues.push(issue(
            ValidationCode::FractureConfigInvalid,
            format!(
                "fracture.model must be \"PhaseFieldAT2\", got {:?}",
                fracture.model
            ),
            ValidationTarget::ConfigField("fracture.model".into()),
            None,
        ));
    }
    if !fracture.critical_energy_release_rate.is_finite()
        || fracture.critical_energy_release_rate <= 0.0
    {
        issues.push(issue(
            ValidationCode::FractureConfigInvalid,
            format!(
                "fracture.critical_energy_release_rate must be finite and positive, got {}",
                fracture.critical_energy_release_rate
            ),
            ValidationTarget::ConfigField("fracture.critical_energy_release_rate".into()),
            None,
        ));
    }
    if !fracture.length_scale.is_finite() || fracture.length_scale <= 0.0 {
        issues.push(issue(
            ValidationCode::FractureConfigInvalid,
            format!(
                "fracture.length_scale must be finite and positive, got {}",
                fracture.length_scale
            ),
            ValidationTarget::ConfigField("fracture.length_scale".into()),
            None,
        ));
    }
    if !fracture.residual_stiffness.is_finite()
        || fracture.residual_stiffness <= 0.0
        || fracture.residual_stiffness >= 1.0
    {
        issues.push(issue(
            ValidationCode::FractureConfigInvalid,
            format!(
                "fracture.residual_stiffness must satisfy 0 < k < 1, got {}",
                fracture.residual_stiffness
            ),
            ValidationTarget::ConfigField("fracture.residual_stiffness".into()),
            None,
        ));
    }
    if !fracture.damage_tolerance.is_finite() || fracture.damage_tolerance <= 0.0 {
        issues.push(issue(
            ValidationCode::FractureConfigInvalid,
            format!(
                "fracture.damage_tolerance must be finite and positive, got {}",
                fracture.damage_tolerance
            ),
            ValidationTarget::ConfigField("fracture.damage_tolerance".into()),
            None,
        ));
    }
    if dim_valid
        && let Some(name) = &fracture.initial_crack_group
        && let Err(reason) = resolve_fracture_group_nodes(mesh, name)
    {
        issues.push(issue(
            ValidationCode::FractureInitialCrackGroupInvalid,
            format!("fracture.initial_crack_group '{name}' is invalid: {reason}"),
            ValidationTarget::ConfigField("fracture.initial_crack_group".into()),
            None,
        ));
    }
}

fn cell_target(cell: &Cell, domain_index: Option<usize>) -> ValidationTarget {
    ValidationTarget::Cell {
        cell_type: cell.cell_type,
        domain_index,
        cell_id: cell.id,
        nodes: cell.nodes.clone(),
    }
}

fn validate_domain_cells(
    mesh: &Mesh,
    domain_cells: &[&Cell],
    shell: bool,
    issues: &mut Vec<ValidationIssue>,
) {
    let dummy_kind = if mesh.dim == 2 {
        ElasticityKind::PlaneStress
    } else {
        ElasticityKind::ThreeDimensional
    };
    let Ok(dummy_material) = LinearElastic::new(1.0, 0.0, dummy_kind) else {
        return;
    };
    let mut seen: HashMap<(CellType, Vec<usize>), (usize, usize)> = HashMap::new();

    for (domain_index, cell) in domain_cells.iter().enumerate() {
        let connectivity_valid = cell.nodes.len() == cell.cell_type.node_count()
            && cell.nodes.iter().all(|&node| node < mesh.nodes.len());
        let mut sorted_nodes = cell.nodes.clone();
        sorted_nodes.sort_unstable();
        let key = (cell.cell_type, sorted_nodes);
        if let Some(&(original_domain_index, original_cell_id)) = seen.get(&key) {
            issues.push(issue(
                ValidationCode::MeshDuplicateDomain,
                format!(
                    "domain cell {domain_index} (cell id {}, {:?}, nodes {:?}) duplicates domain cell {original_domain_index} (cell id {original_cell_id})",
                    cell.id, cell.cell_type, cell.nodes
                ),
                cell_target(cell, Some(domain_index)),
                Some(ValidationDetail::DuplicateDomain {
                    original_domain_index,
                    original_cell_id,
                }),
            ));
        } else {
            seen.insert(key, (domain_index, cell.id));
        }

        if !connectivity_valid {
            issues.push(issue(
                ValidationCode::MeshInvalidConnectivity,
                format!(
                    "domain cell {domain_index} (cell id {}, {:?}, nodes {:?}) has invalid connectivity (n_nodes = {})",
                    cell.id,
                    cell.cell_type,
                    cell.nodes,
                    mesh.nodes.len()
                ),
                cell_target(cell, Some(domain_index)),
                None,
            ));
            continue;
        }

        if shell {
            if cell.cell_type != CellType::Quad4 {
                issues.push(issue(
                    ValidationCode::ShellMeshUnsupported,
                    format!(
                        "shell domain cell {domain_index} (cell id {}, {:?}, nodes {:?}) is not supported; shell analyses require Quad4 domain cells",
                        cell.id, cell.cell_type, cell.nodes
                    ),
                    cell_target(cell, Some(domain_index)),
                    None,
                ));
            }
            // Planarity and shell Jacobian checks are owned by the shell
            // element kernel (which constructs local 3D frames), not the 2D
            // continuum element evaluator used below.
            continue;
        }

        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&node| mesh.nodes[node]).collect();
        let elem = match element_for_cell(cell.cell_type) {
            Ok(elem) => elem,
            Err(error) => {
                issues.push(issue(
                    ValidationCode::MeshInvalidConnectivity,
                    format!(
                        "domain cell {domain_index} (cell id {}, {:?}) is not supported: {error}",
                        cell.id, cell.cell_type
                    ),
                    cell_target(cell, Some(domain_index)),
                    None,
                ));
                continue;
            }
        };
        match elem.compute(&coords, &dummy_material) {
            Ok(_) => {}
            Err(FemError::NegativeJacobian { det_j, .. }) => {
                issues.push(issue(
                    ValidationCode::MeshNegativeJacobian,
                    format!(
                        "domain cell {domain_index} (cell id {}, {:?}, nodes {:?}): det_j = {det_j}, threshold = {:e}",
                        cell.id, cell.cell_type, cell.nodes, JACOBIAN_THRESHOLD
                    ),
                    cell_target(cell, Some(domain_index)),
                    Some(ValidationDetail::Jacobian {
                        det_j,
                        threshold: JACOBIAN_THRESHOLD,
                    }),
                ));
            }
            Err(error) => {
                issues.push(issue(
                    ValidationCode::MeshInvalidConnectivity,
                    format!(
                        "domain cell {domain_index} (cell id {}, {:?}) failed element evaluation: {error}",
                        cell.id, cell.cell_type
                    ),
                    cell_target(cell, Some(domain_index)),
                    None,
                ));
            }
        }
    }
}

enum DegenerateBoundary {
    Length(f64),
    Area(f64),
}

fn boundary_degeneracy(mesh: &Mesh, cell: &Cell) -> Option<DegenerateBoundary> {
    match (mesh.dim, cell.cell_type) {
        (2, CellType::Line2) => {
            let x0 = mesh.nodes[cell.nodes[0]];
            let x1 = mesh.nodes[cell.nodes[1]];
            let length = boundary_line_length_2d(x0, x1);
            if !length.is_finite() || length < BOUNDARY_DEGENERACY_THRESHOLD {
                Some(DegenerateBoundary::Length(length))
            } else {
                None
            }
        }
        (3, CellType::Tri3) | (3, CellType::Quad4) => {
            let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&node| mesh.nodes[node]).collect();
            for (xi, eta, weight) in boundary_face_quadrature(cell.cell_type) {
                let area_element =
                    boundary_face_point(cell.cell_type, &coords, xi, eta, weight).area_element;
                if !area_element.is_finite() || area_element <= BOUNDARY_DEGENERACY_THRESHOLD {
                    return Some(DegenerateBoundary::Area(area_element));
                }
            }
            None
        }
        _ => None,
    }
}

fn group_target(group: &PhysicalGroup) -> ValidationTarget {
    ValidationTarget::PhysicalGroup {
        dimension: group.dimension,
        tag: group.tag,
        name: group.name.clone(),
    }
}

fn cell_group_nodes(mesh: &Mesh, dimension: usize, tag: i32, nodes: &mut BTreeSet<usize>) {
    for cell in &mesh.cells {
        if cell.cell_type.dim() == dimension && cell.physical_tag == Some(tag) {
            nodes.extend(cell.nodes.iter().copied());
        }
    }
}

fn group_nodes_in_bounds(
    mesh: &Mesh,
    nodes: &BTreeSet<usize>,
    index: usize,
    name: &str,
    target: &ValidationTarget,
    issues: &mut Vec<ValidationIssue>,
) -> bool {
    if let Some(&bad_node) = nodes.iter().find(|&&node| node >= mesh.nodes.len()) {
        issues.push(issue(
            ValidationCode::DirichletNodeOutOfBounds,
            format!(
                "dirichlet[{index}] group '{name}' references node {bad_node} out of bounds (n_nodes = {})",
                mesh.nodes.len()
            ),
            target.clone(),
            None,
        ));
        false
    } else {
        true
    }
}

fn resolve_dirichlet_group_nodes(
    mesh: &Mesh,
    name: &str,
    index: usize,
    target: &ValidationTarget,
    issues: &mut Vec<ValidationIssue>,
) -> Option<BTreeSet<usize>> {
    let mut node_set = BTreeSet::new();
    let named: Vec<&PhysicalGroup> = mesh
        .physical_groups
        .iter()
        .filter(|group| group.name.as_deref() == Some(name))
        .collect();

    if !named.is_empty() {
        let mut named = named;
        named.sort_by_key(|group| {
            (
                group.dimension != mesh.dim - 1,
                std::cmp::Reverse(group.dimension),
                group.tag,
            )
        });
        let group = named[0];
        if group.dimension >= mesh.dim {
            issues.push(issue(
                ValidationCode::DirichletGroupInvalidDimension,
                format!(
                    "dirichlet[{index}] group '{name}' has dimension {} (must be < mesh.dim {})",
                    group.dimension, mesh.dim
                ),
                group_target(group),
                None,
            ));
            return None;
        }
        cell_group_nodes(mesh, group.dimension, group.tag, &mut node_set);
        if !group_nodes_in_bounds(mesh, &node_set, index, name, target, issues) {
            return None;
        }
        if node_set.is_empty() {
            issues.push(issue(
                ValidationCode::DirichletGroupNotFound,
                format!("dirichlet[{index}] group '{name}' has no cells/nodes"),
                target.clone(),
                None,
            ));
            return None;
        }
        return Some(node_set);
    }

    if let Ok(tag) = name.trim().parse::<i32>() {
        cell_group_nodes(mesh, mesh.dim - 1, tag, &mut node_set);
        if node_set.is_empty() {
            cell_group_nodes(mesh, 0, tag, &mut node_set);
        }
        if !node_set.is_empty() {
            if !group_nodes_in_bounds(mesh, &node_set, index, name, target, issues) {
                return None;
            }
            return Some(node_set);
        }
        if let Some(group) = mesh
            .physical_groups
            .iter()
            .find(|group| group.tag == tag && group.dimension >= mesh.dim)
        {
            issues.push(issue(
                ValidationCode::DirichletGroupInvalidDimension,
                format!(
                    "dirichlet[{index}] numeric group tag {tag} has dimension {} (must be < mesh.dim {})",
                    group.dimension, mesh.dim
                ),
                group_target(group),
                None,
            ));
            return None;
        }
    }

    issues.push(issue(
        ValidationCode::DirichletGroupNotFound,
        format!("dirichlet[{index}] group '{name}' was not found"),
        target.clone(),
        None,
    ));
    None
}

fn validate_dirichlet(
    mesh: &Mesh,
    cfg: &CaseConfig,
    is_shell: bool,
    issues: &mut Vec<ValidationIssue>,
) {
    let mut assignments: BTreeMap<(usize, usize), f64> = BTreeMap::new();

    for (index, spec) in cfg.dirichlet.iter().enumerate() {
        let target = ValidationTarget::Dirichlet {
            index,
            group: spec.group.clone(),
            node: spec.node,
        };
        let reference_valid = spec.group.is_some() != spec.node.is_some();
        if !reference_valid {
            issues.push(issue(
                ValidationCode::DirichletInvalidReference,
                format!("dirichlet[{index}] must specify exactly one of 'group' or 'node'"),
                target.clone(),
                None,
            ));
        }
        if spec.components.is_empty() {
            issues.push(issue(
                ValidationCode::DirichletComponentsEmpty,
                format!("dirichlet[{index}] 'components' must be non-empty"),
                target.clone(),
                None,
            ));
        }
        let component_limit = if is_shell { 6 } else { mesh.dim };
        let mut valid_components = BTreeSet::new();
        for &component in &spec.components {
            if component >= component_limit {
                let message = if is_shell {
                    format!(
                        "dirichlet[{index}] component {component} out of bounds for shell analysis; valid components are 0..5 (3 translations + 3 rotations)"
                    )
                } else {
                    format!(
                        "dirichlet[{index}] component {component} out of bounds for mesh.dim = {}",
                        mesh.dim
                    )
                };
                issues.push(issue(
                    ValidationCode::DirichletComponentOutOfBounds,
                    message,
                    target.clone(),
                    None,
                ));
            } else {
                valid_components.insert(component);
            }
        }
        let value = spec.value.unwrap_or(0.0);
        let value_valid = value.is_finite();
        if !value_valid {
            issues.push(issue(
                ValidationCode::DirichletValueNotFinite,
                format!("dirichlet[{index}] value must be finite, got {value}"),
                target.clone(),
                None,
            ));
        }
        if !reference_valid {
            continue;
        }

        let nodes = if let Some(node) = spec.node {
            if node >= mesh.nodes.len() {
                issues.push(issue(
                    ValidationCode::DirichletNodeOutOfBounds,
                    format!(
                        "dirichlet[{index}] node {node} out of bounds (n_nodes = {})",
                        mesh.nodes.len()
                    ),
                    target.clone(),
                    None,
                ));
                None
            } else {
                Some(BTreeSet::from([node]))
            }
        } else {
            let name = spec.group.as_deref().expect("validated one of group/node");
            resolve_dirichlet_group_nodes(mesh, name, index, &target, issues)
        };

        let Some(nodes) = nodes else { continue };
        if !value_valid {
            continue;
        }
        for node in nodes {
            for &component in &valid_components {
                match assignments.get(&(node, component)) {
                    Some(&previous) => {
                        let tolerance = 1e-12 * previous.abs().max(value.abs()).max(1.0);
                        if (previous - value).abs() > tolerance {
                            issues.push(issue(
                                ValidationCode::DirichletConstraintConflict,
                                format!(
                                    "dirichlet[{index}] conflicts at node {node} component {component}: {previous} vs {value}"
                                ),
                                ValidationTarget::Node {
                                    index: node,
                                    component: Some(component),
                                },
                                Some(ValidationDetail::ConstraintConflict {
                                    existing_value: previous,
                                    new_value: value,
                                }),
                            ));
                        }
                    }
                    None => {
                        assignments.insert((node, component), value);
                    }
                }
            }
        }
    }
}

fn resolve_surface_traction_group(
    mesh: &Mesh,
    name: &str,
    index: usize,
    target: &ValidationTarget,
    issues: &mut Vec<ValidationIssue>,
) -> Option<i32> {
    let boundary_dim = mesh.dim - 1;
    if let Some(group) = mesh
        .physical_groups
        .iter()
        .find(|group| group.dimension == boundary_dim && group.name.as_deref() == Some(name))
    {
        return Some(group.tag);
    }
    if let Some(group) = mesh
        .physical_groups
        .iter()
        .find(|group| group.name.as_deref() == Some(name))
    {
        issues.push(issue(
            ValidationCode::SurfaceTractionGroupInvalidDimension,
            format!(
                "surface_tractions[{index}] group '{name}' has dimension {} (must be boundary dimension {boundary_dim})",
                group.dimension
            ),
            group_target(group),
            None,
        ));
        return None;
    }
    if let Ok(tag) = name.trim().parse::<i32>() {
        if let Some(group) = mesh
            .physical_groups
            .iter()
            .find(|group| group.tag == tag && group.dimension == boundary_dim)
        {
            return Some(group.tag);
        }
        if let Some(group) = mesh
            .physical_groups
            .iter()
            .find(|group| group.tag == tag && group.dimension != boundary_dim)
        {
            issues.push(issue(
                ValidationCode::SurfaceTractionGroupInvalidDimension,
                format!(
                    "surface_tractions[{index}] numeric group tag {tag} has dimension {} (must be boundary dimension {boundary_dim})",
                    group.dimension
                ),
                group_target(group),
                None,
            ));
            return None;
        }
        return Some(tag);
    }
    issues.push(issue(
        ValidationCode::SurfaceTractionGroupNotFound,
        format!("surface_tractions[{index}] group '{name}' was not found"),
        target.clone(),
        None,
    ));
    None
}

fn validate_2d_out_of_plane(
    mesh_dim: usize,
    vector: [f64; 3],
    code: ValidationCode,
    target: ValidationTarget,
    label: &str,
    issues: &mut Vec<ValidationIssue>,
) {
    if mesh_dim == 2 && vector[2].is_finite() && vector[2] != 0.0 {
        issues.push(issue(
            code,
            format!(
                "{label} z component must be zero for 2D mesh, got {}",
                vector[2]
            ),
            target,
            None,
        ));
    }
}

fn validate_surface_tractions(
    mesh: &Mesh,
    cfg: &CaseConfig,
    is_shell: bool,
    issues: &mut Vec<ValidationIssue>,
) {
    if is_shell {
        for (index, spec) in cfg.surface_tractions.iter().enumerate() {
            issues.push(issue(
                ValidationCode::ShellLoadUnsupported,
                format!(
                    "surface_tractions[{index}] is not supported for shell analyses; use nodal_forces or shell.pressure"
                ),
                ValidationTarget::SurfaceTraction {
                    index,
                    group: spec.group.clone(),
                },
                None,
            ));
        }
        return;
    }
    for (index, spec) in cfg.surface_tractions.iter().enumerate() {
        let target = ValidationTarget::SurfaceTraction {
            index,
            group: spec.group.clone(),
        };
        if spec.traction.iter().any(|value| !value.is_finite()) {
            issues.push(issue(
                ValidationCode::SurfaceTractionNotFinite,
                format!("surface_tractions[{index}] traction components must be finite"),
                target.clone(),
                None,
            ));
        }
        validate_2d_out_of_plane(
            mesh.dim,
            spec.traction,
            ValidationCode::SurfaceTractionOutOfPlane,
            target.clone(),
            &format!("surface_tractions[{index}]"),
            issues,
        );

        let Some(tag) = resolve_surface_traction_group(mesh, &spec.group, index, &target, issues)
        else {
            continue;
        };
        match mesh.boundary_cells(tag) {
            Ok(boundary_cells) => {
                for cell in boundary_cells {
                    let cell_target = cell_target(cell, None);
                    let expected_nodes = cell.cell_type.node_count();
                    let connectivity_valid = cell.nodes.len() == expected_nodes
                        && cell.nodes.iter().all(|&node| node < mesh.nodes.len());
                    if !connectivity_valid {
                        issues.push(issue(
                            ValidationCode::MeshInvalidConnectivity,
                            format!(
                                "boundary cell {} ({:?}, nodes {:?}) referenced by surface_tractions[{index}] has invalid connectivity",
                                cell.id, cell.cell_type, cell.nodes
                            ),
                            cell_target,
                            None,
                        ));
                        continue;
                    }
                    match boundary_degeneracy(mesh, cell) {
                        Some(DegenerateBoundary::Length(length)) => {
                            issues.push(issue(
                                ValidationCode::MeshDegenerateBoundary,
                                format!(
                                    "surface_tractions[{index}] references degenerate Line2 boundary cell {} (nodes {:?}): length = {length}, threshold = {:e}",
                                    cell.id, cell.nodes, BOUNDARY_DEGENERACY_THRESHOLD
                                ),
                                cell_target,
                                Some(ValidationDetail::BoundaryLength {
                                    length,
                                    threshold: BOUNDARY_DEGENERACY_THRESHOLD,
                                }),
                            ));
                        }
                        Some(DegenerateBoundary::Area(area)) => {
                            issues.push(issue(
                                ValidationCode::MeshDegenerateBoundary,
                                format!(
                                    "surface_tractions[{index}] references degenerate {:?} boundary cell {} (nodes {:?}): area element = {area}, threshold = {:e}",
                                    cell.cell_type, cell.id, cell.nodes, BOUNDARY_DEGENERACY_THRESHOLD
                                ),
                                cell_target,
                                Some(ValidationDetail::BoundaryArea {
                                    area,
                                    threshold: BOUNDARY_DEGENERACY_THRESHOLD,
                                }),
                            ));
                        }
                        None => {}
                    }
                }
            }
            Err(error) => {
                let interior_group = mesh.physical_groups.iter().find(|group| {
                    group.tag == tag
                        && group.dimension != mesh.dim - 1
                        && group.dimension < mesh.dim
                });
                if let Some(group) = interior_group {
                    issues.push(issue(
                        ValidationCode::SurfaceTractionGroupInvalidDimension,
                        format!(
                            "surface_tractions[{index}] group '{}' resolves to non-boundary dimension {}",
                            spec.group, group.dimension
                        ),
                        group_target(group),
                        None,
                    ));
                } else {
                    issues.push(issue(
                        ValidationCode::SurfaceTractionGroupNotFound,
                        format!(
                            "surface_tractions[{index}] group '{}' cannot be resolved: {error}",
                            spec.group
                        ),
                        target.clone(),
                        None,
                    ));
                }
            }
        }
    }
}

fn validate_nodal_forces(
    mesh: &Mesh,
    cfg: &CaseConfig,
    is_shell: bool,
    issues: &mut Vec<ValidationIssue>,
) {
    for (index, spec) in cfg.nodal_forces.iter().enumerate() {
        let target = ValidationTarget::NodalForce {
            index,
            node: spec.node,
        };
        if spec.node >= mesh.nodes.len() {
            issues.push(issue(
                ValidationCode::NodalForceNodeOutOfBounds,
                format!(
                    "nodal_forces[{index}] node {} out of bounds (n_nodes = {})",
                    spec.node,
                    mesh.nodes.len()
                ),
                target.clone(),
                None,
            ));
        }
        if spec.force.iter().any(|value| !value.is_finite()) {
            issues.push(issue(
                ValidationCode::NodalForceNotFinite,
                format!("nodal_forces[{index}] force components must be finite"),
                target.clone(),
                None,
            ));
        }
        if !is_shell {
            validate_2d_out_of_plane(
                mesh.dim,
                spec.force,
                ValidationCode::NodalForceOutOfPlane,
                target.clone(),
                &format!("nodal_forces[{index}]"),
                issues,
            );
        }
    }
}

fn validate_body_force(
    mesh: &Mesh,
    cfg: &CaseConfig,
    is_shell: bool,
    issues: &mut Vec<ValidationIssue>,
) {
    let body_force = cfg.body_force;
    if body_force.iter().any(|value| !value.is_finite()) {
        issues.push(issue(
            ValidationCode::BodyForceNotFinite,
            "body_force components must be finite",
            ValidationTarget::BodyForce,
            None,
        ));
    }
    if is_shell {
        if body_force.iter().any(|&value| value != 0.0) {
            issues.push(issue(
                ValidationCode::ShellLoadUnsupported,
                format!(
                    "body_force is not supported for shell analyses, got {body_force:?}; use nodal_forces or shell.pressure"
                ),
                ValidationTarget::BodyForce,
                None,
            ));
        }
        return;
    }
    validate_2d_out_of_plane(
        mesh.dim,
        body_force,
        ValidationCode::BodyForceOutOfPlane,
        ValidationTarget::BodyForce,
        "body_force",
        issues,
    );
}

/// Validate only Boundary Conditions and Loads against a Mesh.
///
/// Reuses the same rules as [`validate`] without running material, element
/// Jacobian, duplicate-domain, or mesh-connectivity checks. An invalid mesh
/// dimension yields no BC/load issues (full validation reports the mesh
/// dimension error).
pub fn validate_bc_loads(mesh: &Mesh, cfg: &CaseConfig) -> Vec<ValidationIssue> {
    if mesh.dim != 2 && mesh.dim != 3 {
        return Vec::new();
    }
    let is_shell = cfg.material.kind == ElasticityKind::Shell;
    let mut issues = Vec::new();
    validate_dirichlet(mesh, cfg, is_shell, &mut issues);
    validate_surface_tractions(mesh, cfg, is_shell, &mut issues);
    validate_nodal_forces(mesh, cfg, is_shell, &mut issues);
    validate_body_force(mesh, cfg, is_shell, &mut issues);
    issues
}

fn resolve_contact_group_tag(
    mesh: &Mesh,
    pair_index: usize,
    role: &str,
    tag: i32,
    issues: &mut Vec<ValidationIssue>,
) -> Option<i32> {
    let target = ValidationTarget::ConfigField(format!("contact.pairs[{pair_index}].{role}"));
    match mesh.boundary_cells(tag) {
        Ok(_) => Some(tag),
        Err(error) => {
            issues.push(issue(
                ValidationCode::ContactGroupInvalid,
                format!(
                    "contact.pairs[{pair_index}].{role} group tag {tag} cannot be resolved as a non-empty boundary group: {error}"
                ),
                target,
                None,
            ));
            None
        }
    }
}

fn resolve_contact_group(
    mesh: &Mesh,
    pair_index: usize,
    role: &str,
    name: &str,
    issues: &mut Vec<ValidationIssue>,
) -> Option<i32> {
    let target = ValidationTarget::ConfigField(format!("contact.pairs[{pair_index}].{role}"));
    let trimmed = name.trim();
    if trimmed.is_empty() {
        issues.push(issue(
            ValidationCode::ContactPairInvalid,
            format!("contact.pairs[{pair_index}].{role} must not be empty"),
            target,
            None,
        ));
        return None;
    }
    let boundary_dim = mesh.dim - 1;
    if let Some(group) = mesh
        .physical_groups
        .iter()
        .find(|group| group.dimension == boundary_dim && group.name.as_deref() == Some(trimmed))
    {
        return resolve_contact_group_tag(mesh, pair_index, role, group.tag, issues);
    }
    if let Some(group) = mesh
        .physical_groups
        .iter()
        .find(|group| group.name.as_deref() == Some(trimmed))
    {
        issues.push(issue(
            ValidationCode::ContactGroupInvalid,
            format!(
                "contact.pairs[{pair_index}].{role} group '{trimmed}' has dimension {} (must be boundary dimension {boundary_dim})",
                group.dimension
            ),
            target,
            None,
        ));
        return None;
    }
    if let Ok(tag) = trimmed.parse::<i32>() {
        if let Some(group) = mesh
            .physical_groups
            .iter()
            .find(|group| group.tag == tag && group.dimension == boundary_dim)
        {
            return resolve_contact_group_tag(mesh, pair_index, role, group.tag, issues);
        }
        if let Some(group) = mesh.physical_groups.iter().find(|group| group.tag == tag) {
            issues.push(issue(
                ValidationCode::ContactGroupInvalid,
                format!(
                    "contact.pairs[{pair_index}].{role} numeric group tag {tag} has dimension {} (must be boundary dimension {boundary_dim})",
                    group.dimension
                ),
                target,
                None,
            ));
            return None;
        }
        return resolve_contact_group_tag(mesh, pair_index, role, tag, issues);
    }
    issues.push(issue(
        ValidationCode::ContactGroupInvalid,
        format!("contact.pairs[{pair_index}].{role} group '{trimmed}' was not found"),
        target,
        None,
    ));
    None
}

fn validate_contact_config(
    mesh: &Mesh,
    cfg: &CaseConfig,
    dim_valid: bool,
    issues: &mut Vec<ValidationIssue>,
) {
    let Some(contact) = &cfg.contact else {
        return;
    };
    // Shell contact rejection is owned by the Phase 4B shell contract
    // (`SHELL_NOT_APPLICABLE`); avoid emitting duplicate contact issues.
    if cfg.material.kind == ElasticityKind::Shell {
        return;
    }

    match cfg.material.model {
        MaterialModel::LinearElastic => {}
        MaterialModel::J2Plasticity => {
            if cfg.material.kind == ElasticityKind::PlaneStress {
                issues.push(issue(
                    ValidationCode::ContactNotApplicable,
                    "contact configuration does not support J2Plasticity with PlaneStress; use PlaneStrain or ThreeDimensional"
                        .to_string(),
                    ValidationTarget::ConfigField("contact".into()),
                    None,
                ));
            }
        }
        MaterialModel::NeoHookean => {
            issues.push(issue(
                ValidationCode::ContactNotApplicable,
                "contact configuration is not supported for NeoHookean materials; use LinearElastic or J2Plasticity"
                    .to_string(),
                ValidationTarget::ConfigField("contact".into()),
                None,
            ));
        }
        MaterialModel::Unsupported => {}
    }
    if cfg.fracture.is_some() {
        issues.push(issue(
            ValidationCode::ContactNotApplicable,
            "contact configuration is not applicable to phase-field fracture analyses".to_string(),
            ValidationTarget::ConfigField("contact".into()),
            None,
        ));
    }

    if contact.pairs.is_empty() {
        issues.push(issue(
            ValidationCode::ContactConfigInvalid,
            "contact.pairs must be non-empty".to_string(),
            ValidationTarget::ConfigField("contact.pairs".into()),
            None,
        ));
    }

    for (index, pair) in contact.pairs.iter().enumerate() {
        if let Some(penalty) = pair.penalty_stiffness
            && let Err(error) = validate_penalty_stiffness(penalty)
        {
            issues.push(issue(
                ValidationCode::ContactConfigInvalid,
                format!("contact.pairs[{index}].penalty_stiffness is invalid: {error}"),
                ValidationTarget::ConfigField(format!("contact.pairs[{index}].penalty_stiffness")),
                None,
            ));
        }

        let master_empty = pair.master.trim().is_empty();
        let slave_empty = pair.slave.trim().is_empty();
        if master_empty {
            issues.push(issue(
                ValidationCode::ContactPairInvalid,
                format!("contact.pairs[{index}].master must not be empty"),
                ValidationTarget::ConfigField(format!("contact.pairs[{index}].master")),
                None,
            ));
        }
        if slave_empty {
            issues.push(issue(
                ValidationCode::ContactPairInvalid,
                format!("contact.pairs[{index}].slave must not be empty"),
                ValidationTarget::ConfigField(format!("contact.pairs[{index}].slave")),
                None,
            ));
        }

        let master_tag = if master_empty || !dim_valid {
            None
        } else {
            resolve_contact_group(mesh, index, "master", &pair.master, issues)
        };
        let slave_tag = if slave_empty || !dim_valid {
            None
        } else {
            resolve_contact_group(mesh, index, "slave", &pair.slave, issues)
        };

        let (Some(master), Some(slave)) = (master_tag, slave_tag) else {
            continue;
        };
        if master == slave {
            issues.push(issue(
                ValidationCode::ContactPairInvalid,
                format!(
                    "contact.pairs[{index}] master and slave must be distinct boundary groups, both resolve to group tag {master}"
                ),
                ValidationTarget::ConfigField(format!("contact.pairs[{index}]")),
                None,
            ));
            continue;
        }
        if pair.penalty_stiffness.is_none() {
            match min_master_characteristic_size(mesh, master) {
                Ok(h_ref) => {
                    if let Err(error) = automatic_penalty_stiffness(
                        cfg.material.youngs_modulus,
                        cfg.material.youngs_modulus,
                        h_ref,
                    ) {
                        issues.push(issue(
                            ValidationCode::ContactConfigInvalid,
                            format!(
                                "contact.pairs[{index}] automatic penalty stiffness is invalid: {error}"
                            ),
                            ValidationTarget::ConfigField(format!(
                                "contact.pairs[{index}].penalty_stiffness"
                            )),
                            None,
                        ));
                    }
                }
                Err(error) => {
                    issues.push(issue(
                        ValidationCode::ContactGroupInvalid,
                        format!(
                            "contact.pairs[{index}].master group '{}' has invalid boundary geometry: {error}",
                            pair.master.trim()
                        ),
                        ValidationTarget::ConfigField(format!("contact.pairs[{index}].master")),
                        None,
                    ));
                }
            }
        }
    }
}

fn validate_shell_config(
    mesh: &Mesh,
    cfg: &CaseConfig,
    dim_valid: bool,
    domain_cells: &[&Cell],
    issues: &mut Vec<ValidationIssue>,
) {
    let shell_kind = cfg.material.kind == ElasticityKind::Shell;

    if let Some(shell) = &cfg.shell {
        if !shell_kind {
            issues.push(issue(
                ValidationCode::ShellNotApplicable,
                "shell configuration block requires material.kind = \"Shell\"".to_string(),
                ValidationTarget::ConfigField("shell".into()),
                None,
            ));
        }
        if !shell.thickness.is_finite() || shell.thickness <= 0.0 {
            issues.push(issue(
                ValidationCode::ShellConfigInvalid,
                format!(
                    "shell.thickness must be finite and positive, got {}",
                    shell.thickness
                ),
                ValidationTarget::ConfigField("shell.thickness".into()),
                None,
            ));
        }
        if !shell.pressure.is_finite() {
            issues.push(issue(
                ValidationCode::ShellConfigInvalid,
                format!("shell.pressure must be finite, got {}", shell.pressure),
                ValidationTarget::ConfigField("shell.pressure".into()),
                None,
            ));
        }
    } else if shell_kind {
        issues.push(issue(
            ValidationCode::ShellConfigInvalid,
            "material.kind = \"Shell\" requires a 'shell' configuration block with finite positive thickness"
                .to_string(),
            ValidationTarget::ConfigField("shell".into()),
            None,
        ));
    }

    if !shell_kind {
        return;
    }

    if cfg.material.model != MaterialModel::LinearElastic {
        issues.push(issue(
            ValidationCode::ShellNotApplicable,
            format!(
                "material.model {:?} is not supported for material.kind = \"Shell\"; only LinearElastic is supported",
                cfg.material.model
            ),
            ValidationTarget::ConfigField("material.model".into()),
            None,
        ));
    }
    if cfg.fracture.is_some() {
        issues.push(issue(
            ValidationCode::ShellNotApplicable,
            "fracture configuration is not supported on shell analyses".to_string(),
            ValidationTarget::ConfigField("fracture".into()),
            None,
        ));
    }
    if cfg.contact.is_some() {
        issues.push(issue(
            ValidationCode::ShellNotApplicable,
            "contact configuration is not supported on shell analyses".to_string(),
            ValidationTarget::ConfigField("contact".into()),
            None,
        ));
    }
    if dim_valid && mesh.dim != 2 {
        issues.push(issue(
            ValidationCode::ShellMeshUnsupported,
            format!(
                "shell analyses require a 2D surface mesh (mesh.dim = 2) with Quad4 domain cells and 3D reference coordinates, got mesh.dim = {}",
                mesh.dim
            ),
            ValidationTarget::Mesh,
            None,
        ));
    } else if mesh.dim == 2 && domain_cells.is_empty() {
        issues.push(issue(
            ValidationCode::ShellMeshUnsupported,
            "shell mesh has no Quad4 domain cells".to_string(),
            ValidationTarget::Mesh,
            None,
        ));
    }
}

/// Validate static mesh/config invariants and return every issue found.
///
/// An empty vector means the mesh and configuration pass all static checks.
/// This does not perform solving (e.g., free-DOF singularity/rigid-body checks
/// remain solver-time errors).
pub fn validate(mesh: &Mesh, cfg: &CaseConfig) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    let dim_valid = mesh.dim == 2 || mesh.dim == 3;
    let domain_cells = mesh.domain_cells();
    if !dim_valid {
        issues.push(issue(
            ValidationCode::MeshInvalidDimension,
            format!("mesh.dim must be 2 or 3, got {}", mesh.dim),
            ValidationTarget::Mesh,
            None,
        ));
    } else if domain_cells.is_empty() {
        issues.push(issue(
            ValidationCode::MeshNoDomainCells,
            format!("mesh has no domain cells of dimension {}", mesh.dim),
            ValidationTarget::Mesh,
            None,
        ));
    }

    validate_material(mesh.dim, cfg, &mut issues);
    validate_nonlinear_config(cfg, &mut issues);
    validate_fracture(mesh, cfg, dim_valid, &mut issues);
    validate_shell_config(mesh, cfg, dim_valid, &domain_cells, &mut issues);
    validate_contact_config(mesh, cfg, dim_valid, &mut issues);
    if dim_valid {
        let shell_domain = cfg.material.kind == ElasticityKind::Shell && mesh.dim == 2;
        validate_domain_cells(mesh, &domain_cells, shell_domain, &mut issues);
        issues.extend(validate_bc_loads(mesh, cfg));
    }
    issues
}
