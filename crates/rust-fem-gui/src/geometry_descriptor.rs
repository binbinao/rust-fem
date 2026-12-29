//! Read-only Geometry Descriptor labels derived from Mesh boundary group
//! geometry and the Mesh bounding box.
//!
//! A boundary group is classified as a bounding-box edge (2D, dim 1) or face
//! (3D, dim 2) when every node of the group's boundary cells lies within
//! `max(1e-9, 0.01 * bbox_diagonal)` of the bounding-box minimum or maximum on
//! one axis. Groups that do not satisfy this tolerance fall back to a neutral
//! descriptor carrying the group's node centroid. Raw Physical Group names,
//! Mesh data and `case.json` are never modified.

use rust_fem::mesh::{Mesh, PhysicalGroup};

use crate::ui::strings;

/// Fraction of the Mesh bounding-box diagonal used as the bbox-alignment
/// tolerance for Geometry Descriptor classification.
pub const BBOX_TOLERANCE_FRACTION: f64 = 0.01;
/// Absolute floor for the bbox-alignment tolerance on degenerate meshes.
pub const BBOX_TOLERANCE_FLOOR: f64 = 1e-9;

/// Axis-aligned Mesh bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshBounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl MeshBounds {
    pub fn diagonal(&self) -> f64 {
        let dx = self.max[0] - self.min[0];
        let dy = self.max[1] - self.min[1];
        let dz = self.max[2] - self.min[2];
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
}

pub fn mesh_bounds(mesh: &Mesh) -> Option<MeshBounds> {
    let first = *mesh.nodes.first()?;
    let mut bounds = MeshBounds {
        min: first,
        max: first,
    };
    for node in &mesh.nodes[1..] {
        for (axis, &coordinate) in node.iter().enumerate() {
            bounds.min[axis] = bounds.min[axis].min(coordinate);
            bounds.max[axis] = bounds.max[axis].max(coordinate);
        }
    }
    Some(bounds)
}

pub fn bbox_tolerance(mesh: &Mesh) -> f64 {
    mesh_bounds(mesh).map_or(BBOX_TOLERANCE_FLOOR, |bounds| {
        (BBOX_TOLERANCE_FRACTION * bounds.diagonal()).max(BBOX_TOLERANCE_FLOOR)
    })
}

/// Unique node indices and centroid for a group's matching cells.
struct GroupGeometry {
    centroid: [f64; 3],
    nodes: Vec<usize>,
}

fn group_geometry(mesh: &Mesh, group: &PhysicalGroup) -> Option<GroupGeometry> {
    let mut seen = vec![false; mesh.nodes.len()];
    let mut nodes = Vec::new();
    for cell in &mesh.cells {
        if cell.cell_type.dim() != group.dimension || cell.physical_tag != Some(group.tag) {
            continue;
        }
        for &node in &cell.nodes {
            if node >= mesh.nodes.len() || seen[node] {
                continue;
            }
            seen[node] = true;
            nodes.push(node);
        }
    }
    nodes.first()?;
    let mut sum = [0.0_f64; 3];
    for &node in &nodes {
        let point = mesh.nodes[node];
        for (axis, &coordinate) in point.iter().enumerate() {
            sum[axis] += coordinate;
        }
    }
    let count = nodes.len() as f64;
    Some(GroupGeometry {
        centroid: [sum[0] / count, sum[1] / count, sum[2] / count],
        nodes,
    })
}

fn format_trimmed(value: f64) -> String {
    let value = if value.abs() < 5e-4 { 0.0 } else { value };
    let text = format!("{value:.4}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".into()
    } else {
        trimmed.to_string()
    }
}

fn format_centroid(centroid: [f64; 3], dim: usize) -> String {
    if dim <= 2 {
        format!("x≈{:.3}, y≈{:.3}", centroid[0], centroid[1])
    } else {
        format!(
            "x≈{:.3}, y≈{:.3}, z≈{:.3}",
            centroid[0], centroid[1], centroid[2]
        )
    }
}

fn neutral_noun(mesh_dim: usize, group_dim: usize) -> &'static str {
    if group_dim == 0 {
        "边界点"
    } else if group_dim == 1 {
        "边界曲线"
    } else if group_dim == mesh_dim {
        "域区域"
    } else if group_dim == 2 {
        "边界曲面"
    } else {
        "几何组"
    }
}

