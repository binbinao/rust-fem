//! Contract tests for Phase 4C contact surface extraction, deterministic AABB
//! broad phase, and reference-geometry NTS projection/gap.

use approx::assert_abs_diff_eq;
use rust_fem::FemError;
use rust_fem::contact::{
    CONTACT_SEARCH_MARGIN_FACTOR, ContactCandidate, ContactPairGeometry, ProjectionLocation,
    broad_phase_candidates, broad_phase_candidates_with_margin_factor,
    extract_contact_pair_geometry, narrow_phase_projections, project_candidate,
};
use rust_fem::mesh::{Cell, CellType, Mesh, PhysicalGroup, structured_hex, structured_quad};

fn assert_vec3(actual: [f64; 3], expected: [f64; 3]) {
    for k in 0..3 {
        assert_abs_diff_eq!(actual[k], expected[k], epsilon = 1e-12);
    }
}

fn assert_weights(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected.iter()) {
        assert_abs_diff_eq!(*a, *e, epsilon = 1e-12);
    }
}

fn assert_mesh_error<T: std::fmt::Debug>(result: Result<T, FemError>, needle: &str) {
    match result {
        Err(FemError::Mesh(message)) => assert!(
            message.contains(needle),
            "expected mesh error containing '{needle}', got '{message}'"
        ),
        other => panic!("expected FemError::Mesh containing '{needle}', got {other:?}"),
    }
}

/// One 2D Quad4 `[0,1] x [0,1]` with a top master edge (tag 3) and bottom
/// slave edge (tag 1), plus extra stand-alone nodes appended at indices 4+.
fn two_d_mesh_with_extra_nodes(extra: &[[f64; 3]]) -> Mesh {
    let mut nodes = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    nodes.extend_from_slice(extra);
    Mesh {
        dim: 2,
        nodes,
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Quad4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Line2,
                nodes: vec![2, 3],
                physical_tag: Some(3),
            },
            Cell {
                id: 3,
                cell_type: CellType::Line2,
                nodes: vec![0, 1],
                physical_tag: Some(1),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 1,
                tag: 1,
                name: Some("bottom".into()),
            },
            PhysicalGroup {
                dimension: 1,
                tag: 3,
                name: Some("top".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 10,
                name: Some("domain".into()),
            },
        ],
    }
}

/// One 3D Hex8 `[0,1]^3` with a top master Quad4 face (tag 6) and bottom
/// slave Quad4 face (tag 5), plus extra stand-alone nodes appended at 8+.
fn hex_mesh_with_extra_nodes(extra: &[[f64; 3]]) -> Mesh {
    let mut nodes = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    nodes.extend_from_slice(extra);
    Mesh {
        dim: 3,
        nodes,
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Hex8,
                nodes: (0..8).collect(),
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Quad4,
                nodes: vec![4, 5, 6, 7],
                physical_tag: Some(6),
            },
            Cell {
                id: 3,
                cell_type: CellType::Quad4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(5),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 2,
                tag: 5,
                name: Some("bottom".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 6,
                name: Some("top".into()),
            },
            PhysicalGroup {
                dimension: 3,
                tag: 10,
                name: Some("domain".into()),
            },
        ],
    }
}

/// One Tet4 with nodes 0=(0,0,0), 1=(1,0,0), 2=(0,1,0), 3=(0,0,1); master
/// bottom Tri3 face (tag 1, outward normal -z) and slanted slave Tri3 (tag 2).
fn tet_mesh_with_extra_nodes(extra: &[[f64; 3]]) -> Mesh {
    let mut nodes = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    nodes.extend_from_slice(extra);
    Mesh {
        dim: 3,
        nodes,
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
                nodes: vec![0, 2, 1],
                physical_tag: Some(1),
            },
            Cell {
                id: 3,
                cell_type: CellType::Tri3,
                nodes: vec![1, 2, 3],
                physical_tag: Some(2),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 2,
                tag: 1,
                name: Some("bottom".into()),
            },
            PhysicalGroup {
                dimension: 2,
                tag: 2,
                name: Some("slanted".into()),
            },
            PhysicalGroup {
                dimension: 3,
                tag: 10,
                name: Some("domain".into()),
            },
        ],
    }
}

