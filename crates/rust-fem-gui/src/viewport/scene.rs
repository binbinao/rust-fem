//! Reference surface triangulation, CPU BVH picking, and GPU-ready scene data.
//!
//! The scene is rebuilt only when the Mesh is replaced. Picking uses a
//! `parry3d_f64::TriMesh` BVH built once from the undeformed surface triangles;
//! camera motion and selection changes never rebuild it.

use std::collections::BTreeMap;
use std::sync::Arc;

use parry3d_f64::math::Vector as ParryVector;
use parry3d_f64::query::Ray;
use parry3d_f64::shape::{CompositeShapeRef, TriMesh};
use rust_fem::mesh::{Cell, CellType, Mesh};

use super::camera::{Bounds, Camera};

pub(crate) const NODE_PICK_TOLERANCE_PX: f64 = 10.0;
pub(crate) const EDGE_PICK_TOLERANCE_PX: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SurfaceTriangle {
    pub nodes: [usize; 3],
    pub group_index: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BoundaryEdge {
    pub nodes: [usize; 2],
    pub group_index: Option<usize>,
}

/// Data shared with the wgpu upload callback. Node indices stay 1:1 with
/// `Mesh::nodes`, matching the reference positions buffer layout.
#[derive(Debug, Clone)]
pub(crate) struct RenderScene {
    pub positions: Vec<[f32; 3]>,
    pub triangle_indices: Vec<u32>,
    pub group_triangles: Vec<Vec<u32>>,
    pub group_lines: Vec<Vec<u32>>,
}

pub(crate) struct Scene {
    pub dim: usize,
    pub bounds: Bounds,
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<SurfaceTriangle>,
    pub boundary_edges: Vec<BoundaryEdge>,
    group_dimensions: Vec<usize>,
    pickable_nodes: Vec<usize>,
    trimesh: Option<TriMesh>,
    pub render: Arc<RenderScene>,
}

struct FaceRecord {
    count: usize,
    face: [usize; 3],
    physical_tag: Option<i32>,
}

impl Scene {
    pub fn from_mesh(mesh: &Mesh) -> Self {
        let vertices = mesh.nodes.clone();
        let vertex_count = vertices.len();
        let mut triangles = Vec::new();
        let mut boundary_edges = Vec::new();

        match mesh.dim {
            2 => {
                for cell in &mesh.cells {
                    if cell.cell_type.dim() != 2 {
                        continue;
                    }
                    let group = group_for_tag(mesh, 2, cell.physical_tag);
                    for nodes in triangulate_2d_cell(cell) {
                        push_triangle(&mut triangles, nodes, group, vertex_count);
                    }
                }
            }
            3 => {
                let has_domain_cells = mesh
                    .cells
                    .iter()
                    .any(|cell| cell.cell_type.dim() == mesh.dim);
                if has_domain_cells {
                    let boundary_tags = collect_boundary_tags(mesh, vertex_count);
                    derive_exterior_triangles(mesh, vertex_count, &boundary_tags, &mut triangles);
                }
                if triangles.is_empty() {
                    for cell in &mesh.cells {
                        if cell.cell_type.dim() != 2 {
                            continue;
                        }
                        let group = group_for_tag(mesh, 2, cell.physical_tag);
                        for nodes in triangulate_2d_cell(cell) {
                            push_triangle(&mut triangles, nodes, group, vertex_count);
                        }
                    }
                }
            }
            _ => {}
        }

        if mesh.dim == 2 {
            for cell in &mesh.cells {
                if cell.cell_type != CellType::Line2 || cell.nodes.len() != 2 {
                    continue;
                }
                let nodes = [cell.nodes[0], cell.nodes[1]];
                if nodes[0] == nodes[1]
                    || nodes.iter().any(|&node| node >= vertex_count)
                    || nodes.iter().any(|&node| u32::try_from(node).is_err())
                {
                    continue;
                }
                boundary_edges.push(BoundaryEdge {
                    nodes,
                    group_index: group_for_tag(mesh, 1, cell.physical_tag),
                });
            }
        }

        let pickable_nodes = collect_pickable_nodes(vertex_count, &triangles, &boundary_edges);

        let positions: Vec<[f32; 3]> = vertices
            .iter()
            .map(|point| [point[0] as f32, point[1] as f32, point[2] as f32])
            .collect();
        let group_count = mesh.physical_groups.len();
        let mut group_triangles = vec![Vec::new(); group_count];
        let mut group_lines = vec![Vec::new(); group_count];
        let mut triangle_indices = Vec::with_capacity(triangles.len() * 3);

        for triangle in &triangles {
            let Some(indices) = [
                u32::try_from(triangle.nodes[0]).ok(),
                u32::try_from(triangle.nodes[1]).ok(),
                u32::try_from(triangle.nodes[2]).ok(),
            ]
            .into_iter()
            .collect::<Option<Vec<u32>>>() else {
                continue;
            };
            triangle_indices.extend_from_slice(&indices);
            if let Some(group) = triangle.group_index
                && let Some(list) = group_triangles.get_mut(group)
            {
                list.extend_from_slice(&indices);
            }
        }

        for edge in &boundary_edges {
            if let Some(group) = edge.group_index
                && let Some(list) = group_lines.get_mut(group)
                && let (Ok(a), Ok(b)) = (u32::try_from(edge.nodes[0]), u32::try_from(edge.nodes[1]))
            {
                list.extend_from_slice(&[a, b]);
            }
        }

        if mesh.dim == 3 {
            for (group_index, triangle_list) in group_triangles.iter().enumerate() {
                if triangle_list.is_empty() {
                    continue;
                }
                let mut edge_counts: BTreeMap<(u32, u32), usize> = BTreeMap::new();
                for triangle in triangle_list.as_chunks::<3>().0 {
                    for (a, b) in [
                        (triangle[0], triangle[1]),
                        (triangle[1], triangle[2]),
                        (triangle[2], triangle[0]),
                    ] {
                        let key = if a <= b { (a, b) } else { (b, a) };
                        *edge_counts.entry(key).or_insert(0) += 1;
                    }
                }
                if let Some(lines) = group_lines.get_mut(group_index) {
                    for ((a, b), count) in edge_counts {
                        if count == 1 {
                            lines.extend_from_slice(&[a, b]);
                        }
                    }
                }
            }
        }

        let trimesh = build_trimesh(&vertices, &triangles);
        let bounds = Bounds::from_nodes(&vertices).unwrap_or(Bounds {
            min: [0.0; 3],
            max: [0.0; 3],
        });

        Self {
            dim: mesh.dim,
            bounds,
            vertices,
            triangles,
            boundary_edges,
            group_dimensions: mesh
                .physical_groups
                .iter()
                .map(|group| group.dimension)
                .collect(),
            pickable_nodes,
            trimesh,
            render: Arc::new(RenderScene {
                positions,
                triangle_indices,
                group_triangles,
                group_lines,
            }),
        }
    }

    pub fn pick_node(
        &self,
        camera: &Camera,
        screen: [f64; 2],
        viewport_size: [f64; 2],
        tolerance_px: f64,
    ) -> Option<usize> {
        if viewport_size[0] <= 0.0 || viewport_size[1] <= 0.0 {
            return None;
        }
        let tolerance_sq = tolerance_px * tolerance_px;
        let basis = camera.basis();
        let mut best: Option<(f64, usize)> = None;
        for &index in &self.pickable_nodes {
            let Some(&point) = self.vertices.get(index) else {
                continue;
            };
            let Some(projected) = camera.project_with_basis(&basis, point, viewport_size) else {
                continue;
            };
            let dx = projected[0] - screen[0];
            let dy = projected[1] - screen[1];
            let distance_sq = dx * dx + dy * dy;
            if distance_sq <= tolerance_sq
                && match best {
                    Some((best_distance, _)) => distance_sq < best_distance,
                    None => true,
                }
            {
                best = Some((distance_sq, index));
            }
        }
        best.map(|(_, index)| index)
    }

    pub fn pick_group(
        &self,
        camera: &Camera,
        screen: [f64; 2],
        viewport_size: [f64; 2],
        edge_tolerance_px: f64,
    ) -> Option<usize> {
        if viewport_size[0] <= 0.0 || viewport_size[1] <= 0.0 {
            return None;
        }
        if self.dim == 2
            && let Some(group) =
                self.pick_2d_boundary_edge(camera, screen, viewport_size, edge_tolerance_px, None)
        {
            return Some(group);
        }
        self.raycast_group(camera, screen, viewport_size, None)
    }

    /// Pick only a Physical Group whose dimension matches `dimension`.
    ///
    /// Used by Viewport Target Pick to restrict selection to compatible
    /// boundary groups without changing normal node/group picking.
    pub fn pick_group_in_dimension(
        &self,
        camera: &Camera,
        screen: [f64; 2],
        viewport_size: [f64; 2],
        edge_tolerance_px: f64,
        dimension: usize,
    ) -> Option<usize> {
        if viewport_size[0] <= 0.0 || viewport_size[1] <= 0.0 {
            return None;
        }
        if self.dim == 2
            && let Some(group) = self.pick_2d_boundary_edge(
                camera,
                screen,
                viewport_size,
                edge_tolerance_px,
                Some(dimension),
            )
        {
            return Some(group);
        }
        self.raycast_group(camera, screen, viewport_size, Some(dimension))
    }

    fn group_matches_dimension(&self, group: usize, required: Option<usize>) -> bool {
        required
            .is_none_or(|dimension| self.group_dimensions.get(group).copied() == Some(dimension))
    }

    fn pick_2d_boundary_edge(
        &self,
        camera: &Camera,
        screen: [f64; 2],
        viewport_size: [f64; 2],
        tolerance_px: f64,
        required_dimension: Option<usize>,
    ) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for edge in &self.boundary_edges {
            let Some(group) = edge.group_index else {
                continue;
            };
            if !self.group_matches_dimension(group, required_dimension) {
                continue;
            }
            let Some(&start) = self.vertices.get(edge.nodes[0]) else {
                continue;
            };
            let Some(&end) = self.vertices.get(edge.nodes[1]) else {
                continue;
            };
            let (Some(a), Some(b)) = (
                camera.project(start, viewport_size),
                camera.project(end, viewport_size),
            ) else {
                continue;
            };
            let distance = distance_point_to_segment(screen, a, b);
            if distance <= tolerance_px
                && match best {
                    Some((best_distance, _)) => distance < best_distance,
                    None => true,
                }
            {
                best = Some((distance, group));
            }
        }
        best.map(|(_, group)| group)
    }

    fn raycast_group(
        &self,
        camera: &Camera,
        screen: [f64; 2],
        viewport_size: [f64; 2],
        required_dimension: Option<usize>,
    ) -> Option<usize> {
        let trimesh = self.trimesh.as_ref()?;
        let ray = camera.ray_from_screen(screen, viewport_size)?;
        let parry_ray = Ray::new(
            ParryVector::new(ray.origin[0], ray.origin[1], ray.origin[2]),
            ParryVector::new(ray.direction[0], ray.direction[1], ray.direction[2]),
        );
        let (triangle_id, _hit) = CompositeShapeRef(trimesh).cast_local_ray_and_get_normal(
            &parry_ray,
            f64::MAX,
            false,
        )?;
        let group = self
            .triangles
            .get(triangle_id as usize)
            .and_then(|triangle| triangle.group_index)?;
        self.group_matches_dimension(group, required_dimension)
            .then_some(group)
    }

    pub(crate) fn pickable_nodes(&self) -> &[usize] {
        &self.pickable_nodes
    }

    #[cfg(test)]
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }
}

