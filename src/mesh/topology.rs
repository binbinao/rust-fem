//! Derived, read-only mesh topology index.
//!
//! [`MeshTopology`] derives adjacency and boundary geometry from a [`Mesh`]
//! without mutating its nodes, cells or physical groups. It provides:
//! - node -> cell and node -> domain-cell adjacency,
//! - canonical face/edge keys (sorted node sets) with owning domain cells,
//! - outward boundary normals computed from the owning domain cell,
//! - edge/face characteristic measures (length in 2D, area in 3D),
//! - boundary quadrature shared by traction integration and validation,
//! - deterministic duplicate-node groups.

use std::collections::{BTreeMap, HashMap};

use crate::error::FemError;

use super::{Cell, CellType, Mesh};

/// Absolute component tolerance used by [`MeshTopology::duplicate_nodes`].
pub const DUPLICATE_NODE_TOLERANCE: f64 = 1e-12;

/// Canonical node-set key for a mesh edge (2 nodes) or face (3/4 nodes).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FaceKey {
    nodes: Vec<usize>,
}

impl FaceKey {
    /// Build a canonical key by sorting the boundary cell's node indices.
    pub fn new(nodes: &[usize]) -> Self {
        let mut sorted = nodes.to_vec();
        sorted.sort_unstable();
        Self { nodes: sorted }
    }

    /// Sorted node indices shared by every cell incident on this face.
    pub fn nodes(&self) -> &[usize] {
        &self.nodes
    }
}

/// One unique edge/face derived from domain-cell boundaries.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshFace {
    /// Canonical sorted-node key used for adjacency lookup.
    pub key: FaceKey,
    /// Node indices in cyclic face order (from an owning domain cell); used for
    /// normal and quadrature geometry.
    pub nodes: Vec<usize>,
    /// `Line2` for 2D edges, `Tri3`/`Quad4` for 3D faces.
    pub cell_type: CellType,
    /// Indices into `Mesh::cells` of the domain cells sharing this face,
    /// deterministic ascending order. `len == 1` for boundary faces and `2`
    /// for conforming interior faces.
    pub owners: Vec<usize>,
}

/// Quadrature point on a boundary edge/face.
#[derive(Debug, Clone, PartialEq)]
pub struct BoundaryQuadraturePoint {
    /// Shape functions in boundary-cell node order.
    pub shape: Vec<f64>,
    /// Measure weight: length element in 2D, area element in 3D.
    pub measure_element: f64,
}

/// Read-only topology index derived from a [`Mesh`].
///
/// All cell references are indices into [`Mesh::cells`] and all node
/// references are 0-based indices into [`Mesh::nodes`]. The original mesh is
/// only borrowed and is never mutated.
#[derive(Debug, Clone)]
pub struct MeshTopology<'a> {
    mesh: &'a Mesh,
    node_cells: Vec<Vec<usize>>,
    node_domain_cells: Vec<Vec<usize>>,
    faces: Vec<MeshFace>,
    face_lookup: HashMap<FaceKey, usize>,
}

impl<'a> MeshTopology<'a> {
    /// Derive adjacency, face ownership and boundary geometry from `mesh`.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] when `mesh.dim` is not 2 or 3.
    /// - [`FemError::Mesh`] for cells with invalid connectivity (wrong node
    ///   count or out-of-bounds node indices) or unsupported domain cell types.
    pub fn new(mesh: &'a Mesh) -> Result<Self, FemError> {
        Self::build(mesh, true)
    }

    /// Derive topology for solver boundary integration.
    ///
    /// Domain cells keep strict connectivity validation, while non-domain
    /// cells with invalid connectivity (auxiliary point/line cells that a
    /// solver does not consume) are skipped instead of failing the analysis.
    /// Boundary geometry queries still validate the specific boundary cell
    /// they consume.
    pub(crate) fn for_analysis(mesh: &'a Mesh) -> Result<Self, FemError> {
        Self::build(mesh, false)
    }

