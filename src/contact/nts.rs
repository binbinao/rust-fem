//! Reference-geometry node-to-segment (NTS) projection and normal gap.
//!
//! ## Clamped closest-point convention
//!
//! Each candidate slave node `p` is projected onto its master facet in the
//! reference configuration using the facet's reference outward normal `n`:
//! - 2D `Line2`: segment parameter `t = clamp(((p - q0) · d) / (d · d), 0, 1)`.
//! - 3D `Tri3`: exact closest point on the closed triangle, with barycentric
//!   weights clamped to the triangle vertices/edges.
//! - 3D `Quad4`: exact closest point on the closed quadrilateral evaluated as
//!   the deterministic union of triangles `(0,1,2)` and `(0,2,3)` (ties favour
//!   `(0,1,2)`), converted to clamped bilinear `Quad4` shape weights.
//!
//! For points near or outside the facet boundary the closest point is clamped
//! to the closed facet (edge/vertex), and the signed normal gap is
//! `g = (p - q) · n`: `g > 0` is separation and `g < 0` is penetration.
//! The projection topology, normal and weights are fixed in the reference
//! configuration (small sliding).

use crate::error::FemError;
use crate::mesh::{CellType, Mesh};

use super::broad_phase::ContactCandidate;
use super::geometry::{ContactPairGeometry, MasterFacet};

/// Tolerance used to classify a clamped natural coordinate as lying on a facet
/// edge or vertex.
pub const PROJECTION_BOUNDARY_TOLERANCE: f64 = 1.0e-12;

/// Location of the closest point on the master facet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionLocation {
    /// Closest point lies strictly inside the facet.
    Interior,
    /// Closest point lies on a facet edge (or is clamped to that edge).
    Edge,
    /// Closest point lies on a facet vertex (or is clamped to that vertex).
    Vertex,
}

/// Result of projecting one slave node onto one master facet in reference
/// geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct NtsProjection {
    /// Slave node index (0-based dense mesh node).
    pub slave_node: usize,
    /// Master facet index into `ContactPairGeometry::master_facets`.
    pub master_facet: usize,
    /// Closest point on the closed master facet in reference coordinates.
    pub closest_point: [f64; 3],
    /// Master facet shape-function weights at `closest_point`, in
    /// `MasterFacet::nodes` order (linears for `Line2`/`Tri3`, bilinear for
    /// `Quad4`).
    pub master_weights: Vec<f64>,
    /// Unit reference outward normal of the master facet.
    pub normal: [f64; 3],
    /// Signed reference normal gap `(x_slave - closest_point) · normal`.
    /// Positive is separation; negative is penetration.
    pub gap: f64,
    /// Whether the closest point is interior, on an edge or on a vertex.
    pub location: ProjectionLocation,
}

impl NtsProjection {
    /// Non-negative penetration magnitude `max(0, -gap)`.
    pub fn penetration(&self) -> f64 {
        (-self.gap).max(0.0)
    }
}