fn collect_pickable_nodes(
    vertex_count: usize,
    triangles: &[SurfaceTriangle],
    boundary_edges: &[BoundaryEdge],
) -> Vec<usize> {
    let mut used = vec![false; vertex_count];
    for triangle in triangles {
        for &node in &triangle.nodes {
            if let Some(flag) = used.get_mut(node) {
                *flag = true;
            }
        }
    }
    for edge in boundary_edges {
        for &node in &edge.nodes {
            if let Some(flag) = used.get_mut(node) {
                *flag = true;
            }
        }
    }
    let mut nodes: Vec<usize> = used
        .iter()
        .enumerate()
        .filter_map(|(index, &is_surface)| is_surface.then_some(index))
        .collect();
    if nodes.is_empty() {
        nodes = (0..vertex_count).collect();
    }
    nodes
}

fn triangulate_2d_cell(cell: &Cell) -> Vec<[usize; 3]> {
    match cell.cell_type {
        CellType::Tri3 if cell.nodes.len() == 3 => {
            vec![[cell.nodes[0], cell.nodes[1], cell.nodes[2]]]
        }
        CellType::Quad4 if cell.nodes.len() == 4 => vec![
            [cell.nodes[0], cell.nodes[1], cell.nodes[2]],
            [cell.nodes[0], cell.nodes[2], cell.nodes[3]],
        ],
        _ => Vec::new(),
    }
}