fn brute_force_candidates(
    mesh: &Mesh,
    pair: &ContactPairGeometry,
    margin_factor: f64,
) -> Vec<ContactCandidate> {
    let mut candidates = Vec::new();
    for &slave_node in &pair.slave_nodes {
        let point = mesh.nodes[slave_node];
        for (facet_index, facet) in pair.master_facets.iter().enumerate() {
            let margin = margin_factor * facet.characteristic_size;
            let inside = (0..3).all(|k| {
                point[k] >= facet.aabb.min[k] - margin && point[k] <= facet.aabb.max[k] + margin
            });
            if inside {
                candidates.push(ContactCandidate {
                    slave_node,
                    master_facet: facet_index,
                });
            }
        }
    }
    candidates.sort_unstable();
    candidates.dedup();
    candidates
}

#[test]
fn two_d_extracts_master_edge_normal_and_unique_sorted_slave_nodes() {
    let mesh = two_d_mesh_with_extra_nodes(&[]);
    let topology = mesh.topology().unwrap();
    let pair = extract_contact_pair_geometry(&topology, 3, 1).unwrap();

    assert_eq!(pair.dim, 2);
    assert_eq!(pair.master_tag, 3);
    assert_eq!(pair.slave_tag, 1);
    assert_eq!(pair.master_facets.len(), 1);
    let facet = &pair.master_facets[0];
    assert_eq!(facet.boundary_cell, 1);
    assert_eq!(facet.owner_cell, 0);
    assert_eq!(facet.cell_type, CellType::Line2);
    assert_eq!(facet.nodes, vec![2, 3]);
    assert_vec3(facet.normal, [0.0, 1.0, 0.0]);
    assert_abs_diff_eq!(facet.characteristic_size, 1.0, epsilon = 1e-12);
    assert_vec3(facet.aabb.min, [0.0, 1.0, 0.0]);
    assert_vec3(facet.aabb.max, [1.0, 1.0, 0.0]);
    assert_eq!(pair.slave_nodes, vec![0, 1]);

    // Boundary cell node order does not change the owner-derived orientation or
    // the cyclic facet geometry.
    let mut reversed = mesh.clone();
    reversed.cells[1].nodes.reverse();
    let reversed_topo = reversed.topology().unwrap();
    let reversed_pair = extract_contact_pair_geometry(&reversed_topo, 3, 1).unwrap();
    assert_vec3(reversed_pair.master_facets[0].normal, [0.0, 1.0, 0.0]);
    assert_eq!(reversed_pair.master_facets[0].nodes, vec![2, 3]);

    // The same group cannot be used as both master and slave (no self-contact).
    assert!(matches!(
        extract_contact_pair_geometry(&topology, 3, 3),
        Err(FemError::Config(_))
    ));
    assert_mesh_error(extract_contact_pair_geometry(&topology, 99, 1), "99");
}