/// Precomputed read-only display data for one Physical Group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupDescriptor {
    pub index: usize,
    pub dimension: usize,
    pub tag: i32,
    pub raw_name: Option<String>,
    pub descriptor: String,
    pub detail_label: String,
    pub display_label: String,
}

/// Build the read-only display data for one Physical Group.
pub fn group_descriptor(mesh: &Mesh, group_index: usize) -> Option<GroupDescriptor> {
    let group = mesh.physical_groups.get(group_index)?;
    let descriptor = geometry_descriptor(mesh, group_index);
    let raw_display = group.name.as_deref().unwrap_or(strings::GROUP_UNNAMED);
    let detail_label = format!("{raw_display} · {descriptor}");
    let display_label = format!(
        "{detail_label} (dim {}, tag {})",
        group.dimension, group.tag
    );
    Some(GroupDescriptor {
        index: group_index,
        dimension: group.dimension,
        tag: group.tag,
        raw_name: group.name.clone(),
        descriptor,
        detail_label,
        display_label,
    })
}

/// Return the cached descriptor when present, otherwise compute the same
/// descriptor for `group_index` from the Mesh.
pub fn descriptor_or_compute(
    mesh: &Mesh,
    cached: &[GroupDescriptor],
    group_index: usize,
) -> Option<GroupDescriptor> {
    cached
        .get(group_index)
        .cloned()
        .or_else(|| group_descriptor(mesh, group_index))
}

/// Compute descriptors for every Physical Group once, for caching beside a
/// read-only Mesh snapshot.
pub fn describe_mesh_groups(mesh: &Mesh) -> Vec<GroupDescriptor> {
    (0..mesh.physical_groups.len())
        .filter_map(|index| group_descriptor(mesh, index))
        .collect()
}

/// Read-only Geometry Descriptor for one Physical Group.
pub fn geometry_descriptor(mesh: &Mesh, group_index: usize) -> String {
    let Some(group) = mesh.physical_groups.get(group_index) else {
        return String::new();
    };
    let noun = neutral_noun(mesh.dim, group.dimension);
    let Some(geometry) = group_geometry(mesh, group) else {
        return format!("{noun} ({})", strings::GROUP_NO_GEOMETRY_CELLS);
    };
    let Some(bounds) = mesh_bounds(mesh) else {
        return format!(
            "{noun} (centroid {})",
            format_centroid(geometry.centroid, mesh.dim)
        );
    };
    let tolerance = (BBOX_TOLERANCE_FRACTION * bounds.diagonal()).max(BBOX_TOLERANCE_FLOOR);

    if group.dimension + 1 == mesh.dim
        && let Some(side) = classify_group_side(mesh, &bounds, tolerance, group, &geometry)
    {
        let axis = side.0;
        let value = if side.1 {
            bounds.max[axis]
        } else {
            bounds.min[axis]
        };
        let axis_name = ["x", "y", "z"][axis];
        return format!("{} ({axis_name}≈{})", side.2, format_trimmed(value));
    }

    format!(
        "{noun} (centroid {})",
        format_centroid(geometry.centroid, mesh.dim)
    )
}

fn classify_group_side(
    mesh: &Mesh,
    bounds: &MeshBounds,
    tolerance: f64,
    group: &PhysicalGroup,
    geometry: &GroupGeometry,
) -> Option<(usize, bool, &'static str)> {
    let axes: &[(usize, &str, &str)] = match mesh.dim {
        2 if group.dimension == 1 => &[
            (0, strings::SIDE_LEFT_EDGE, strings::SIDE_RIGHT_EDGE),
            (1, strings::SIDE_BOTTOM_EDGE, strings::SIDE_TOP_EDGE),
        ],
        3 if group.dimension == 2 => &[
            (0, strings::SIDE_LEFT_FACE, strings::SIDE_RIGHT_FACE),
            (1, strings::SIDE_FRONT_FACE, strings::SIDE_BACK_FACE),
            (2, strings::SIDE_BOTTOM_FACE, strings::SIDE_TOP_FACE),
        ],
        _ => return None,
    };
    for &(axis, min_label, max_label) in axes {
        if bounds.max[axis] - bounds.min[axis] <= tolerance {
            continue;
        }
        let all_near_min = geometry
            .nodes
            .iter()
            .all(|&node| (mesh.nodes[node][axis] - bounds.min[axis]).abs() <= tolerance);
        if all_near_min {
            return Some((axis, false, min_label));
        }
        let all_near_max = geometry
            .nodes
            .iter()
            .all(|&node| (mesh.nodes[node][axis] - bounds.max[axis]).abs() <= tolerance);
        if all_near_max {
            return Some((axis, true, max_label));
        }
    }
    None
}