fn push_triangle(
    triangles: &mut Vec<SurfaceTriangle>,
    nodes: [usize; 3],
    group_index: Option<usize>,
    vertex_count: usize,
) {
    if nodes[0] == nodes[1]
        || nodes[1] == nodes[2]
        || nodes[0] == nodes[2]
        || nodes.iter().any(|&node| node >= vertex_count)
        || nodes.iter().any(|&node| u32::try_from(node).is_err())
    {
        return;
    }
    triangles.push(SurfaceTriangle { nodes, group_index });
}

fn group_for_tag(mesh: &Mesh, dimension: usize, tag: Option<i32>) -> Option<usize> {
    let tag = tag?;
    mesh.physical_groups
        .iter()
        .position(|group| group.dimension == dimension && group.tag == tag)
        .or_else(|| {
            if dimension == mesh.dim {
                None
            } else {
                mesh.physical_groups
                    .iter()
                    .position(|group| group.dimension == mesh.dim && group.tag == tag)
            }
        })
}

fn collect_boundary_tags(mesh: &Mesh, vertex_count: usize) -> BTreeMap<Vec<usize>, Option<i32>> {
    let mut tags = BTreeMap::new();
    for cell in &mesh.cells {
        if !matches!(cell.cell_type, CellType::Tri3 | CellType::Quad4)
            || cell.nodes.iter().any(|&node| node >= vertex_count)
        {
            continue;
        }
        let mut key = cell.nodes.clone();
        key.sort_unstable();
        tags.entry(key).or_insert(cell.physical_tag);
    }
    tags
}