#[test]
fn two_d_projection_gap_interior_and_clamped_corner_cases() {
    let mesh = two_d_mesh_with_extra_nodes(&[
        [0.5, 1.0, 0.0],   // 4: interior coincident
        [0.5, 1.01, 0.0],  // 5: interior separated
        [0.5, 0.99, 0.0],  // 6: interior penetrating
        [-0.1, 1.0, 0.0],  // 7: clamped to node 3 (x = 0)
        [1.1, 1.0, 0.0],   // 8: clamped to node 2 (x = 1)
        [-0.1, 1.02, 0.0], // 9: clamped corner with positive gap
    ]);
    let topology = mesh.topology().unwrap();
    let pair = extract_contact_pair_geometry(&topology, 3, 1).unwrap();

    let interior = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 4,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(interior.closest_point, [0.5, 1.0, 0.0]);
    assert_weights(&interior.master_weights, &[0.5, 0.5]);
    assert_vec3(interior.normal, [0.0, 1.0, 0.0]);
    assert_abs_diff_eq!(interior.gap, 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(interior.penetration(), 0.0, epsilon = 1e-12);
    assert_eq!(interior.location, ProjectionLocation::Interior);

    let separated = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 5,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_abs_diff_eq!(separated.gap, 0.01, epsilon = 1e-12);
    assert_abs_diff_eq!(separated.penetration(), 0.0, epsilon = 1e-12);
    assert_eq!(separated.location, ProjectionLocation::Interior);

    let penetrating = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 6,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_abs_diff_eq!(penetrating.gap, -0.01, epsilon = 1e-12);
    assert_abs_diff_eq!(penetrating.penetration(), 0.01, epsilon = 1e-12);
    assert_eq!(penetrating.location, ProjectionLocation::Interior);

    let left_corner = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 7,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(left_corner.closest_point, [0.0, 1.0, 0.0]);
    assert_weights(&left_corner.master_weights, &[0.0, 1.0]);
    assert_abs_diff_eq!(left_corner.gap, 0.0, epsilon = 1e-12);
    assert_eq!(left_corner.location, ProjectionLocation::Vertex);

    let right_corner = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 8,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(right_corner.closest_point, [1.0, 1.0, 0.0]);
    assert_weights(&right_corner.master_weights, &[1.0, 0.0]);
    assert_eq!(right_corner.location, ProjectionLocation::Vertex);

    let offset_corner = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 9,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(offset_corner.closest_point, [0.0, 1.0, 0.0]);
    assert_weights(&offset_corner.master_weights, &[0.0, 1.0]);
    assert_abs_diff_eq!(offset_corner.gap, 0.02, epsilon = 1e-12);
    assert_abs_diff_eq!(offset_corner.penetration(), 0.0, epsilon = 1e-12);
    assert_eq!(offset_corner.location, ProjectionLocation::Vertex);

    let candidates = vec![
        ContactCandidate {
            slave_node: 6,
            master_facet: 0,
        },
        ContactCandidate {
            slave_node: 4,
            master_facet: 0,
        },
    ];
    let projections = narrow_phase_projections(&mesh, &pair, &candidates).unwrap();
    assert_eq!(projections.len(), 2);
    assert_eq!(projections[0].slave_node, 6);
    assert_eq!(projections[1].slave_node, 4);

    assert_mesh_error(
        project_candidate(
            &mesh,
            &pair,
            ContactCandidate {
                slave_node: 99,
                master_facet: 0,
            },
        ),
        "slave node",
    );
    assert_mesh_error(
        project_candidate(
            &mesh,
            &pair,
            ContactCandidate {
                slave_node: 4,
                master_facet: 9,
            },
        ),
        "master facet",
    );
}

#[test]
fn three_d_quad4_extraction_projection_edge_and_corner_cases() {
    let mesh = hex_mesh_with_extra_nodes(&[
        [0.25, 0.25, 1.0],  // 8: interior coincident
        [0.25, 0.25, 0.99], // 9: interior penetration
        [0.25, 0.25, 1.02], // 10: interior separation
        [0.5, -0.1, 1.0],   // 11: outside across edge y = 0
        [-0.1, -0.1, 1.0],  // 12: outside corner (0, 0, 1)
        [-0.1, 0.5, 1.0],   // 13: outside across edge x = 0
        [0.5, -0.1, 1.03],  // 14: clamped edge with gap
    ]);
    let topology = mesh.topology().unwrap();
    let pair = extract_contact_pair_geometry(&topology, 6, 5).unwrap();

    assert_eq!(pair.dim, 3);
    assert_eq!(pair.master_facets.len(), 1);
    let facet = &pair.master_facets[0];
    assert_eq!(facet.boundary_cell, 1);
    assert_eq!(facet.owner_cell, 0);
    assert_eq!(facet.cell_type, CellType::Quad4);
    assert_eq!(facet.nodes, vec![4, 5, 6, 7]);
    assert_vec3(facet.normal, [0.0, 0.0, 1.0]);
    assert_abs_diff_eq!(facet.characteristic_size, 1.0, epsilon = 1e-12);
    assert_vec3(facet.aabb.min, [0.0, 0.0, 1.0]);
    assert_vec3(facet.aabb.max, [1.0, 1.0, 1.0]);
    assert_eq!(pair.slave_nodes, vec![0, 1, 2, 3]);

    let interior = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 8,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(interior.closest_point, [0.25, 0.25, 1.0]);
    assert_weights(&interior.master_weights, &[0.5625, 0.1875, 0.0625, 0.1875]);
    assert_vec3(interior.normal, [0.0, 0.0, 1.0]);
    assert_abs_diff_eq!(interior.gap, 0.0, epsilon = 1e-12);
    assert_eq!(interior.location, ProjectionLocation::Interior);

    let penetrating = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 9,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_abs_diff_eq!(penetrating.gap, -0.01, epsilon = 1e-12);
    assert_abs_diff_eq!(penetrating.penetration(), 0.01, epsilon = 1e-12);
    assert_eq!(penetrating.location, ProjectionLocation::Interior);

    let separated = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 10,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_abs_diff_eq!(separated.gap, 0.02, epsilon = 1e-12);
    assert_abs_diff_eq!(separated.penetration(), 0.0, epsilon = 1e-12);

    let edge = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 11,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(edge.closest_point, [0.5, 0.0, 1.0]);
    assert_weights(&edge.master_weights, &[0.5, 0.5, 0.0, 0.0]);
    assert_abs_diff_eq!(edge.gap, 0.0, epsilon = 1e-12);
    assert_eq!(edge.location, ProjectionLocation::Edge);

    let corner = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 12,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(corner.closest_point, [0.0, 0.0, 1.0]);
    assert_weights(&corner.master_weights, &[1.0, 0.0, 0.0, 0.0]);
    assert_eq!(corner.location, ProjectionLocation::Vertex);

    let other_edge = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 13,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(other_edge.closest_point, [0.0, 0.5, 1.0]);
    assert_weights(&other_edge.master_weights, &[0.5, 0.0, 0.0, 0.5]);
    assert_eq!(other_edge.location, ProjectionLocation::Edge);

    let offset_edge = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 14,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(offset_edge.closest_point, [0.5, 0.0, 1.0]);
    assert_weights(&offset_edge.master_weights, &[0.5, 0.5, 0.0, 0.0]);
    assert_abs_diff_eq!(offset_edge.gap, 0.03, epsilon = 1e-12);
    assert_eq!(offset_edge.location, ProjectionLocation::Edge);

    // Reversing the boundary face cell does not change the owner-derived normal.
    let mut reversed = mesh.clone();
    reversed.cells[1].nodes.reverse();
    let reversed_topo = reversed.topology().unwrap();
    let reversed_pair = extract_contact_pair_geometry(&reversed_topo, 6, 5).unwrap();
    assert_vec3(reversed_pair.master_facets[0].normal, [0.0, 0.0, 1.0]);
    assert_eq!(reversed_pair.master_facets[0].nodes, vec![4, 5, 6, 7]);
}

#[test]
fn three_d_tri3_extraction_and_clamped_triangle_projection() {
    let mesh = tet_mesh_with_extra_nodes(&[
        [0.3, 0.1, 0.0],   // 4: interior coincident
        [0.3, 0.1, 0.01],  // 5: interior penetration (normal -z)
        [0.3, 0.1, -0.01], // 6: interior separation
        [0.5, -0.1, 0.0],  // 7: edge y = 0
        [-0.1, -0.1, 0.0], // 8: vertex 0
        [0.7, 0.7, 0.0],   // 9: hypotenuse edge x + y = 1
        [1.1, -0.1, 0.0],  // 10: vertex 1
    ]);
    let topology = mesh.topology().unwrap();
    let pair = extract_contact_pair_geometry(&topology, 1, 2).unwrap();

    assert_eq!(pair.master_facets.len(), 1);
    let facet = &pair.master_facets[0];
    assert_eq!(facet.boundary_cell, 1);
    assert_eq!(facet.owner_cell, 0);
    assert_eq!(facet.cell_type, CellType::Tri3);
    assert_eq!(facet.nodes, vec![0, 2, 1]);
    assert_vec3(facet.normal, [0.0, 0.0, -1.0]);
    assert_abs_diff_eq!(facet.characteristic_size, 0.5_f64.sqrt(), epsilon = 1e-12);
    assert_eq!(pair.slave_nodes, vec![1, 2, 3]);

    let interior = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 4,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(interior.closest_point, [0.3, 0.1, 0.0]);
    assert_weights(&interior.master_weights, &[0.6, 0.1, 0.3]);
    assert_vec3(interior.normal, [0.0, 0.0, -1.0]);
    assert_abs_diff_eq!(interior.gap, 0.0, epsilon = 1e-12);
    assert_eq!(interior.location, ProjectionLocation::Interior);

    let penetrating = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 5,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_abs_diff_eq!(penetrating.gap, -0.01, epsilon = 1e-12);
    assert_abs_diff_eq!(penetrating.penetration(), 0.01, epsilon = 1e-12);

    let separated = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 6,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_abs_diff_eq!(separated.gap, 0.01, epsilon = 1e-12);
    assert_abs_diff_eq!(separated.penetration(), 0.0, epsilon = 1e-12);

    let edge = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 7,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(edge.closest_point, [0.5, 0.0, 0.0]);
    assert_weights(&edge.master_weights, &[0.5, 0.0, 0.5]);
    assert_abs_diff_eq!(edge.gap, 0.0, epsilon = 1e-12);
    assert_eq!(edge.location, ProjectionLocation::Edge);

    let vertex = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 8,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(vertex.closest_point, [0.0, 0.0, 0.0]);
    assert_weights(&vertex.master_weights, &[1.0, 0.0, 0.0]);
    assert_eq!(vertex.location, ProjectionLocation::Vertex);

    let hypotenuse = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 9,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(hypotenuse.closest_point, [0.5, 0.5, 0.0]);
    assert_weights(&hypotenuse.master_weights, &[0.0, 0.5, 0.5]);
    assert_eq!(hypotenuse.location, ProjectionLocation::Edge);

    let other_vertex = project_candidate(
        &mesh,
        &pair,
        ContactCandidate {
            slave_node: 10,
            master_facet: 0,
        },
    )
    .unwrap();
    assert_vec3(other_vertex.closest_point, [1.0, 0.0, 0.0]);
    assert_weights(&other_vertex.master_weights, &[0.0, 0.0, 1.0]);
    assert_eq!(other_vertex.location, ProjectionLocation::Vertex);
}

#[test]
fn broad_phase_honours_default_margin_with_overlap_and_near_miss_fixtures() {
    let mesh = two_d_mesh_with_extra_nodes(&[
        [0.5, 1.0, 0.0],        // 4: overlap with the master AABB
        [0.5, 1.0005, 0.0],     // 5: inside default margin (1e-3 * size)
        [0.5, 1.002, 0.0],      // 6: near miss outside margin
        [-0.0005, 0.9995, 0.0], // 7: inside expanded corner
        [-0.002, 1.0, 0.0],     // 8: near miss outside -x
        [1.0005, 1.0005, 0.0],  // 9: inside expanded +x/+y corner
        [1.002, 1.0, 0.0],      // 10: near miss outside +x
    ]);
    let topology = mesh.topology().unwrap();
    let mut pair = extract_contact_pair_geometry(&topology, 3, 1).unwrap();
    pair.slave_nodes = vec![4, 5, 6, 7, 8, 9, 10];

    let candidates = broad_phase_candidates(&mesh, &pair).unwrap();
    assert_eq!(
        candidates,
        vec![
            ContactCandidate {
                slave_node: 4,
                master_facet: 0,
            },
            ContactCandidate {
                slave_node: 5,
                master_facet: 0,
            },
            ContactCandidate {
                slave_node: 7,
                master_facet: 0,
            },
            ContactCandidate {
                slave_node: 9,
                master_facet: 0,
            },
        ]
    );
    assert_eq!(
        candidates,
        brute_force_candidates(&mesh, &pair, CONTACT_SEARCH_MARGIN_FACTOR)
    );

    // Zero margin keeps only exact AABB overlap (inclusive bounds).
    assert_eq!(
        broad_phase_candidates_with_margin_factor(&mesh, &pair, 0.0).unwrap(),
        vec![ContactCandidate {
            slave_node: 4,
            master_facet: 0,
        }]
    );

    // A documented override factor captures the near-miss nodes as well.
    let wide = broad_phase_candidates_with_margin_factor(&mesh, &pair, 0.005).unwrap();
    assert_eq!(wide.len(), 7);
    assert_eq!(wide, brute_force_candidates(&mesh, &pair, 0.005));

    for bad in [-0.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            broad_phase_candidates_with_margin_factor(&mesh, &pair, bad),
            Err(FemError::Config(_))
        ));
    }
}

