//! Deterministic reference-geometry AABB broad phase for contact pairs.
//!
//! Master facet AABBs are expanded by a documented reference search margin
//! proportional to each facet's characteristic size and queried with a
//! deterministic bounding-volume hierarchy (no external geometry dependency).
//! Candidate ordering is ascending `(slave_node, master_facet)`.

use crate::error::FemError;
use crate::mesh::Mesh;

use super::geometry::ContactPairGeometry;

/// Default reference search margin as a fraction of each master facet's
/// characteristic size (`length` in 2D, `sqrt(area)` in 3D).
///
/// The margin expands each master facet AABB by `CONTACT_SEARCH_MARGIN_FACTOR *
/// characteristic_size` so coincident, near-boundary and small-sliding slave
/// nodes are retained as candidates, while keeping corner capture local to a
/// facet. Callers may override the factor with
/// [`broad_phase_candidates_with_margin_factor`].
pub const CONTACT_SEARCH_MARGIN_FACTOR: f64 = 1.0e-3;

const BVH_LEAF_SIZE: usize = 4;

/// Axis-aligned bounding box in 3D reference coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    /// Bounding box of a non-empty finite point set.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] for an empty point set or non-finite coordinate.
    pub fn from_points(points: &[[f64; 3]]) -> Result<Self, FemError> {
        let Some(first) = points.first() else {
            return Err(FemError::Mesh(
                "cannot build contact AABB from an empty point set".into(),
            ));
        };
        let mut min = *first;
        let mut max = *first;
        for point in points {
            for axis in 0..3 {
                if !point[axis].is_finite() {
                    return Err(FemError::Mesh(format!(
                        "contact AABB point has non-finite coordinates {point:?}"
                    )));
                }
                if point[axis] < min[axis] {
                    min[axis] = point[axis];
                }
                if point[axis] > max[axis] {
                    max[axis] = point[axis];
                }
            }
        }
        Ok(Self { min, max })
    }

    /// Expand the box by a finite non-negative absolute margin.
    ///
    /// # Errors
    /// - [`FemError::Config`] for a negative/non-finite margin or bounds that
    ///   overflow to non-finite values.
    pub fn expanded(&self, margin: f64) -> Result<Self, FemError> {
        if !margin.is_finite() || margin < 0.0 {
            return Err(FemError::Config(format!(
                "contact broad-phase search margin must be finite and non-negative, got {margin}"
            )));
        }
        let min = [
            self.min[0] - margin,
            self.min[1] - margin,
            self.min[2] - margin,
        ];
        let max = [
            self.max[0] + margin,
            self.max[1] + margin,
            self.max[2] + margin,
        ];
        if !min.iter().chain(max.iter()).all(|value| value.is_finite()) {
            return Err(FemError::Config(format!(
                "contact broad-phase search margin {margin} overflows finite AABB bounds"
            )));
        }
        Ok(Self { min, max })
    }

    /// Inclusive point containment test.
    pub fn contains_point(&self, point: [f64; 3]) -> bool {
        (0..3).all(|axis| point[axis] >= self.min[axis] && point[axis] <= self.max[axis])
    }

    /// Inclusive AABB overlap test.
    pub fn overlaps(&self, other: &Self) -> bool {
        (0..3).all(|axis| self.min[axis] <= other.max[axis] && other.min[axis] <= self.max[axis])
    }

    fn union(&self, other: &Self) -> Self {
        Self {
            min: [
                self.min[0].min(other.min[0]),
                self.min[1].min(other.min[1]),
                self.min[2].min(other.min[2]),
            ],
            max: [
                self.max[0].max(other.max[0]),
                self.max[1].max(other.max[1]),
                self.max[2].max(other.max[2]),
            ],
        }
    }
}

/// One deterministic broad-phase candidate pair.
///
/// Candidates are ordered ascending by `(slave_node, master_facet)` and
/// deduplicated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContactCandidate {
    pub slave_node: usize,
    pub master_facet: usize,
}

/// Broad-phase candidates using the default reference search margin
/// [`CONTACT_SEARCH_MARGIN_FACTOR`].
///
/// # Errors
/// - [`FemError::Mesh`] for out-of-bounds slave nodes or non-finite coordinates.
/// - [`FemError::Config`] for invalid/overflowing expanded AABB bounds.
pub fn broad_phase_candidates(
    mesh: &Mesh,
    pair: &ContactPairGeometry,
) -> Result<Vec<ContactCandidate>, FemError> {
    broad_phase_candidates_with_margin_factor(mesh, pair, CONTACT_SEARCH_MARGIN_FACTOR)
}