fn derive_exterior_triangles(
    mesh: &Mesh,
    vertex_count: usize,
    boundary_tags: &BTreeMap<Vec<usize>, Option<i32>>,
    triangles: &mut Vec<SurfaceTriangle>,
) {
    // Deduplicate on the triangulated unit so a Tet4 face and a Hex8 face
    // sharing the same triangle cancel each other in mixed meshes.
    let mut faces: BTreeMap<[usize; 3], FaceRecord> = BTreeMap::new();
    for cell in &mesh.cells {
        if cell.cell_type.dim() != mesh.dim {
            continue;
        }
        let faces_for_cell: Vec<Vec<usize>> = match cell.cell_type {
            CellType::Tet4 if cell.nodes.len() == 4 => {
                let n = &cell.nodes;
                vec![
                    vec![n[0], n[2], n[1]],
                    vec![n[0], n[1], n[3]],
                    vec![n[1], n[2], n[3]],
                    vec![n[2], n[0], n[3]],
                ]
            }
            CellType::Hex8 if cell.nodes.len() == 8 => {
                let n = &cell.nodes;
                vec![
                    vec![n[0], n[3], n[2], n[1]],
                    vec![n[4], n[5], n[6], n[7]],
                    vec![n[0], n[1], n[5], n[4]],
                    vec![n[1], n[2], n[6], n[5]],
                    vec![n[2], n[3], n[7], n[6]],
                    vec![n[3], n[0], n[4], n[7]],
                ]
            }
            _ => continue,
        };
        for face in faces_for_cell {
            if face.iter().any(|&node| node >= vertex_count) {
                continue;
            }
            let mut face_key = face.clone();
            face_key.sort_unstable();
            let physical_tag = boundary_tags
                .get(&face_key)
                .copied()
                .flatten()
                .or(cell.physical_tag);
            for triangle in triangulate_sorted_face(&face_key) {
                match faces.get_mut(&triangle) {
                    Some(record) => record.count += 1,
                    None => {
                        faces.insert(
                            triangle,
                            FaceRecord {
                                count: 1,
                                face: triangle,
                                physical_tag,
                            },
                        );
                    }
                }
            }
        }
    }

    for record in faces.values() {
        if record.count != 1 {
            continue;
        }
        let group = group_for_tag(mesh, mesh.dim - 1, record.physical_tag);
        push_triangle(triangles, record.face, group, vertex_count);
    }
}