#[test]
fn broad_phase_matches_brute_force_with_deterministic_ordering_2d_and_3d() {
    let mut mesh_2d = structured_quad(4, 2, 4.0, 2.0, false);
    mesh_2d.nodes.extend([
        [0.5, 2.0, 0.0],
        [1.0, 2.0002, 0.0],
        [1.5, 2.0015, 0.0],
        [2.0, 2.0, 0.0],
        [2.5, 1.9995, 0.0],
        [3.5, 2.002, 0.0],
    ]);
    let topo_2d = mesh_2d.topology().unwrap();
    let mut pair_2d = extract_contact_pair_geometry(&topo_2d, 3, 1).unwrap();
    assert_eq!(pair_2d.master_facets.len(), 4);
    pair_2d.slave_nodes = (0..mesh_2d.nodes.len()).collect();

    for factor in [0.0, CONTACT_SEARCH_MARGIN_FACTOR, 0.005, 0.05] {
        let candidates =
            broad_phase_candidates_with_margin_factor(&mesh_2d, &pair_2d, factor).unwrap();
        assert_eq!(
            candidates,
            brute_force_candidates(&mesh_2d, &pair_2d, factor),
            "2D parity failed for factor {factor}"
        );
        assert!(candidates.windows(2).all(|w| w[0] < w[1]));
    }
    assert_eq!(
        broad_phase_candidates(&mesh_2d, &pair_2d).unwrap(),
        brute_force_candidates(&mesh_2d, &pair_2d, CONTACT_SEARCH_MARGIN_FACTOR)
    );

    // Shared master-edge boundary: top node (1, 2) is index 11 and lies on
    // the two top master facets spanning x in [0, 1] and [1, 2]. Top boundary
    // cells are emitted in reverse x order, so these are facets 3 and 2.
    let corner_candidates: Vec<_> =
        broad_phase_candidates_with_margin_factor(&mesh_2d, &pair_2d, 0.0)
            .unwrap()
            .into_iter()
            .filter(|c| c.slave_node == 11)
            .collect();
    assert_eq!(
        corner_candidates,
        vec![
            ContactCandidate {
                slave_node: 11,
                master_facet: 2,
            },
            ContactCandidate {
                slave_node: 11,
                master_facet: 3,
            }
        ]
    );

    let mut mesh_3d = structured_hex(2, 2, 1, 2.0, 2.0, 1.0, false);
    mesh_3d
        .nodes
        .extend([[0.5, 0.5, 1.0], [1.0, 1.0, 1.0005], [1.5, 1.5, 1.002]]);
    let topo_3d = mesh_3d.topology().unwrap();
    let mut pair_3d = extract_contact_pair_geometry(&topo_3d, 6, 5).unwrap();
    assert_eq!(pair_3d.master_facets.len(), 4);
    pair_3d.slave_nodes = (0..mesh_3d.nodes.len()).collect();
    for factor in [0.0, CONTACT_SEARCH_MARGIN_FACTOR, 0.01] {
        let candidates =
            broad_phase_candidates_with_margin_factor(&mesh_3d, &pair_3d, factor).unwrap();
        assert_eq!(
            candidates,
            brute_force_candidates(&mesh_3d, &pair_3d, factor),
            "3D parity failed for factor {factor}"
        );
        assert!(candidates.windows(2).all(|w| w[0] < w[1]));
    }
    assert_eq!(
        broad_phase_candidates(&mesh_3d, &pair_3d).unwrap(),
        brute_force_candidates(&mesh_3d, &pair_3d, CONTACT_SEARCH_MARGIN_FACTOR)
    );
}