/// Raw group name as displayed in UI: the canonical name, or `(unnamed)`.
pub fn group_raw_name(mesh: &Mesh, group_index: usize) -> String {
    mesh.physical_groups
        .get(group_index)
        .and_then(|group| group.name.clone())
        .unwrap_or_else(|| strings::GROUP_UNNAMED.into())
}

/// `{raw name} · {descriptor}` used by the Mesh Inspector summary.
pub fn group_detail_label(mesh: &Mesh, group_index: usize) -> String {
    match group_descriptor(mesh, group_index) {
        Some(info) => info.detail_label,
        None => format!("{} · ", group_raw_name(mesh, group_index)),
    }
}

/// `{raw name} · {descriptor} (dim D, tag T)` used by outline and selectors.
pub fn group_display_label(mesh: &Mesh, group_index: usize) -> String {
    group_descriptor(mesh, group_index)
        .map(|info| info.display_label)
        .unwrap_or_else(|| strings::GROUP_MISSING.into())
}

/// Case-insensitive Physical Group filter over raw name, descriptor,
/// dimension and tag.
///
/// Whitespace-separated terms are combined with logical AND. Supported forms:
/// plain substrings matched against the raw name and descriptor, `dim N` /
/// `dim:N` / `dimension:N`, `tag N` / `tag:N`, and bare integers matched
/// against dimension, tag or raw name.
pub fn matches_physical_group_filter(mesh: &Mesh, group_index: usize, query: &str) -> bool {
    let Some(group) = mesh.physical_groups.get(group_index) else {
        return false;
    };
    let descriptor = geometry_descriptor(mesh, group_index);
    matches_group_filter_parts(
        group.name.as_deref(),
        group.dimension,
        group.tag,
        &descriptor,
        query,
    )
}

/// Filter a group from precomputed display parts, avoiding a second descriptor
/// pass when the UI already built group rows.
pub fn matches_group_filter_parts(
    raw_name: Option<&str>,
    dimension: usize,
    tag: i32,
    descriptor: &str,
    query: &str,
) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let raw = raw_name.unwrap_or(strings::GROUP_UNNAMED).to_lowercase();
    let descriptor = descriptor.to_lowercase();
    let tokens = [
        raw.clone(),
        descriptor.clone(),
        format!("dim {dimension}"),
        format!("dim{dimension}"),
        format!("dimension {dimension}"),
        format!("tag {tag}"),
        format!("tag{tag}"),
        format!("(dim {dimension}, tag {tag})"),
    ];
    query
        .split_whitespace()
        .all(|term| match_filter_term(term, dimension, tag, &raw, &tokens))
}

