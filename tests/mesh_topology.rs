//! Focused `MeshTopology` behavior tests: adjacency, owners, normals, sizes,
//! duplicate nodes, and read-only derivation beside `Mesh`.

use approx::assert_abs_diff_eq;
use rust_fem::FemError;
use rust_fem::mesh::{
    Cell, CellType, FaceKey, Mesh, MeshTopology, PhysicalGroup, structured_hex, structured_quad,
};

fn assert_mesh_err(result: Result<impl std::fmt::Debug, FemError>, needle: &str) {
    match result {
        Err(FemError::Mesh(msg)) => assert!(
            msg.contains(needle),
            "expected mesh error containing '{needle}', got '{msg}'"
        ),
        other => panic!("expected FemError::Mesh containing '{needle}', got {other:?}"),
    }
}

#[test]
fn quad_grid_adjacency_edge_owners_normals_and_sizes() {
    let mesh = structured_quad(2, 1, 2.0, 1.0, false);
    let topo = mesh.topology().expect("valid structured quad topology");

    assert_eq!(topo.node_cells(0).unwrap(), &[0, 2, 7]);
    assert_eq!(topo.node_domain_cells(0).unwrap(), &[0]);
    assert_eq!(topo.node_cells(1).unwrap(), &[0, 1, 2, 3]);
    assert_eq!(topo.node_domain_cells(1).unwrap(), &[0, 1]);
    assert_eq!(topo.node_cells(4).unwrap(), &[0, 1, 5, 6]);
    assert_eq!(topo.node_domain_cells(4).unwrap(), &[0, 1]);
    assert_mesh_err(topo.node_cells(6), "out of bounds");
    assert_mesh_err(topo.node_domain_cells(6), "out of bounds");

    // Physical-group resolution still uses boundary dimension dim - 1.
    assert_eq!(topo.boundary_cell_indices(1).unwrap(), vec![2, 3]);
    assert_eq!(topo.boundary_cell_indices(2).unwrap(), vec![4]);
    assert_eq!(topo.boundary_cell_indices(3).unwrap(), vec![5, 6]);
    assert_eq!(topo.boundary_cell_indices(4).unwrap(), vec![7]);

    // Boundary edge -> owner domain cell.
    for (cell_index, expected_owner) in [(2, 0), (3, 1), (4, 1), (5, 1), (6, 0), (7, 0)] {
        assert_eq!(
            topo.boundary_cell_owner(cell_index).unwrap(),
            expected_owner
        );
    }

    // Outward normals come from the owning domain cell, not boundary edge order.
    let expected_normals: [(usize, [f64; 3]); 6] = [
        (2, [0.0, -1.0, 0.0]),
        (3, [0.0, -1.0, 0.0]),
        (4, [1.0, 0.0, 0.0]),
        (5, [0.0, 1.0, 0.0]),
        (6, [0.0, 1.0, 0.0]),
        (7, [-1.0, 0.0, 0.0]),
    ];
    for (cell_index, expected) in expected_normals {
        let normal = topo.boundary_cell_outward_normal(cell_index).unwrap();
        for k in 0..3 {
            assert_abs_diff_eq!(normal[k], expected[k], epsilon = 1e-13);
        }
        assert_abs_diff_eq!(
            topo.boundary_cell_size(cell_index).unwrap(),
            1.0,
            epsilon = 1e-13
        );
    }

    // Face keys are order-independent sorted node sets.
    let bottom = FaceKey::new(&[1, 0]);
    assert_eq!(bottom, FaceKey::new(&[0, 1]));
    assert_eq!(topo.face_owners(&bottom).unwrap(), &[0]);
    assert_eq!(topo.face_owner(&bottom).unwrap(), 0);
    assert_abs_diff_eq!(topo.face_size(&bottom).unwrap(), 1.0, epsilon = 1e-13);
    let n = topo.face_outward_normal(&bottom).unwrap();
    assert_abs_diff_eq!(n[1], -1.0, epsilon = 1e-13);

    // Interior edge has two owners: ambiguous for ownership/normal queries.
    let interior = FaceKey::new(&[1, 4]);
    assert_eq!(topo.face_owners(&interior).unwrap(), &[0, 1]);
    assert_mesh_err(topo.face_owner(&interior), "ambiguous");
    assert_mesh_err(topo.face_outward_normal(&interior), "ambiguous");
    assert_abs_diff_eq!(topo.face_size(&interior).unwrap(), 1.0, epsilon = 1e-13);
}

#[test]
fn boundary_edge_orientation_is_ignored_for_owner_outward_normal() {
    let mut mesh = structured_quad(1, 1, 2.0, 1.0, false);
    // Reverse the right boundary edge node order; owner geometry must still win.
    let right = mesh
        .cells
        .iter_mut()
        .find(|c| c.cell_type == CellType::Line2 && c.physical_tag == Some(2))
        .expect("right boundary edge");
    right.nodes.reverse();

    let topo = mesh.topology().unwrap();
    let right_index = topo.boundary_cell_indices(2).unwrap()[0];
    assert_eq!(topo.boundary_cell_owner(right_index).unwrap(), 0);
    let normal = topo.boundary_cell_outward_normal(right_index).unwrap();
    for k in 0..3 {
        assert_abs_diff_eq!(normal[k], [1.0, 0.0, 0.0][k], epsilon = 1e-13);
    }
}