/// Triangulate a face whose node indices are already sorted ascending so
/// shared quad faces use the same diagonal regardless of cell-local ordering.
fn triangulate_sorted_face(face: &[usize]) -> Vec<[usize; 3]> {
    match face {
        [a, b, c] => vec![[*a, *b, *c]],
        [a, b, c, d] => vec![[*a, *b, *c], [*a, *c, *d]],
        _ => Vec::new(),
    }
}

fn build_trimesh(vertices: &[[f64; 3]], triangles: &[SurfaceTriangle]) -> Option<TriMesh> {
    if triangles.is_empty() {
        return None;
    }
    let parry_vertices: Vec<ParryVector> = vertices
        .iter()
        .map(|point| ParryVector::new(point[0], point[1], point[2]))
        .collect();
    let mut indices = Vec::with_capacity(triangles.len());
    for triangle in triangles {
        let a = u32::try_from(triangle.nodes[0]).ok()?;
        let b = u32::try_from(triangle.nodes[1]).ok()?;
        let c = u32::try_from(triangle.nodes[2]).ok()?;
        indices.push([a, b, c]);
    }
    TriMesh::new(parry_vertices, indices).ok()
}

fn distance_point_to_segment(point: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [point[0] - a[0], point[1] - a[1]];
    let length_sq = ab[0] * ab[0] + ab[1] * ab[1];
    if length_sq <= f64::EPSILON {
        return ((point[0] - a[0]).powi(2) + (point[1] - a[1]).powi(2)).sqrt();
    }
    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / length_sq).clamp(0.0, 1.0);
    let closest = [a[0] + ab[0] * t, a[1] + ab[1] * t];
    ((point[0] - closest[0]).powi(2) + (point[1] - closest[1]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use approx::assert_abs_diff_eq;
    use rust_fem::mesh::{structured_hex, structured_quad};

    use super::*;

    fn top_camera(bounds: Bounds) -> Camera {
        let mut camera = Camera::initial(bounds, 2, 1.0);
        camera.yaw = 0.0;
        camera.pitch = std::f64::consts::FRAC_PI_2;
        camera
    }

    #[test]
    fn two_d_quad_triangulates_domain_and_boundary_edges() {
        let mesh = structured_quad(2, 1, 2.0, 1.0, false);
        let scene = Scene::from_mesh(&mesh);
        assert_eq!(scene.dim, 2);
        assert_eq!(scene.triangle_count(), 4);
        assert_eq!(scene.boundary_edges.len(), 6);
        assert_eq!(scene.render.triangle_indices.len(), 12);
        assert_eq!(scene.render.group_triangles[4].len(), 12);
        assert_eq!(scene.render.group_lines[0].len(), 4);
        assert_eq!(scene.render.group_lines[1].len(), 2);
        assert_eq!(scene.render.group_lines[2].len(), 4);
        assert_eq!(scene.render.group_lines[3].len(), 2);
        assert!(scene.render.group_triangles[0].is_empty());
        assert_abs_diff_eq!(scene.bounds.center()[0], 1.0, epsilon = 1e-14);
        assert_abs_diff_eq!(scene.bounds.center()[1], 0.5, epsilon = 1e-14);
    }

    #[test]
    fn three_d_boundary_cells_build_surface_triangles() {
        let mesh = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
        let scene = Scene::from_mesh(&mesh);
        assert_eq!(scene.triangle_count(), 12);
        assert!(scene.triangles.iter().all(|t| t.group_index.is_some()));
        for group in 0..6 {
            assert_eq!(
                scene.render.group_triangles[group].len(),
                6,
                "boundary face group {group} should own two triangles"
            );
        }
        assert!(
            scene.render.group_triangles[6].is_empty(),
            "boundary faces must not fall back to the domain group"
        );
        for group in 0..6 {
            assert_eq!(
                scene.render.group_lines[group].len(),
                8,
                "boundary face group {group} should own its four outline edges"
            );
        }
        assert!(scene.render.group_lines[6].is_empty());
    }

    #[test]
    fn three_d_tet_without_boundary_cells_derives_exterior_faces() {
        let mesh = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, true);
        let mut domain_only = mesh.clone();
        domain_only
            .cells
            .retain(|cell| cell.cell_type.dim() == domain_only.dim);
        let scene = Scene::from_mesh(&domain_only);
        assert_eq!(scene.triangle_count(), 12);
        assert!(
            scene.triangles.iter().all(|t| t.group_index == Some(6)),
            "derived faces fall back to the domain physical group"
        );
    }

    #[test]
    fn node_pick_uses_screen_tolerance_and_lowest_index_tie_break() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let scene = Scene::from_mesh(&mesh);
        let camera = top_camera(scene.bounds);
        let size = [800.0, 600.0];
        let node_pos = camera.project(scene.vertices[0], size).unwrap();
        assert_eq!(
            scene.pick_node(&camera, node_pos, size, NODE_PICK_TOLERANCE_PX),
            Some(0)
        );
        assert_eq!(
            scene.pick_node(
                &camera,
                [node_pos[0] + NODE_PICK_TOLERANCE_PX + 1.0, node_pos[1]],
                size,
                NODE_PICK_TOLERANCE_PX
            ),
            None
        );
    }

    #[test]
    fn two_d_boundary_edge_pick_maps_to_boundary_group() {
        let mesh = structured_quad(4, 4, 4.0, 4.0, true);
        let scene = Scene::from_mesh(&mesh);
        let camera = top_camera(scene.bounds);
        let size = [800.0, 600.0];
        let a = camera.project(scene.vertices[0], size).unwrap();
        let b = camera.project(scene.vertices[1], size).unwrap();
        let midpoint = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        assert_eq!(
            scene.pick_group(&camera, midpoint, size, EDGE_PICK_TOLERANCE_PX),
            Some(0)
        );
        let center = camera.project([2.0, 2.0, 0.0], size).unwrap();
        assert_eq!(
            scene.pick_group(&camera, center, size, EDGE_PICK_TOLERANCE_PX),
            Some(4)
        );
    }

    #[test]
    fn three_d_face_pick_maps_to_boundary_group() {
        let mesh = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
        let scene = Scene::from_mesh(&mesh);
        let camera = top_camera(scene.bounds);
        let size = [800.0, 600.0];
        let center = camera.project([0.5, 0.5, 1.0], size).unwrap();
        assert_eq!(
            scene.pick_group(&camera, center, size, EDGE_PICK_TOLERANCE_PX),
            Some(5),
            "top face should map to the top boundary group"
        );
    }

    #[test]
    fn mixed_tet_and_hex_shared_face_is_not_exported() {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.5, 0.25, 2.0],
            [0.25, 0.5, 2.0],
        ];
        let mesh = rust_fem::mesh::Mesh {
            dim: 3,
            nodes,
            cells: vec![
                rust_fem::mesh::Cell {
                    id: 1,
                    cell_type: rust_fem::mesh::CellType::Hex8,
                    nodes: (0..8usize).collect(),
                    physical_tag: Some(10),
                },
                rust_fem::mesh::Cell {
                    id: 2,
                    cell_type: rust_fem::mesh::CellType::Tet4,
                    nodes: vec![4, 5, 6, 8],
                    physical_tag: Some(10),
                },
                rust_fem::mesh::Cell {
                    id: 3,
                    cell_type: rust_fem::mesh::CellType::Tet4,
                    nodes: vec![4, 6, 7, 9],
                    physical_tag: Some(10),
                },
            ],
            physical_groups: vec![rust_fem::mesh::PhysicalGroup {
                dimension: 3,
                tag: 10,
                name: Some("domain".into()),
            }],
        };
        let scene = Scene::from_mesh(&mesh);
        assert_eq!(
            scene.triangle_count(),
            16,
            "hex 6 faces minus 2 shared triangles + two tets with 3 exterior faces each"
        );
    }

    #[test]
    fn three_d_node_pick_excludes_interior_nodes() {
        let mesh = structured_hex(3, 3, 3, 3.0, 3.0, 3.0, false);
        let scene = Scene::from_mesh(&mesh);
        // idx(1, 1, 1) in the 4x4x4 node grid.
        let center_index = 21;
        assert!(!scene.pickable_nodes.contains(&center_index));
        assert_eq!(scene.pickable_nodes.len(), 56);

        let camera = Camera::initial(scene.bounds, 3, 1.0);
        let size = [800.0, 600.0];
        let screen = camera.project(scene.vertices[center_index], size).unwrap();
        assert_ne!(
            scene.pick_node(&camera, screen, size, NODE_PICK_TOLERANCE_PX),
            Some(center_index)
        );
    }
}