/// Project one slave node onto one master facet in reference geometry.
///
/// # Errors
/// - [`FemError::Mesh`] for out-of-bounds candidate indices, invalid facet
///   connectivity/normal, degenerate facet geometry or non-finite coordinates.
pub fn project_candidate(
    mesh: &Mesh,
    pair: &ContactPairGeometry,
    candidate: ContactCandidate,
) -> Result<NtsProjection, FemError> {
    let facet = pair
        .master_facets
        .get(candidate.master_facet)
        .ok_or_else(|| {
            FemError::Mesh(format!(
                "contact candidate master facet {} out of bounds (n_facets = {})",
                candidate.master_facet,
                pair.master_facets.len()
            ))
        })?;
    let slave_point = *mesh.nodes.get(candidate.slave_node).ok_or_else(|| {
        FemError::Mesh(format!(
            "contact candidate slave node {} out of bounds (n_nodes = {})",
            candidate.slave_node,
            mesh.nodes.len()
        ))
    })?;
    if !slave_point.iter().all(|value| value.is_finite()) {
        return Err(FemError::Mesh(format!(
            "contact slave node {} has non-finite coordinates {slave_point:?}",
            candidate.slave_node
        )));
    }

    let expected_nodes = facet.cell_type.node_count();
    if facet.nodes.len() != expected_nodes {
        return Err(FemError::Mesh(format!(
            "contact master facet {} ({:?}, nodes {:?}) expected {expected_nodes} nodes, got {}",
            candidate.master_facet,
            facet.cell_type,
            facet.nodes,
            facet.nodes.len()
        )));
    }
    let mut coords = Vec::with_capacity(facet.nodes.len());
    for &node in &facet.nodes {
        let point = *mesh.nodes.get(node).ok_or_else(|| {
            FemError::Mesh(format!(
                "contact master facet {} references node {node} out of bounds (n_nodes = {})",
                candidate.master_facet,
                mesh.nodes.len()
            ))
        })?;
        if !point.iter().all(|value| value.is_finite()) {
            return Err(FemError::Mesh(format!(
                "contact master facet {} references node {node} with non-finite coordinates {point:?}",
                candidate.master_facet
            )));
        }
        coords.push(point);
    }

    let normal_norm = norm(facet.normal);
    if !normal_norm.is_finite() || normal_norm <= 1.0e-14 {
        return Err(FemError::Mesh(format!(
            "contact master facet {} ({:?}, nodes {:?}) has invalid outward normal {:?}",
            candidate.master_facet, facet.cell_type, facet.nodes, facet.normal
        )));
    }
    let normal = [
        facet.normal[0] / normal_norm,
        facet.normal[1] / normal_norm,
        facet.normal[2] / normal_norm,
    ];

    let raw = match facet.cell_type {
        CellType::Line2 => project_line2(facet, candidate.master_facet, &coords, slave_point)?,
        CellType::Tri3 => project_tri3(facet, candidate.master_facet, &coords, slave_point)?,
        CellType::Quad4 => {
            project_quad4(facet, candidate.master_facet, &coords, slave_point, normal)?
        }
        other => {
            return Err(FemError::Mesh(format!(
                "unsupported contact master facet cell type {other:?} on facet {}",
                candidate.master_facet
            )));
        }
    };
    let gap = dot(sub(slave_point, raw.closest_point), normal);
    if !gap.is_finite() {
        return Err(FemError::Mesh(format!(
            "contact master facet {} produced non-finite normal gap {gap}",
            candidate.master_facet
        )));
    }
    Ok(NtsProjection {
        slave_node: candidate.slave_node,
        master_facet: candidate.master_facet,
        closest_point: raw.closest_point,
        master_weights: raw.weights,
        normal,
        gap,
        location: raw.location,
    })
}

/// Project a deterministic list of broad-phase candidates in candidate order.
///
/// # Errors
/// - Propagates the structured errors of [`project_candidate`].
pub fn narrow_phase_projections(
    mesh: &Mesh,
    pair: &ContactPairGeometry,
    candidates: &[ContactCandidate],
) -> Result<Vec<NtsProjection>, FemError> {
    let mut projections = Vec::with_capacity(candidates.len());
    for &candidate in candidates {
        projections.push(project_candidate(mesh, pair, candidate)?);
    }
    Ok(projections)
}

struct RawProjection {
    closest_point: [f64; 3],
    weights: Vec<f64>,
    location: ProjectionLocation,
}

fn project_line2(
    facet: &MasterFacet,
    facet_index: usize,
    coords: &[[f64; 3]],
    point: [f64; 3],
) -> Result<RawProjection, FemError> {
    let a = coords[0];
    let b = coords[1];
    let direction = sub(b, a);
    let length_sq = dot(direction, direction);
    if !length_sq.is_finite() || length_sq <= 1.0e-28 {
        return Err(FemError::Mesh(format!(
            "degenerate contact master Line2 facet {facet_index} (nodes {:?})",
            facet.nodes
        )));
    }
    let parameter = (dot(sub(point, a), direction) / length_sq).clamp(0.0, 1.0);
    let closest_point = add(a, scale(direction, parameter));
    let weights = vec![1.0 - parameter, parameter];
    let location = if parameter <= PROJECTION_BOUNDARY_TOLERANCE
        || parameter >= 1.0 - PROJECTION_BOUNDARY_TOLERANCE
    {
        ProjectionLocation::Vertex
    } else {
        ProjectionLocation::Interior
    };
    Ok(RawProjection {
        closest_point,
        weights,
        location,
    })
}

