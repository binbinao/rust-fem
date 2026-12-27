//! Geometry summary metrics for the Mesh Inspector.

use rust_fem::mesh::{CellType, Mesh};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MeshMetrics {
    pub bbox_diagonal: f64,
    pub max_element_size: f64,
    pub domain_element_count: usize,
}

pub(crate) fn domain_cell_count(mesh: &Mesh) -> usize {
    mesh.cells
        .iter()
        .filter(|cell| cell.cell_type.dim() == mesh.dim)
        .count()
}

pub(crate) fn mesh_metrics(mesh: &Mesh) -> MeshMetrics {
    let bbox_diagonal = bbox_diagonal(&mesh.nodes);
    let mut max_element_size = 0.0_f64;
    let mut domain_element_count = 0usize;
    for cell in &mesh.cells {
        if cell.cell_type.dim() != mesh.dim {
            continue;
        }
        domain_element_count += 1;
        max_element_size =
            max_element_size.max(max_cell_edge_length(mesh, &cell.nodes, cell.cell_type));
    }
    MeshMetrics {
        bbox_diagonal,
        max_element_size,
        domain_element_count,
    }
}

fn bbox_diagonal(nodes: &[[f64; 3]]) -> f64 {
    let Some(first) = nodes.first() else {
        return 0.0;
    };
    let mut min = *first;
    let mut max = *first;
    for node in &nodes[1..] {
        for axis in 0..3 {
            min[axis] = min[axis].min(node[axis]);
            max[axis] = max[axis].max(node[axis]);
        }
    }
    let dx = max[0] - min[0];
    let dy = max[1] - min[1];
    let dz = max[2] - min[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn max_cell_edge_length(mesh: &Mesh, nodes: &[usize], cell_type: CellType) -> f64 {
    cell_edges(cell_type)
        .iter()
        .filter_map(|&[a, b]| {
            let start = *nodes.get(a)?;
            let end = *nodes.get(b)?;
            let p0 = *mesh.nodes.get(start)?;
            let p1 = *mesh.nodes.get(end)?;
            let dx = p1[0] - p0[0];
            let dy = p1[1] - p0[1];
            let dz = p1[2] - p0[2];
            Some((dx * dx + dy * dy + dz * dz).sqrt())
        })
        .fold(0.0_f64, f64::max)
}

fn cell_edges(cell_type: CellType) -> &'static [[usize; 2]] {
    const LINE2: [[usize; 2]; 1] = [[0, 1]];
    const TRI3: [[usize; 2]; 3] = [[0, 1], [1, 2], [2, 0]];
    const QUAD4: [[usize; 2]; 4] = [[0, 1], [1, 2], [2, 3], [3, 0]];
    const TET4: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
    const HEX8: [[usize; 2]; 12] = [
        [0, 1],
        [1, 2],
        [2, 3],
        [3, 0],
        [4, 5],
        [5, 6],
        [6, 7],
        [7, 4],
        [0, 4],
        [1, 5],
        [2, 6],
        [3, 7],
    ];
    match cell_type {
        CellType::Point => &[],
        CellType::Line2 => &LINE2,
        CellType::Tri3 => &TRI3,
        CellType::Quad4 => &QUAD4,
        CellType::Tet4 => &TET4,
        CellType::Hex8 => &HEX8,
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use rust_fem::mesh::{structured_hex, structured_quad};

    use super::*;

    #[test]
    fn computes_bbox_diagonal_and_max_edge_for_quad_mesh() {
        let mesh = structured_quad(2, 1, 2.0, 1.0, false);
        let metrics = mesh_metrics(&mesh);
        assert_relative_eq!(metrics.bbox_diagonal, 5.0_f64.sqrt(), max_relative = 1e-12);
        assert_relative_eq!(metrics.max_element_size, 1.0, max_relative = 1e-12);
        assert_eq!(metrics.domain_element_count, 2);
    }

    #[test]
    fn computes_bbox_diagonal_and_max_edge_for_hex_mesh() {
        let mesh = structured_hex(1, 1, 1, 2.0, 1.0, 0.5, false);
        let metrics = mesh_metrics(&mesh);
        assert_relative_eq!(
            metrics.bbox_diagonal,
            (4.0_f64 + 1.0 + 0.25).sqrt(),
            max_relative = 1e-12
        );
        assert_relative_eq!(metrics.max_element_size, 2.0, max_relative = 1e-12);
        assert_eq!(metrics.domain_element_count, 1);
    }

    #[test]
    fn empty_mesh_metrics_are_zero() {
        let mesh = Mesh {
            dim: 2,
            nodes: Vec::new(),
            cells: Vec::new(),
            physical_groups: Vec::new(),
        };
        let metrics = mesh_metrics(&mesh);
        assert_relative_eq!(metrics.bbox_diagonal, 0.0, epsilon = 1e-15);
        assert_relative_eq!(metrics.max_element_size, 0.0, epsilon = 1e-15);
        assert_eq!(metrics.domain_element_count, 0);
    }
}