#[test]
fn multiple_explicit_pairs_are_independent_and_deterministic() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let topology = mesh.topology().unwrap();

    let top_bottom = extract_contact_pair_geometry(&topology, 3, 1).unwrap();
    let right_left = extract_contact_pair_geometry(&topology, 2, 4).unwrap();

    assert_eq!(top_bottom.master_facets.len(), 2);
    assert_eq!(right_left.master_facets.len(), 2);
    for facet in &top_bottom.master_facets {
        assert_vec3(facet.normal, [0.0, 1.0, 0.0]);
    }
    for facet in &right_left.master_facets {
        assert_vec3(facet.normal, [1.0, 0.0, 0.0]);
    }
    assert_eq!(top_bottom.slave_nodes, vec![0, 1, 2]);
    assert_eq!(right_left.slave_nodes, vec![0, 3, 6]);
    assert_eq!(
        extract_contact_pair_geometry(&topology, 3, 1).unwrap(),
        top_bottom
    );
    assert_eq!(
        extract_contact_pair_geometry(&topology, 2, 4).unwrap(),
        right_left
    );
}

#[test]
fn malformed_meshes_return_structured_errors() {
    // Missing owner orientation: master edge is not a face of any domain cell.
    let missing_owner_mesh = Mesh {
        dim: 2,
        nodes: vec![
            [0.5, 0.5, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Quad4,
                nodes: vec![1, 2, 3, 4],
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Line2,
                nodes: vec![0, 1],
                physical_tag: Some(3),
            },
            Cell {
                id: 3,
                cell_type: CellType::Line2,
                nodes: vec![4, 1],
                physical_tag: Some(1),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 1,
                tag: 1,
                name: None,
            },
            PhysicalGroup {
                dimension: 1,
                tag: 3,
                name: None,
            },
            PhysicalGroup {
                dimension: 2,
                tag: 10,
                name: None,
            },
        ],
    };
    let topo = missing_owner_mesh.topology().unwrap();
    assert_mesh_error(
        extract_contact_pair_geometry(&topo, 3, 1),
        "no owning domain cell",
    );

    // Ambiguous owner: a shared interior edge cannot provide a unique outward
    // orientation.
    let mut ambiguous = structured_quad(2, 1, 2.0, 1.0, false);
    ambiguous.cells.push(Cell {
        id: 99,
        cell_type: CellType::Line2,
        nodes: vec![1, 4],
        physical_tag: Some(9),
    });
    ambiguous.physical_groups.push(PhysicalGroup {
        dimension: 1,
        tag: 9,
        name: Some("interface".into()),
    });
    let ambiguous_topo = ambiguous.topology().unwrap();
    assert_mesh_error(
        extract_contact_pair_geometry(&ambiguous_topo, 9, 1),
        "ambiguous",
    );

    // Degenerate master edge geometry.
    let degenerate = Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Quad4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Line2,
                nodes: vec![2, 3],
                physical_tag: Some(3),
            },
            Cell {
                id: 3,
                cell_type: CellType::Line2,
                nodes: vec![0, 1],
                physical_tag: Some(1),
            },
        ],
        physical_groups: vec![
            PhysicalGroup {
                dimension: 1,
                tag: 1,
                name: None,
            },
            PhysicalGroup {
                dimension: 1,
                tag: 3,
                name: None,
            },
            PhysicalGroup {
                dimension: 2,
                tag: 10,
                name: None,
            },
        ],
    };
    let degenerate_topo = degenerate.topology().unwrap();
    assert_mesh_error(
        extract_contact_pair_geometry(&degenerate_topo, 3, 1),
        "degenerate",
    );

    // Non-finite master node coordinate.
    let mut non_finite = two_d_mesh_with_extra_nodes(&[]);
    non_finite.nodes[2][1] = f64::NAN;
    let non_finite_topo = non_finite.topology().unwrap();
    assert_mesh_error(
        extract_contact_pair_geometry(&non_finite_topo, 3, 1),
        "non-finite",
    );

    // Duplicate master boundary cell referencing the same face.
    let mut duplicate = two_d_mesh_with_extra_nodes(&[]);
    duplicate.cells.push(Cell {
        id: 4,
        cell_type: CellType::Line2,
        nodes: vec![2, 3],
        physical_tag: Some(3),
    });
    let duplicate_topo = duplicate.topology().unwrap();
    assert_mesh_error(
        extract_contact_pair_geometry(&duplicate_topo, 3, 1),
        "duplicate",
    );

    // Malformed boundary connectivity is rejected as a structured mesh error.
    let mut malformed = two_d_mesh_with_extra_nodes(&[]);
    malformed.cells[1].nodes = vec![2];
    assert_mesh_error(malformed.topology(), "expected 2 nodes");
}