fn project_tri3(
    facet: &MasterFacet,
    facet_index: usize,
    coords: &[[f64; 3]],
    point: [f64; 3],
) -> Result<RawProjection, FemError> {
    let (closest_point, barycentric) =
        closest_point_on_triangle(coords[0], coords[1], coords[2], point).ok_or_else(|| {
            FemError::Mesh(format!(
                "degenerate contact master Tri3 facet {facet_index} (nodes {:?})",
                facet.nodes
            ))
        })?;
    let boundary_weights = barycentric
        .iter()
        .filter(|&&weight| weight <= PROJECTION_BOUNDARY_TOLERANCE)
        .count();
    let location = match boundary_weights {
        0 => ProjectionLocation::Interior,
        1 => ProjectionLocation::Edge,
        _ => ProjectionLocation::Vertex,
    };
    Ok(RawProjection {
        closest_point,
        weights: barycentric.to_vec(),
        location,
    })
}

fn project_quad4(
    facet: &MasterFacet,
    facet_index: usize,
    coords: &[[f64; 3]],
    point: [f64; 3],
    normal: [f64; 3],
) -> Result<RawProjection, FemError> {
    let q0 = coords[0];
    let q1 = coords[1];
    let q2 = coords[2];
    let q3 = coords[3];
    let (first_point, first_bary) =
        closest_point_on_triangle(q0, q1, q2, point).ok_or_else(|| {
            FemError::Mesh(format!(
                "degenerate contact master Quad4 facet {facet_index} (nodes {:?})",
                facet.nodes
            ))
        })?;
    let (second_point, second_bary) =
        closest_point_on_triangle(q0, q2, q3, point).ok_or_else(|| {
            FemError::Mesh(format!(
                "degenerate contact master Quad4 facet {facet_index} (nodes {:?})",
                facet.nodes
            ))
        })?;
    let first_dist_sq = dist_sq(point, first_point);
    let second_dist_sq = dist_sq(point, second_point);
    let (closest_point, initial_xi, initial_eta) = if second_dist_sq < first_dist_sq {
        // Triangle (0, 2, 3) barycentric c0/c2/c3 -> affine natural guess.
        (
            second_point,
            2.0 * second_bary[1] - 1.0,
            2.0 * (second_bary[1] + second_bary[2]) - 1.0,
        )
    } else {
        // Triangle (0, 1, 2) barycentric b0/b1/b2 -> affine natural guess.
        (
            first_point,
            2.0 * (first_bary[1] + first_bary[2]) - 1.0,
            2.0 * first_bary[2] - 1.0,
        )
    };

    let (u, v) = quad_local_frame(normal, coords).ok_or_else(|| {
        FemError::Mesh(format!(
            "degenerate contact master Quad4 facet {facet_index} (nodes {:?})",
            facet.nodes
        ))
    })?;
    let mut local = [[0.0_f64; 2]; 4];
    for (index, coord) in coords.iter().enumerate() {
        let relative = sub(*coord, q0);
        local[index] = [dot(relative, u), dot(relative, v)];
    }
    let relative_target = sub(closest_point, q0);
    let target = [dot(relative_target, u), dot(relative_target, v)];

    let signs = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    let mut a = [0.0_f64; 2];
    let mut b = [0.0_f64; 2];
    let mut c = [0.0_f64; 2];
    let mut d = [0.0_f64; 2];
    for (index, &[sign_xi, sign_eta]) in signs.iter().enumerate() {
        for axis in 0..2 {
            let value = local[index][axis];
            a[axis] += 0.25 * value;
            b[axis] += 0.25 * sign_xi * value;
            c[axis] += 0.25 * sign_eta * value;
            d[axis] += 0.25 * sign_xi * sign_eta * value;
        }
    }

    let mut xi = initial_xi;
    let mut eta = initial_eta;
    let mut converged = false;
    for _ in 0..12 {
        let f0 = a[0] + b[0] * xi + c[0] * eta + d[0] * xi * eta - target[0];
        let f1 = a[1] + b[1] * xi + c[1] * eta + d[1] * xi * eta - target[1];
        if f0 * f0 + f1 * f1 <= 1.0e-20 {
            converged = true;
            break;
        }
        let j00 = b[0] + d[0] * eta;
        let j01 = c[0] + d[0] * xi;
        let j10 = b[1] + d[1] * eta;
        let j11 = c[1] + d[1] * xi;
        let det = j00 * j11 - j01 * j10;
        if !det.is_finite() || det.abs() <= 1.0e-14 {
            break;
        }
        let next_xi = xi + (-f0 * j11 + j01 * f1) / det;
        let next_eta = eta + (-j00 * f1 + f0 * j10) / det;
        if !next_xi.is_finite() || !next_eta.is_finite() {
            break;
        }
        xi = next_xi;
        eta = next_eta;
    }
    if !converged {
        let f0 = a[0] + b[0] * xi + c[0] * eta + d[0] * xi * eta - target[0];
        let f1 = a[1] + b[1] * xi + c[1] * eta + d[1] * xi * eta - target[1];
        if f0 * f0 + f1 * f1 > 1.0e-14 {
            xi = initial_xi;
            eta = initial_eta;
        }
    }
    let xi = xi.clamp(-1.0, 1.0);
    let eta = eta.clamp(-1.0, 1.0);
    let weights = vec![
        0.25 * (1.0 - xi) * (1.0 - eta),
        0.25 * (1.0 + xi) * (1.0 - eta),
        0.25 * (1.0 + xi) * (1.0 + eta),
        0.25 * (1.0 - xi) * (1.0 + eta),
    ];
    let xi_boundary =
        xi <= -1.0 + PROJECTION_BOUNDARY_TOLERANCE || xi >= 1.0 - PROJECTION_BOUNDARY_TOLERANCE;
    let eta_boundary =
        eta <= -1.0 + PROJECTION_BOUNDARY_TOLERANCE || eta >= 1.0 - PROJECTION_BOUNDARY_TOLERANCE;
    let location = match (xi_boundary, eta_boundary) {
        (false, false) => ProjectionLocation::Interior,
        (true, true) => ProjectionLocation::Vertex,
        _ => ProjectionLocation::Edge,
    };
    Ok(RawProjection {
        closest_point,
        weights,
        location,
    })
}