    fn build(mesh: &'a Mesh, validate_all_cells: bool) -> Result<Self, FemError> {
        if mesh.dim != 2 && mesh.dim != 3 {
            return Err(FemError::Mesh(format!(
                "mesh topology requires a 2D or 3D mesh, got mesh.dim = {}",
                mesh.dim
            )));
        }

        let n_nodes = mesh.nodes.len();
        let mut node_cells = vec![Vec::new(); n_nodes];
        let mut node_domain_cells = vec![Vec::new(); n_nodes];
        let mut faces: Vec<MeshFace> = Vec::new();
        let mut face_lookup: HashMap<FaceKey, usize> = HashMap::new();

        for (cell_index, cell) in mesh.cells.iter().enumerate() {
            let is_domain = cell.cell_type.dim() == mesh.dim;
            let expected = cell.cell_type.node_count();
            let bad_node = cell.nodes.iter().find(|&&node| node >= n_nodes).copied();
            if is_domain || validate_all_cells {
                if cell.nodes.len() != expected {
                    return Err(FemError::Mesh(format!(
                        "cell {} ({:?}) expected {expected} nodes, got {}",
                        cell.id,
                        cell.cell_type,
                        cell.nodes.len()
                    )));
                }
                if let Some(bad) = bad_node {
                    return Err(FemError::Mesh(format!(
                        "cell {} ({:?}) references out-of-bounds node {bad} (n_nodes = {n_nodes})",
                        cell.id, cell.cell_type
                    )));
                }
            } else if cell.nodes.len() != expected || bad_node.is_some() {
                // Analysis boundary integration previously ignored malformed
                // auxiliary cells; keep tolerating them.
                continue;
            }

            for (local_index, &node) in cell.nodes.iter().enumerate() {
                // Keep adjacency deterministic and deduplicated if a cell
                // repeats a node index.
                if !cell.nodes[..local_index].contains(&node) {
                    node_cells[node].push(cell_index);
                    if is_domain {
                        node_domain_cells[node].push(cell_index);
                    }
                }
            }

            if !is_domain {
                continue;
            }
            let template = cell_faces(cell.cell_type).ok_or_else(|| {
                FemError::Mesh(format!(
                    "unsupported domain cell type {:?} in cell {}",
                    cell.cell_type, cell.id
                ))
            })?;
            for face_local in template {
                let face_nodes: Vec<usize> =
                    face_local.iter().map(|&local| cell.nodes[local]).collect();
                let key = FaceKey::new(&face_nodes);
                if let Some(&face_index) = face_lookup.get(&key) {
                    let face = &mut faces[face_index];
                    if !face.owners.contains(&cell_index) {
                        face.owners.push(cell_index);
                    }
                } else {
                    let face_type = match face_nodes.len() {
                        2 => CellType::Line2,
                        3 => CellType::Tri3,
                        4 => CellType::Quad4,
                        _ => unreachable!("domain cell face templates have 2-4 nodes"),
                    };
                    let face_index = faces.len();
                    faces.push(MeshFace {
                        key: key.clone(),
                        nodes: face_nodes,
                        cell_type: face_type,
                        owners: vec![cell_index],
                    });
                    face_lookup.insert(key, face_index);
                }
            }
        }

        Ok(Self {
            mesh,
            node_cells,
            node_domain_cells,
            faces,
            face_lookup,
        })
    }

