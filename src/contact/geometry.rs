//! Reference-geometry contact surface extraction from [`MeshTopology`].
//!
//! Each explicit **Contact Pair** is extracted independently:
//! - master boundary cells (2D `Line2`, 3D `Tri3`/`Quad4`) become reference
//!   master facets with unit outward normals taken from their unique owning
//!   domain cell,
//! - slave boundary cells contribute the unique, ascending slave node set.
//!
//! The reference geometry is fixed for small-sliding contact; no updated
//! geometry search or auto-pairing is performed.

use std::collections::{BTreeSet, HashMap};

use crate::error::FemError;
use crate::mesh::topology::{FaceKey, MeshTopology};
use crate::mesh::{CellType, Mesh};

use super::broad_phase::Aabb;

/// One reference master contact facet (a 2D boundary edge or a 3D boundary
/// face) with owner-derived orientation and characteristic size.
#[derive(Debug, Clone, PartialEq)]
pub struct MasterFacet {
    /// Index into `Mesh::cells` of the boundary cell defining this facet.
    pub boundary_cell: usize,
    /// Node indices in cyclic owner-face order. Shape weights produced by the
    /// narrow phase follow this order.
    pub nodes: Vec<usize>,
    /// `Line2` in 2D, `Tri3` or `Quad4` in 3D.
    pub cell_type: CellType,
    /// Index into `Mesh::cells` of the single owning domain cell.
    pub owner_cell: usize,
    /// Unit outward normal in the reference configuration, oriented away from
    /// the owning domain cell.
    pub normal: [f64; 3],
    /// Characteristic size: edge length in 2D, `sqrt(face area)` in 3D.
    pub characteristic_size: f64,
    /// Reference axis-aligned bounding box of the facet nodes.
    pub aabb: Aabb,
}

/// Reference geometry for one explicit master/slave **Contact Pair**.
///
/// Pairs are fully independent: no automatic global pairing or self-contact is
/// derived from the mesh.
#[derive(Debug, Clone, PartialEq)]
pub struct ContactPairGeometry {
    /// Mesh topological dimension (2 or 3).
    pub dim: usize,
    /// Resolved master boundary physical-group tag.
    pub master_tag: i32,
    /// Resolved slave boundary physical-group tag.
    pub slave_tag: i32,
    /// Master facets in deterministic boundary-cell mesh order.
    pub master_facets: Vec<MasterFacet>,
    /// Unique slave boundary nodes in ascending node-index order.
    pub slave_nodes: Vec<usize>,
}

/// Extract reference contact geometry for one explicit master/slave pair.
///
/// Master facets carry unit outward normals and characteristic sizes derived
/// from [`MeshTopology`]; slave nodes are the unique sorted nodes of the slave
/// boundary cells.
///
/// # Errors
/// - [`FemError::Config`] when `master_tag == slave_tag` (self-contact is not
///   supported).
/// - [`FemError::Mesh`] when either boundary group cannot be resolved, contains
///   malformed/unsupported surface cells, has degenerate geometry or
///   non-finite coordinates, or when a master cell has a missing/ambiguous
///   owning domain cell.
pub fn extract_contact_pair_geometry(
    topology: &MeshTopology<'_>,
    master_tag: i32,
    slave_tag: i32,
) -> Result<ContactPairGeometry, FemError> {
    if master_tag == slave_tag {
        return Err(FemError::Config(format!(
            "contact master and slave groups must be distinct; both resolved to boundary group tag {master_tag}"
        )));
    }
    let mesh = topology.mesh();
    let master_facets = extract_master_facets(topology, mesh, master_tag)?;
    let slave_nodes = extract_slave_nodes(topology, mesh, slave_tag)?;
    Ok(ContactPairGeometry {
        dim: mesh.dim,
        master_tag,
        slave_tag,
        master_facets,
        slave_nodes,
    })
}