/// Broad-phase candidates with an explicit search-margin factor applied to
/// each master facet's characteristic size.
///
/// The candidate set is every `(slave_node, master_facet)` whose reference
/// slave coordinate lies inside the master facet's reference AABB expanded by
/// `margin_factor * facet.characteristic_size`.
///
/// # Errors
/// - [`FemError::Config`] for a negative/non-finite margin factor or
///   overflowing expanded bounds.
/// - [`FemError::Mesh`] for out-of-bounds slave nodes or non-finite
///   coordinates.
pub fn broad_phase_candidates_with_margin_factor(
    mesh: &Mesh,
    pair: &ContactPairGeometry,
    margin_factor: f64,
) -> Result<Vec<ContactCandidate>, FemError> {
    if !margin_factor.is_finite() || margin_factor < 0.0 {
        return Err(FemError::Config(format!(
            "contact broad-phase margin factor must be finite and non-negative, got {margin_factor}"
        )));
    }
    if pair.master_facets.is_empty() || pair.slave_nodes.is_empty() {
        return Ok(Vec::new());
    }

    let mut expanded_boxes = Vec::with_capacity(pair.master_facets.len());
    for facet in &pair.master_facets {
        let margin = margin_factor * facet.characteristic_size;
        expanded_boxes.push(facet.aabb.expanded(margin)?);
    }
    let mut facet_indices: Vec<usize> = (0..pair.master_facets.len()).collect();
    let root_bounds = bounds_of(&facet_indices, &expanded_boxes);
    let tree = build_bvh(&mut facet_indices, &expanded_boxes, root_bounds);

    let mut candidates = Vec::new();
    let mut facets_for_slave = Vec::new();
    for &slave_node in &pair.slave_nodes {
        let point = *mesh.nodes.get(slave_node).ok_or_else(|| {
            FemError::Mesh(format!(
                "contact slave node {slave_node} out of bounds (n_nodes = {})",
                mesh.nodes.len()
            ))
        })?;
        if !point.iter().all(|value| value.is_finite()) {
            return Err(FemError::Mesh(format!(
                "contact slave node {slave_node} has non-finite coordinates {point:?}"
            )));
        }
        facets_for_slave.clear();
        tree.query(point, &expanded_boxes, &mut facets_for_slave);
        for &master_facet in &facets_for_slave {
            candidates.push(ContactCandidate {
                slave_node,
                master_facet,
            });
        }
    }
    candidates.sort_unstable();
    candidates.dedup();
    Ok(candidates)
}

struct BvhNode {
    bounds: Aabb,
    left: Option<Box<BvhNode>>,
    right: Option<Box<BvhNode>>,
    facets: Vec<usize>,
}

impl BvhNode {
    fn query(&self, point: [f64; 3], boxes: &[Aabb], out: &mut Vec<usize>) {
        if !self.bounds.contains_point(point) {
            return;
        }
        match (&self.left, &self.right) {
            (Some(left), Some(right)) => {
                left.query(point, boxes, out);
                right.query(point, boxes, out);
            }
            _ => {
                for &facet in &self.facets {
                    if boxes[facet].contains_point(point) {
                        out.push(facet);
                    }
                }
            }
        }
    }
}

fn bounds_of(indices: &[usize], boxes: &[Aabb]) -> Aabb {
    let mut bounds = boxes[indices[0]];
    for &index in &indices[1..] {
        bounds = bounds.union(&boxes[index]);
    }
    bounds
}

fn build_bvh(indices: &mut [usize], boxes: &[Aabb], bounds: Aabb) -> BvhNode {
    if indices.len() <= BVH_LEAF_SIZE {
        return BvhNode {
            bounds,
            left: None,
            right: None,
            facets: indices.to_vec(),
        };
    }
    let extents = [
        bounds.max[0] - bounds.min[0],
        bounds.max[1] - bounds.min[1],
        bounds.max[2] - bounds.min[2],
    ];
    let axis = if extents[0] >= extents[1] && extents[0] >= extents[2] {
        0
    } else if extents[1] >= extents[2] {
        1
    } else {
        2
    };
    indices.sort_unstable_by(|&left, &right| {
        let left_center = boxes[left].min[axis] + boxes[left].max[axis];
        let right_center = boxes[right].min[axis] + boxes[right].max[axis];
        left_center
            .total_cmp(&right_center)
            .then_with(|| left.cmp(&right))
    });
    let mid = indices.len() / 2;
    let (left_indices, right_indices) = indices.split_at_mut(mid);
    let left_bounds = bounds_of(left_indices, boxes);
    let right_bounds = bounds_of(right_indices, boxes);
    let left = build_bvh(left_indices, boxes, left_bounds);
    let right = build_bvh(right_indices, boxes, right_bounds);
    BvhNode {
        bounds,
        left: Some(Box::new(left)),
        right: Some(Box::new(right)),
        facets: Vec::new(),
    }
}