#[test]
fn hex8_faces_owners_normals_sizes_and_interior_ambiguity() {
    let mesh = structured_hex(1, 1, 1, 2.0, 1.0, 1.0, false);
    let topo = mesh.topology().expect("valid hex topology");

    for start in 0..8 {
        assert_eq!(topo.node_domain_cells(start).unwrap(), &[0]);
    }

    let cases: [(i32, [f64; 3], f64); 6] = [
        (1, [-1.0, 0.0, 0.0], 1.0), // left
        (2, [1.0, 0.0, 0.0], 1.0),  // right
        (3, [0.0, -1.0, 0.0], 2.0), // front
        (4, [0.0, 1.0, 0.0], 2.0),  // back
        (5, [0.0, 0.0, -1.0], 2.0), // bottom
        (6, [0.0, 0.0, 1.0], 2.0),  // top
    ];
    for (tag, expected_normal, expected_size) in cases {
        let cells = topo.boundary_cell_indices(tag).unwrap();
        assert_eq!(cells.len(), 1);
        let cell_index = cells[0];
        assert_eq!(topo.boundary_cell_owner(cell_index).unwrap(), 0);
        let normal = topo.boundary_cell_outward_normal(cell_index).unwrap();
        for k in 0..3 {
            assert_abs_diff_eq!(normal[k], expected_normal[k], epsilon = 1e-13);
        }
        assert_abs_diff_eq!(
            topo.boundary_cell_size(cell_index).unwrap(),
            expected_size,
            epsilon = 1e-13
        );
        let key = FaceKey::new(&mesh.cells[cell_index].nodes);
        assert_eq!(topo.face_owner(&key).unwrap(), 0);
        assert_abs_diff_eq!(
            topo.face_size(&key).unwrap(),
            expected_size,
            epsilon = 1e-13
        );
    }

    // Two hexes share an interior Quad4 face: ambiguous owner, valid size.
    let two = structured_hex(2, 1, 1, 2.0, 1.0, 1.0, false);
    let two_topo = two.topology().unwrap();
    let interior = FaceKey::new(&[1, 4, 7, 10]);
    assert_eq!(two_topo.face_owners(&interior).unwrap(), &[0, 1]);
    assert_mesh_err(two_topo.face_owner(&interior), "ambiguous");
    assert_mesh_err(two_topo.face_outward_normal(&interior), "ambiguous");
    assert_abs_diff_eq!(two_topo.face_size(&interior).unwrap(), 1.0, epsilon = 1e-13);
}

#[test]
fn tet4_tri3_boundary_owner_normals_and_sizes() {
    let mesh = Mesh {
        dim: 3,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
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
                nodes: vec![0, 1, 2],
                physical_tag: Some(1),
            },
            Cell {
                id: 3,
                cell_type: CellType::Tri3,
                nodes: vec![0, 1, 3],
                physical_tag: Some(2),
            },
            Cell {
                id: 4,
                cell_type: CellType::Tri3,
                nodes: vec![0, 2, 3],
                physical_tag: Some(3),
            },
            Cell {
                id: 5,
                cell_type: CellType::Tri3,
                nodes: vec![3, 1, 2],
                physical_tag: Some(4),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 2,
                tag: 1,
                name: Some("z0".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 2,
                name: Some("y0".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 3,
                name: Some("x0".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 4,
                name: Some("slant".into()),
            },
            PhysicalGroup {
                dimension: 3,
                tag: 10,
                name: Some("domain".into()),
            },
        ],
    };
    let topo = MeshTopology::new(&mesh).unwrap();

    let expected_inv_sqrt3 = 1.0 / 3.0_f64.sqrt();
    let cases: [(i32, [f64; 3], f64); 4] = [
        (1, [0.0, 0.0, -1.0], 0.5),
        (2, [0.0, -1.0, 0.0], 0.5),
        (3, [-1.0, 0.0, 0.0], 0.5),
        (
            4,
            [expected_inv_sqrt3, expected_inv_sqrt3, expected_inv_sqrt3],
            3.0_f64.sqrt() / 2.0,
        ),
    ];
    for (tag, expected_normal, expected_size) in cases {
        let cell_index = topo.boundary_cell_indices(tag).unwrap()[0];
        assert_eq!(topo.boundary_cell_owner(cell_index).unwrap(), 0);
        let normal = topo.boundary_cell_outward_normal(cell_index).unwrap();
        for k in 0..3 {
            assert_abs_diff_eq!(normal[k], expected_normal[k], epsilon = 1e-12);
        }
        assert_abs_diff_eq!(
            topo.boundary_cell_size(cell_index).unwrap(),
            expected_size,
            epsilon = 1e-13
        );
        let key = FaceKey::new(&mesh.cells[cell_index].nodes);
        assert_eq!(topo.face_owner(&key).unwrap(), 0);
        assert_abs_diff_eq!(
            topo.face_size(&key).unwrap(),
            expected_size,
            epsilon = 1e-13
        );
    }
}

#[test]
fn missing_and_unknown_owners_return_structured_errors() {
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
                cell_type: CellType::Quad4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(10),
            },
            // Diagonal edge is not a face of the domain cell: missing owner.
            Cell {
                id: 2,
                cell_type: CellType::Line2,
                nodes: vec![0, 2],
                physical_tag: Some(20),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 2,
                tag: 10,
                name: Some("domain".into()),
            },
            PhysicalGroup {
                dimension: 1,
                tag: 20,
                name: Some("diagonal".into()),
            },
        ],
    };
    let topo = MeshTopology::new(&mesh).unwrap();
    assert_mesh_err(topo.boundary_cell_owner(1), "no owning domain cell");
    assert_mesh_err(
        topo.boundary_cell_outward_normal(1),
        "no owning domain cell",
    );

    let unknown = FaceKey::new(&[0, 2]);
    assert!(topo.face(&unknown).is_none());
    assert_mesh_err(topo.face_size(&unknown), "no owning domain cell");
    assert_mesh_err(topo.face_outward_normal(&unknown), "no owning domain cell");
    assert_mesh_err(topo.face_owner(&unknown), "no owning domain cell");
    // Passing a domain cell where a boundary cell is required is rejected.
    assert_mesh_err(topo.boundary_cell_owner(0), "not a boundary cell");
}