fn extract_master_facets(
    topology: &MeshTopology<'_>,
    mesh: &Mesh,
    master_tag: i32,
) -> Result<Vec<MasterFacet>, FemError> {
    let cell_indices = topology.boundary_cell_indices(master_tag)?;
    let mut facets = Vec::with_capacity(cell_indices.len());
    let mut seen_faces: HashMap<FaceKey, usize> = HashMap::with_capacity(cell_indices.len());
    for cell_index in cell_indices {
        let cell = &mesh.cells[cell_index];
        if !supported_boundary_surface(mesh.dim, cell.cell_type) {
            return Err(FemError::Mesh(format!(
                "unsupported contact master surface cell {} ({:?}, nodes {:?}) for mesh dimension {}",
                cell.id, cell.cell_type, cell.nodes, mesh.dim
            )));
        }
        let face = topology.boundary_cell_face(cell_index)?;
        let owner_cell = topology.boundary_cell_owner(cell_index)?;
        if let Some(&first_cell) = seen_faces.get(&face.key) {
            return Err(FemError::Mesh(format!(
                "duplicate contact master boundary cells {} and {} share face nodes {:?}",
                mesh.cells[first_cell].id,
                cell.id,
                face.key.nodes()
            )));
        }
        seen_faces.insert(face.key.clone(), cell_index);

        for &node in &face.nodes {
            let point = mesh.nodes[node];
            if !point.iter().all(|value| value.is_finite()) {
                return Err(FemError::Mesh(format!(
                    "contact master boundary cell {} references node {node} with non-finite coordinates {point:?}",
                    cell.id
                )));
            }
        }

        let normal = topology.boundary_cell_outward_normal(cell_index)?;
        let measure = topology.boundary_cell_size(cell_index)?;
        let characteristic_size = if mesh.dim == 2 {
            measure
        } else {
            measure.sqrt()
        };
        if !characteristic_size.is_finite() || characteristic_size <= 0.0 {
            return Err(FemError::Mesh(format!(
                "contact master boundary cell {} ({:?}, nodes {:?}) has invalid characteristic size {characteristic_size}",
                cell.id, cell.cell_type, cell.nodes
            )));
        }

        let coords: Vec<[f64; 3]> = face.nodes.iter().map(|&node| mesh.nodes[node]).collect();
        let aabb = Aabb::from_points(&coords)?;
        facets.push(MasterFacet {
            boundary_cell: cell_index,
            nodes: face.nodes.clone(),
            cell_type: face.cell_type,
            owner_cell,
            normal,
            characteristic_size,
            aabb,
        });
    }
    Ok(facets)
}

fn extract_slave_nodes(
    topology: &MeshTopology<'_>,
    mesh: &Mesh,
    slave_tag: i32,
) -> Result<Vec<usize>, FemError> {
    let cell_indices = topology.boundary_cell_indices(slave_tag)?;
    let mut slave_nodes = BTreeSet::new();
    for cell_index in cell_indices {
        let cell = &mesh.cells[cell_index];
        if !supported_boundary_surface(mesh.dim, cell.cell_type) {
            return Err(FemError::Mesh(format!(
                "unsupported contact slave surface cell {} ({:?}, nodes {:?}) for mesh dimension {}",
                cell.id, cell.cell_type, cell.nodes, mesh.dim
            )));
        }
        // Validate connectivity, owner existence and non-degenerate geometry
        // even though slave orientation is not used for the narrow phase.
        let _face = topology.boundary_cell_face(cell_index)?;
        let _owner = topology.boundary_cell_owner(cell_index)?;
        let _measure = topology.boundary_cell_size(cell_index)?;
        for &node in &cell.nodes {
            let point = mesh.nodes[node];
            if !point.iter().all(|value| value.is_finite()) {
                return Err(FemError::Mesh(format!(
                    "contact slave boundary cell {} references node {node} with non-finite coordinates {point:?}",
                    cell.id
                )));
            }
            slave_nodes.insert(node);
        }
    }
    Ok(slave_nodes.into_iter().collect())
}

fn supported_boundary_surface(dim: usize, cell_type: CellType) -> bool {
    match dim {
        2 => cell_type == CellType::Line2,
        3 => matches!(cell_type, CellType::Tri3 | CellType::Quad4),
        _ => false,
    }
}