    /// Mesh this topology was derived from.
    pub fn mesh(&self) -> &'a Mesh {
        self.mesh
    }

    /// Cell indices (into `Mesh::cells`) containing `node`, in mesh order.
    pub fn node_cells(&self, node: usize) -> Result<&[usize], FemError> {
        self.node_cells.get(node).map(Vec::as_slice).ok_or_else(|| {
            FemError::Mesh(format!(
                "node index {node} out of bounds (n_nodes = {})",
                self.mesh.nodes.len()
            ))
        })
    }

    /// Domain-cell indices (into `Mesh::cells`) containing `node`, in mesh order.
    pub fn node_domain_cells(&self, node: usize) -> Result<&[usize], FemError> {
        self.node_domain_cells
            .get(node)
            .map(Vec::as_slice)
            .ok_or_else(|| {
                FemError::Mesh(format!(
                    "node index {node} out of bounds (n_nodes = {})",
                    self.mesh.nodes.len()
                ))
            })
    }

    /// Unique edges/faces derived from domain cells in deterministic mesh order.
    pub fn faces(&self) -> &[MeshFace] {
        &self.faces
    }

    /// Look up a face by its canonical node-set key.
    pub fn face(&self, key: &FaceKey) -> Option<&MeshFace> {
        self.face_lookup
            .get(key)
            .map(|&face_index| &self.faces[face_index])
    }

    /// All owning domain-cell indices for a face (one on the boundary, two for
    /// a conforming interior face).
    ///
    /// # Errors
    /// - [`FemError::Mesh`] when no domain cell owns `key`.
    pub fn face_owners(&self, key: &FaceKey) -> Result<&[usize], FemError> {
        let face = self.face(key).ok_or_else(|| {
            FemError::Mesh(format!(
                "mesh face with nodes {:?} has no owning domain cell",
                key.nodes()
            ))
        })?;
        Ok(face.owners.as_slice())
    }

    /// Single owning domain cell for a face.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] when `key` has no owner (missing) or more than one
    ///   owner (ambiguous).
    pub fn face_owner(&self, key: &FaceKey) -> Result<usize, FemError> {
        let face = self.face(key).ok_or_else(|| {
            FemError::Mesh(format!(
                "mesh face with nodes {:?} has no owning domain cell",
                key.nodes()
            ))
        })?;
        single_face_owner(face)
    }

    /// Characteristic measure of a face: edge length in 2D or surface area in
    /// 3D, integrated with the shared boundary quadrature rule.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] for unknown faces, degenerate faces or unsupported
    ///   face cell types.
    pub fn face_size(&self, key: &FaceKey) -> Result<f64, FemError> {
        let points = self.face_quadrature(key)?;
        Ok(points.iter().map(|point| point.measure_element).sum())
    }

    /// Quadrature points for a face in its cyclic node order.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] for unknown faces, degenerate faces or unsupported
    ///   face cell types.
    pub fn face_quadrature(&self, key: &FaceKey) -> Result<Vec<BoundaryQuadraturePoint>, FemError> {
        let face = self.face(key).ok_or_else(|| {
            FemError::Mesh(format!(
                "mesh face with nodes {:?} has no owning domain cell",
                key.nodes()
            ))
        })?;
        let coords: Vec<[f64; 3]> = face.nodes.iter().map(|&n| self.mesh.nodes[n]).collect();
        match face.cell_type {
            CellType::Line2 => {
                let length = boundary_line_length_2d(coords[0], coords[1]);
                if !length.is_finite() || length < 1e-14 {
                    return Err(FemError::Mesh(format!(
                        "degenerate Line2 face with nodes {:?}: length = {length}",
                        key.nodes()
                    )));
                }
                let xi_gauss = 1.0 / 3.0_f64.sqrt();
                Ok([-xi_gauss, xi_gauss]
                    .into_iter()
                    .map(|xi| BoundaryQuadraturePoint {
                        shape: vec![0.5 * (1.0 - xi), 0.5 * (1.0 + xi)],
                        measure_element: (length / 2.0) * 1.0,
                    })
                    .collect())
            }
            CellType::Tri3 | CellType::Quad4 => {
                let mut points = Vec::new();
                for (xi, eta, weight) in boundary_face_quadrature(face.cell_type) {
                    let point = boundary_face_point(face.cell_type, &coords, xi, eta, weight);
                    if !point.area_element.is_finite() || point.area_element <= 1e-14 {
                        return Err(FemError::Mesh(format!(
                            "degenerate boundary face area element {} with nodes {:?}",
                            point.area_element,
                            key.nodes()
                        )));
                    }
                    points.push(BoundaryQuadraturePoint {
                        shape: point.shape,
                        measure_element: point.area_element,
                    });
                }
                Ok(points)
            }
            other => Err(FemError::Mesh(format!(
                "unsupported face cell type {other:?}"
            ))),
        }
    }

    /// Unit outward normal of a boundary face, oriented away from its single
    /// owning domain cell. In 2D the normal lies in the xy-plane with z = 0.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] for unknown faces, missing/ambiguous owners or
    ///   degenerate faces.
    pub fn face_outward_normal(&self, key: &FaceKey) -> Result<[f64; 3], FemError> {
        let face = self.face(key).ok_or_else(|| {
            FemError::Mesh(format!(
                "mesh face with nodes {:?} has no owning domain cell",
                key.nodes()
            ))
        })?;
        self.outward_normal_for_face(face)
    }

    /// Boundary cell indices (into `Mesh::cells`) of dimension `dim - 1` with
    /// `physical_tag == Some(tag)`, using the same physical-group resolution
    /// rules as [`Mesh::boundary_cells`].
    pub fn boundary_cell_indices(&self, tag: i32) -> Result<Vec<usize>, FemError> {
        self.mesh.boundary_cell_indices(tag)
    }

    /// Topology face corresponding to a boundary cell (index into
    /// `Mesh::cells`).
    ///
    /// # Errors
    /// - [`FemError::Mesh`] when `cell_index` is out of bounds, is not a
    ///   boundary-dimension cell, has invalid connectivity, or has no owning
    ///   domain cell.
    pub fn boundary_cell_face(&self, cell_index: usize) -> Result<&MeshFace, FemError> {
        let cell = self.cell(cell_index)?;
        let boundary_dim = self.mesh.dim.checked_sub(1).ok_or_else(|| {
            FemError::Mesh("cannot query boundary faces on a 0-dimensional mesh".into())
        })?;
        if cell.cell_type.dim() != boundary_dim {
            return Err(FemError::Mesh(format!(
                "cell {} ({:?}) is not a boundary cell (expected dimension {boundary_dim})",
                cell.id, cell.cell_type
            )));
        }
        if cell.nodes.len() != cell.cell_type.node_count()
            || cell.nodes.iter().any(|&node| node >= self.mesh.nodes.len())
        {
            return Err(FemError::Mesh(format!(
                "invalid boundary face connectivity: {:?}",
                cell.nodes
            )));
        }
        let key = FaceKey::new(&cell.nodes);
        self.face(&key).ok_or_else(|| {
            FemError::Mesh(format!(
                "boundary cell {} ({:?}, nodes {:?}) has no owning domain cell",
                cell.id, cell.cell_type, cell.nodes
            ))
        })
    }

    /// Single owning domain cell for a boundary cell (index into `Mesh::cells`).
    ///
    /// # Errors
    /// - [`FemError::Mesh`] when the boundary cell has a missing or ambiguous
    ///   owner, invalid connectivity or an unsupported boundary type.
    pub fn boundary_cell_owner(&self, cell_index: usize) -> Result<usize, FemError> {
        let face = self.boundary_cell_face(cell_index)?;
        single_face_owner(face)
    }

    /// Unit outward normal for a boundary cell, computed from its owning
    /// domain cell.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] when the boundary cell has a missing or ambiguous
    ///   owner or degenerate geometry.
    pub fn boundary_cell_outward_normal(&self, cell_index: usize) -> Result<[f64; 3], FemError> {
        let face = self.boundary_cell_face(cell_index)?;
        self.outward_normal_for_face(face)
    }

    /// Characteristic measure of a boundary cell (length in 2D, area in 3D)
    /// integrated over the shared boundary quadrature points.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] for invalid connectivity, degenerate boundary
    ///   geometry or unsupported boundary cell types.
    pub fn boundary_cell_size(&self, cell_index: usize) -> Result<f64, FemError> {
        let points = self.boundary_cell_quadrature(cell_index)?;
        Ok(points.iter().map(|point| point.measure_element).sum())
    }

    /// Quadrature points for a boundary cell (index into `Mesh::cells`).
    ///
    /// # Errors
    /// - [`FemError::Mesh`] for invalid connectivity, degenerate boundary
    ///   geometry or unsupported boundary cell types.
    pub fn boundary_cell_quadrature(
        &self,
        cell_index: usize,
    ) -> Result<Vec<BoundaryQuadraturePoint>, FemError> {
        let cell = self.cell(cell_index)?;
        let dim = self.mesh.dim;
        let nodes = &self.mesh.nodes;
        match (dim, cell.cell_type) {
            (2, CellType::Line2) => {
                if cell.nodes.len() != 2 || cell.nodes.iter().any(|&node| node >= nodes.len()) {
                    return Err(FemError::Mesh(format!(
                        "invalid boundary Line2 connectivity: {:?}",
                        cell.nodes
                    )));
                }
                let x0 = nodes[cell.nodes[0]];
                let x1 = nodes[cell.nodes[1]];
                let length = boundary_line_length_2d(x0, x1);
                if !length.is_finite() || length < 1e-14 {
                    return Err(FemError::Mesh(format!(
                        "degenerate Line2 boundary edge length {length} in cell {}",
                        cell.id
                    )));
                }
                let xi_gauss = 1.0 / 3.0_f64.sqrt();
                Ok([-xi_gauss, xi_gauss]
                    .into_iter()
                    .map(|xi| BoundaryQuadraturePoint {
                        shape: vec![0.5 * (1.0 - xi), 0.5 * (1.0 + xi)],
                        measure_element: (length / 2.0) * 1.0,
                    })
                    .collect())
            }
            (3, CellType::Tri3) | (3, CellType::Quad4) => {
                let expected = cell.cell_type.node_count();
                if cell.nodes.len() != expected
                    || cell.nodes.iter().any(|&node| node >= nodes.len())
                {
                    return Err(FemError::Mesh(format!(
                        "invalid boundary face connectivity: {:?}",
                        cell.nodes
                    )));
                }
                let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&node| nodes[node]).collect();
                let mut points = Vec::new();
                for (xi, eta, weight) in boundary_face_quadrature(cell.cell_type) {
                    let point = boundary_face_point(cell.cell_type, &coords, xi, eta, weight);
                    let d_a = point.area_element;
                    if !d_a.is_finite() || d_a <= 1e-14 {
                        return Err(FemError::Mesh(format!(
                            "degenerate boundary face area element {d_a} in cell {}",
                            cell.id
                        )));
                    }
                    points.push(BoundaryQuadraturePoint {
                        shape: point.shape,
                        measure_element: d_a,
                    });
                }
                Ok(points)
            }
            _ => Err(FemError::Mesh(format!(
                "unsupported boundary cell type {:?} for mesh dimension {dim}",
                cell.cell_type
            ))),
        }
    }

    /// Deterministic duplicate-node groups: nodes whose coordinates agree
    /// componentwise within [`DUPLICATE_NODE_TOLERANCE`].
    ///
    /// Each group is sorted ascending by node index, and groups are ordered by
    /// their smallest node index. Nodes without duplicates are omitted.
    pub fn duplicate_nodes(&self) -> Vec<Vec<usize>> {
        let nodes = &self.mesh.nodes;
        let n = nodes.len();
        if n < 2 {
            return Vec::new();
        }
        let mut parent: Vec<usize> = (0..n).collect();
        let mut buckets: HashMap<(i64, i64, i64), Vec<usize>> =
            HashMap::with_capacity(n.saturating_mul(2));
        for (node, coords) in nodes.iter().enumerate() {
            let (cx, cy, cz) = duplicate_cell(*coords);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let key = (
                            cx.saturating_add(dx),
                            cy.saturating_add(dy),
                            cz.saturating_add(dz),
                        );
                        let Some(candidates) = buckets.get(&key) else {
                            continue;
                        };
                        for &other in candidates {
                            let other_coords = nodes[other];
                            if (other_coords[0] - coords[0]).abs() <= DUPLICATE_NODE_TOLERANCE
                                && (other_coords[1] - coords[1]).abs() <= DUPLICATE_NODE_TOLERANCE
                                && (other_coords[2] - coords[2]).abs() <= DUPLICATE_NODE_TOLERANCE
                            {
                                union_min(&mut parent, node, other);
                            }
                        }
                    }
                }
            }
            buckets.entry((cx, cy, cz)).or_default().push(node);
        }

        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for node in 0..n {
            let root = find_root(&mut parent, node);
            groups.entry(root).or_default().push(node);
        }
        groups
            .into_values()
            .filter(|group| group.len() > 1)
            .collect()
    }

    fn cell(&self, cell_index: usize) -> Result<&'a Cell, FemError> {
        self.mesh.cells.get(cell_index).ok_or_else(|| {
            FemError::Mesh(format!(
                "cell index {cell_index} out of bounds (n_cells = {})",
                self.mesh.cells.len()
            ))
        })
    }

    fn outward_normal_for_face(&self, face: &MeshFace) -> Result<[f64; 3], FemError> {
        let owner_index = single_face_owner(face)?;
        let owner = self.cell(owner_index)?;
        let face_coords: Vec<[f64; 3]> = face.nodes.iter().map(|&n| self.mesh.nodes[n]).collect();

        let area_vector = match face.cell_type {
            CellType::Line2 => {
                let tangent = sub(face_coords[1], face_coords[0]);
                [tangent[1], -tangent[0], 0.0]
            }
            CellType::Tri3 => cross(
                sub(face_coords[1], face_coords[0]),
                sub(face_coords[2], face_coords[0]),
            ),
            CellType::Quad4 => {
                let fan = cross(
                    sub(face_coords[1], face_coords[0]),
                    sub(face_coords[2], face_coords[0]),
                );
                let second = cross(
                    sub(face_coords[2], face_coords[0]),
                    sub(face_coords[3], face_coords[0]),
                );
                [fan[0] + second[0], fan[1] + second[1], fan[2] + second[2]]
            }
            other => {
                return Err(FemError::Mesh(format!(
                    "unsupported face cell type {other:?} for outward normal"
                )));
            }
        };
        let norm = (area_vector[0] * area_vector[0]
            + area_vector[1] * area_vector[1]
            + area_vector[2] * area_vector[2])
            .sqrt();
        if !norm.is_finite() || norm <= 1e-14 {
            return Err(FemError::Mesh(format!(
                "degenerate face with nodes {:?} cannot provide an outward normal",
                face.key.nodes()
            )));
        }
        let mut normal = [
            area_vector[0] / norm,
            area_vector[1] / norm,
            area_vector[2] / norm,
        ];

        let owner_coords: Vec<[f64; 3]> = owner.nodes.iter().map(|&n| self.mesh.nodes[n]).collect();
        let owner_centroid = centroid(&owner_coords);
        let face_centroid = centroid(&face_coords);
        let outward = sub(face_centroid, owner_centroid);
        let dot = normal[0] * outward[0] + normal[1] * outward[1] + normal[2] * outward[2];
        if dot < 0.0 {
            normal = [-normal[0], -normal[1], -normal[2]];
        }
        Ok(normal)
    }
}