#[test]
fn duplicate_nodes_are_deterministic_and_mesh_is_unchanged() {
    let mut mesh = structured_quad(1, 1, 1.0, 1.0, false);
    mesh.nodes.push([0.0, 0.0, 0.0]); // duplicate of node 0
    mesh.nodes.push([1.0, 0.0, 0.0]); // duplicate of node 1
    mesh.nodes.push([1.0, 0.0, 5.0e-13]); // within tolerance of nodes 1 and 5
    mesh.nodes.push([0.5, 0.5, 0.0]); // unique
    mesh.nodes.push([1.0e-9, 0.0, 0.0]); // outside tolerance
    let snapshot = mesh.clone();

    let topo = mesh.topology().unwrap();
    let first = topo.duplicate_nodes();
    let second = topo.duplicate_nodes();
    assert_eq!(first, second, "duplicate query must be deterministic");
    assert_eq!(first, vec![vec![0, 4], vec![1, 5, 6]]);

    // Topology queries must not mutate nodes, cells or physical groups.
    let _ = topo.node_cells(0).unwrap();
    let _ = topo.boundary_cell_owner(2).unwrap();
    assert_eq!(mesh, snapshot);

    // Clean mesh has no duplicate groups.
    let clean = structured_quad(2, 2, 1.0, 1.0, false);
    let clean_topo = clean.topology().unwrap();
    assert!(clean_topo.duplicate_nodes().is_empty());
}

#[test]
fn boundary_quadrature_measures_match_face_sizes() {
    let quad = structured_quad(1, 1, 2.0, 1.0, false);
    let topo = quad.topology().unwrap();
    for cell_index in 0..quad.cells.len() {
        if quad.cells[cell_index].cell_type.dim() == 1 {
            let points = topo.boundary_cell_quadrature(cell_index).unwrap();
            assert_eq!(points.len(), 2);
            let sum: f64 = points.iter().map(|p| p.measure_element).sum();
            assert_abs_diff_eq!(
                sum,
                topo.boundary_cell_size(cell_index).unwrap(),
                epsilon = 1e-14
            );
            for point in points {
                let shape_sum: f64 = point.shape.iter().sum();
                assert_abs_diff_eq!(shape_sum, 1.0, epsilon = 1e-14);
            }
        }
    }

    let hex = structured_hex(1, 1, 1, 2.0, 1.0, 1.0, false);
    let hex_topo = hex.topology().unwrap();
    for cell_index in 0..hex.cells.len() {
        if hex.cells[cell_index].cell_type.dim() == 2 {
            let points = hex_topo.boundary_cell_quadrature(cell_index).unwrap();
            assert_eq!(points.len(), 4);
            let sum: f64 = points.iter().map(|p| p.measure_element).sum();
            assert_abs_diff_eq!(
                sum,
                hex_topo.boundary_cell_size(cell_index).unwrap(),
                epsilon = 1e-13
            );
            for point in points {
                let shape_sum: f64 = point.shape.iter().sum();
                assert_abs_diff_eq!(shape_sum, 1.0, epsilon = 1e-14);
            }
        }
    }
}