fn match_filter_term(term: &str, dimension: usize, tag: i32, raw: &str, tokens: &[String]) -> bool {
    for prefix in ["dim:", "dim=", "dimension:", "dimension="] {
        if let Some(rest) = term.strip_prefix(prefix) {
            return rest.parse::<usize>().is_ok_and(|value| value == dimension);
        }
    }
    for prefix in ["tag:", "tag="] {
        if let Some(rest) = term.strip_prefix(prefix) {
            return rest.parse::<i32>().is_ok_and(|value| value == tag);
        }
    }
    if let Ok(number) = term.parse::<i64>() {
        return dimension as i64 == number || tag as i64 == number || raw.contains(term);
    }
    tokens.iter().any(|token| token.contains(term))
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use rust_fem::mesh::{Cell, CellType, PhysicalGroup, structured_hex, structured_quad};

    use super::*;

    fn group_index(mesh: &Mesh, name: &str) -> usize {
        mesh.physical_groups
            .iter()
            .position(|group| group.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("missing group {name}"))
    }

    #[test]
    fn two_d_bbox_edges_use_left_right_bottom_top_descriptors() {
        let mesh = structured_quad(2, 2, 2.0, 1.0, false);
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "left")),
            "左侧边 (x≈0)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "right")),
            "右侧边 (x≈2)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "bottom")),
            "底边 (y≈0)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "top")),
            "顶边 (y≈1)"
        );
    }

    #[test]
    fn three_d_bbox_faces_use_left_right_front_back_bottom_top_descriptors() {
        let mesh = structured_hex(1, 1, 1, 2.0, 3.0, 4.0, false);
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "left")),
            "左侧面 (x≈0)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "right")),
            "右侧面 (x≈2)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "front")),
            "前侧面 (y≈0)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "back")),
            "后侧面 (y≈3)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "bottom")),
            "底面 (z≈0)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, group_index(&mesh, "top")),
            "顶面 (z≈4)"
        );
    }

    #[test]
    fn bbox_tolerance_is_one_percent_diagonal_with_floor() {
        let mesh = structured_quad(1, 1, 3.0, 4.0, false);
        assert_relative_eq!(
            mesh_bounds(&mesh).unwrap().diagonal(),
            5.0,
            max_relative = 1e-12
        );
        assert_relative_eq!(bbox_tolerance(&mesh), 0.05, max_relative = 1e-12);
        let point_mesh = Mesh {
            dim: 2,
            nodes: vec![[1.0, 2.0, 0.0]],
            cells: Vec::new(),
            physical_groups: Vec::new(),
        };
        assert_relative_eq!(bbox_tolerance(&point_mesh), BBOX_TOLERANCE_FLOOR);
    }

    #[test]
    fn edge_within_tolerance_classifies_and_outside_falls_back_to_centroid() {
        // Unit square with a 1-node-wide edge offset inward from x = 0.
        let make_mesh = |offset: f64| Mesh {
            dim: 2,
            nodes: vec![
                [offset, 0.0, 0.0],
                [offset, 0.5, 0.0],
                [offset, 1.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
            ],
            cells: vec![
                Cell {
                    id: 1,
                    cell_type: CellType::Line2,
                    nodes: vec![0, 1],
                    physical_tag: Some(1),
                },
                Cell {
                    id: 2,
                    cell_type: CellType::Line2,
                    nodes: vec![1, 2],
                    physical_tag: Some(1),
                },
                Cell {
                    id: 3,
                    cell_type: CellType::Quad4,
                    nodes: vec![0, 5, 6, 2],
                    physical_tag: Some(10),
                },
                Cell {
                    id: 4,
                    cell_type: CellType::Line2,
                    nodes: vec![3, 4],
                    physical_tag: Some(2),
                },
            ],
            physical_groups: vec![
                PhysicalGroup {
                    dimension: 1,
                    tag: 1,
                    name: Some("near_left".into()),
                },
                PhysicalGroup {
                    dimension: 2,
                    tag: 10,
                    name: Some("domain".into()),
                },
            ],
        };

        // bbox diagonal is sqrt(2); 1% tolerance is ~0.01414.
        let within = make_mesh(0.01);
        assert_eq!(geometry_descriptor(&within, 0), "左侧边 (x≈0)");

        let outside = make_mesh(0.02);
        assert_eq!(
            geometry_descriptor(&outside, 0),
            "边界曲线 (centroid x≈0.020, y≈0.500)"
        );
    }

    #[test]
    fn diagonal_internal_edge_and_domain_group_fall_back_to_centroid() {
        let mesh = Mesh {
            dim: 2,
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            cells: vec![
                Cell {
                    id: 1,
                    cell_type: CellType::Line2,
                    nodes: vec![0, 2],
                    physical_tag: Some(1),
                },
                Cell {
                    id: 2,
                    cell_type: CellType::Quad4,
                    nodes: vec![0, 1, 2, 3],
                    physical_tag: Some(10),
                },
            ],
            physical_groups: vec![
                PhysicalGroup {
                    dimension: 1,
                    tag: 1,
                    name: Some("diagonal".into()),
                },
                PhysicalGroup {
                    dimension: 2,
                    tag: 10,
                    name: Some("domain".into()),
                },
                PhysicalGroup {
                    dimension: 0,
                    tag: 5,
                    name: None,
                },
            ],
        };
        assert_eq!(
            geometry_descriptor(&mesh, 0),
            "边界曲线 (centroid x≈0.500, y≈0.500)"
        );
        assert_eq!(
            geometry_descriptor(&mesh, 1),
            "域区域 (centroid x≈0.500, y≈0.500)"
        );
        assert_eq!(geometry_descriptor(&mesh, 2), "边界点 (无几何单元)");
    }

    #[test]
    fn three_d_internal_face_falls_back_to_centroid_with_xyz() {
        let mesh = Mesh {
            dim: 3,
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [1.0, 1.0, 0.0],
                [0.5, 0.5, 0.5],
            ],
            cells: vec![
                Cell {
                    id: 1,
                    cell_type: CellType::Tet4,
                    nodes: vec![0, 1, 2, 3],
                    physical_tag: Some(10),
                },
                Cell {
                    id: 2,
                    cell_type: CellType::Tri3,
                    nodes: vec![1, 2, 5],
                    physical_tag: Some(7),
                },
            ],
            physical_groups: vec![
                PhysicalGroup {
                    dimension: 2,
                    tag: 7,
                    name: Some("internal".into()),
                },
                PhysicalGroup {
                    dimension: 3,
                    tag: 10,
                    name: Some("domain".into()),
                },
            ],
        };
        assert_eq!(
            geometry_descriptor(&mesh, 0),
            "边界曲面 (centroid x≈0.500, y≈0.500, z≈0.167)"
        );
    }

    #[test]
    fn labels_keep_raw_name_and_mesh_is_not_modified() {
        let mesh = structured_quad(1, 1, 2.0, 1.0, false);
        let before = mesh.clone();
        let left = group_index(&mesh, "left");
        assert_eq!(group_raw_name(&mesh, left), "left");
        assert_eq!(group_detail_label(&mesh, left), "left · 左侧边 (x≈0)");
        assert_eq!(
            group_display_label(&mesh, left),
            "left · 左侧边 (x≈0) (dim 1, tag 4)"
        );
        let domain = group_index(&mesh, "domain");
        assert_eq!(
            group_display_label(&mesh, domain),
            "domain · 域区域 (centroid x≈1.000, y≈0.500) (dim 2, tag 10)"
        );
        assert_eq!(mesh, before);
    }

    #[test]
    fn filter_matches_raw_name_descriptor_dimension_and_tag() {
        let mesh = structured_quad(1, 1, 2.0, 1.0, false);
        // structured_quad groups: left dim 1 tag 4, domain dim 2 tag 10.
        let left = group_index(&mesh, "left");
        let domain = group_index(&mesh, "domain");
        assert!(matches_physical_group_filter(&mesh, left, ""));
        assert!(matches_physical_group_filter(&mesh, left, "lef"));
        assert!(matches_physical_group_filter(&mesh, left, "左侧边"));
        assert!(matches_physical_group_filter(&mesh, left, "x≈0"));
        assert!(matches_physical_group_filter(&mesh, left, "dim 1"));
        assert!(matches_physical_group_filter(&mesh, left, "dimension:1"));
        assert!(!matches_physical_group_filter(&mesh, domain, "dim 1"));
        assert!(matches_physical_group_filter(&mesh, domain, "dim:2"));
        assert!(matches_physical_group_filter(&mesh, left, "tag:4"));
        assert!(matches_physical_group_filter(&mesh, left, "tag 4"));
        assert!(!matches_physical_group_filter(&mesh, domain, "tag:4"));
        assert!(matches_physical_group_filter(&mesh, left, "4"));
        assert!(!matches_physical_group_filter(&mesh, domain, "4"));
        assert!(matches_physical_group_filter(&mesh, domain, "域区域"));
        assert!(matches_physical_group_filter(
            &mesh,
            left,
            "LEFT dim 1 tag 4"
        ));
        assert!(!matches_physical_group_filter(&mesh, left, "left dim 2"));
        assert!(!matches_physical_group_filter(&mesh, left, "不存在"));
    }
}