fn single_face_owner(face: &MeshFace) -> Result<usize, FemError> {
    match face.owners.as_slice() {
        [owner] => Ok(*owner),
        [] => Err(FemError::Mesh(format!(
            "mesh face with nodes {:?} has no owning domain cell",
            face.key.nodes()
        ))),
        owners => Err(FemError::Mesh(format!(
            "mesh face with nodes {:?} has {} owning domain cells; ownership is ambiguous",
            face.key.nodes(),
            owners.len()
        ))),
    }
}

/// Domain-cell faces in outward cyclic order for canonical positive-oriented
/// element node ordering.
fn cell_faces(cell_type: CellType) -> Option<&'static [&'static [usize]]> {
    match cell_type {
        CellType::Tri3 => Some(&[&[0, 1], &[1, 2], &[2, 0]]),
        CellType::Quad4 => Some(&[&[0, 1], &[1, 2], &[2, 3], &[3, 0]]),
        CellType::Tet4 => Some(&[&[0, 2, 1], &[0, 1, 3], &[0, 3, 2], &[1, 2, 3]]),
        CellType::Hex8 => Some(&[
            &[0, 3, 2, 1],
            &[4, 5, 6, 7],
            &[0, 1, 5, 4],
            &[1, 2, 6, 5],
            &[2, 3, 7, 6],
            &[3, 0, 4, 7],
        ]),
        CellType::Point | CellType::Line2 => None,
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn centroid(coords: &[[f64; 3]]) -> [f64; 3] {
    let mut c = [0.0_f64; 3];
    for p in coords {
        for k in 0..3 {
            c[k] += p[k];
        }
    }
    let inv = 1.0 / coords.len() as f64;
    [c[0] * inv, c[1] * inv, c[2] * inv]
}

fn duplicate_cell(coords: [f64; 3]) -> (i64, i64, i64) {
    let cell = |value: f64| (value / DUPLICATE_NODE_TOLERANCE).floor() as i64;
    (cell(coords[0]), cell(coords[1]), cell(coords[2]))
}

fn find_root(parent: &mut [usize], mut node: usize) -> usize {
    let mut root = node;
    while parent[root] != root {
        root = parent[root];
    }
    while parent[node] != root {
        let next = parent[node];
        parent[node] = root;
        node = next;
    }
    root
}

fn union_min(parent: &mut [usize], a: usize, b: usize) {
    let ra = find_root(parent, a);
    let rb = find_root(parent, b);
    if ra == rb {
        return;
    }
    if ra < rb {
        parent[rb] = ra;
    } else {
        parent[ra] = rb;
    }
}

// ---------------------------------------------------------------------------
// Shared boundary quadrature/geometry helpers
// ---------------------------------------------------------------------------

/// Shape functions and natural derivatives `[dN/dxi, dN/deta]` for 3D boundary faces.
fn face_shape_and_derivs(cell_type: CellType, xi: f64, eta: f64) -> (Vec<f64>, Vec<[f64; 2]>) {
    match cell_type {
        CellType::Tri3 => (
            vec![1.0 - xi - eta, xi, eta],
            vec![[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]],
        ),
        CellType::Quad4 => {
            let n = vec![
                0.25 * (1.0 - xi) * (1.0 - eta),
                0.25 * (1.0 + xi) * (1.0 - eta),
                0.25 * (1.0 + xi) * (1.0 + eta),
                0.25 * (1.0 - xi) * (1.0 + eta),
            ];
            let dn = vec![
                [-0.25 * (1.0 - eta), -0.25 * (1.0 - xi)],
                [0.25 * (1.0 - eta), -0.25 * (1.0 + xi)],
                [0.25 * (1.0 + eta), 0.25 * (1.0 + xi)],
                [-0.25 * (1.0 + eta), 0.25 * (1.0 - xi)],
            ];
            (n, dn)
        }
        _ => unreachable!("unsupported face cell type"),
    }
}

pub(crate) fn boundary_line_length_2d(x0: [f64; 3], x1: [f64; 3]) -> f64 {
    let dx = x1[0] - x0[0];
    let dy = x1[1] - x0[1];
    (dx * dx + dy * dy).sqrt()
}

pub(crate) fn boundary_face_quadrature(cell_type: CellType) -> Vec<(f64, f64, f64)> {
    let xi_g = 1.0 / 3.0_f64.sqrt();
    let sixth = 1.0 / 6.0;
    match cell_type {
        CellType::Tri3 => vec![
            (4.0 * sixth, sixth, sixth),
            (sixth, 4.0 * sixth, sixth),
            (sixth, sixth, sixth),
        ],
        CellType::Quad4 => vec![
            (-xi_g, -xi_g, 1.0),
            (xi_g, -xi_g, 1.0),
            (xi_g, xi_g, 1.0),
            (-xi_g, xi_g, 1.0),
        ],
        _ => Vec::new(),
    }
}

pub(crate) struct BoundaryFacePoint {
    pub shape: Vec<f64>,
    pub area_element: f64,
}

pub(crate) fn boundary_face_point(
    cell_type: CellType,
    coords: &[[f64; 3]],
    xi: f64,
    eta: f64,
    weight: f64,
) -> BoundaryFacePoint {
    let (shape, dn) = face_shape_and_derivs(cell_type, xi, eta);
    let mut j_s = [[0.0_f64; 2]; 3];
    for (a, dna) in dn.iter().enumerate() {
        for i in 0..3 {
            for j in 0..2 {
                j_s[i][j] += dna[j] * coords[a][i];
            }
        }
    }
    let g00 = j_s[0][0] * j_s[0][0] + j_s[1][0] * j_s[1][0] + j_s[2][0] * j_s[2][0];
    let g01 = j_s[0][0] * j_s[0][1] + j_s[1][0] * j_s[1][1] + j_s[2][0] * j_s[2][1];
    let g11 = j_s[0][1] * j_s[0][1] + j_s[1][1] * j_s[1][1] + j_s[2][1] * j_s[2][1];
    let area_element = (g00 * g11 - g01 * g01).max(0.0).sqrt() * weight;
    BoundaryFacePoint {
        shape,
        area_element,
    }
}