/// Exact closest point on a closed triangle using the Voronoi-region test from
/// Ericson, *Real-Time Collision Detection*. Returns the closest point and
/// clamped barycentric weights for `(a, b, c)`.
fn closest_point_on_triangle(
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    p: [f64; 3],
) -> Option<([f64; 3], [f64; 3])> {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let area_vector = cross(ab, ac);
    let area_norm_sq = dot(area_vector, area_vector);
    if !area_norm_sq.is_finite() || area_norm_sq <= 1.0e-28 {
        return None;
    }

    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return Some((a, [1.0, 0.0, 0.0]));
    }

    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return Some((b, [0.0, 1.0, 0.0]));
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return Some((add(a, scale(ab, v)), [1.0 - v, v, 0.0]));
    }

    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return Some((c, [0.0, 0.0, 1.0]));
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return Some((add(a, scale(ac, w)), [1.0 - w, 0.0, w]));
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return Some((add(b, scale(sub(c, b), w)), [0.0, 1.0 - w, w]));
    }

    let denom = va + vb + vc;
    if !denom.is_finite() || denom <= 0.0 {
        return None;
    }
    let inv = 1.0 / denom;
    let v = vb * inv;
    let w = vc * inv;
    let u = 1.0 - v - w;
    let closest = add(a, add(scale(ab, v), scale(ac, w)));
    Some((closest, [u, v, w]))
}

/// Orthonormal in-plane frame for a Quad4 facet from its reference outward
/// normal and cyclic node coordinates.
fn quad_local_frame(normal: [f64; 3], coords: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3])> {
    for coord in &coords[1..] {
        let edge = sub(*coord, coords[0]);
        let projected = sub(edge, scale(normal, dot(edge, normal)));
        let length = norm(projected);
        if length.is_finite() && length > 1.0e-14 {
            let u = scale(projected, 1.0 / length);
            let cross_uv = cross(normal, u);
            let v_length = norm(cross_uv);
            if v_length.is_finite() && v_length > 1.0e-14 {
                return Some((u, scale(cross_uv, 1.0 / v_length)));
            }
        }
    }
    None
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f64; 3], factor: f64) -> [f64; 3] {
    [a[0] * factor, a[1] * factor, a[2] * factor]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn dist_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub(a, b);
    dot(d, d)
}
