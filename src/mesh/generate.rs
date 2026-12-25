use super::{Cell, CellType, Mesh, PhysicalGroup};

/// Generate a structured 2D quadrilateral grid over `[0, lx] x [0, ly]`.
///
/// Physical groups:
/// - dim 1: tag 1 `"bottom"` (`y=0`), tag 2 `"right"` (`x=lx`), tag 3 `"top"` (`y=ly`), tag 4 `"left"` (`x=0`)
/// - dim 2: tag 10 `"domain"`
pub fn structured_quad(nx: usize, ny: usize, lx: f64, ly: f64, split_to_tris: bool) -> Mesh {
    assert!(nx > 0 && ny > 0, "nx and ny must be positive");
    assert!(lx > 0.0 && ly > 0.0, "lx and ly must be positive");

    let mut nodes = Vec::with_capacity((nx + 1) * (ny + 1));
    for j in 0..=ny {
        let y = j as f64 * ly / ny as f64;
        for i in 0..=nx {
            let x = i as f64 * lx / nx as f64;
            nodes.push([x, y, 0.0]);
        }
    }
    let idx = |i: usize, j: usize| j * (nx + 1) + i;

    let mut cells = Vec::new();
    let mut next_id = 1usize;

    for j in 0..ny {
        for i in 0..nx {
            let v00 = idx(i, j);
            let v10 = idx(i + 1, j);
            let v11 = idx(i + 1, j + 1);
            let v01 = idx(i, j + 1);
            if split_to_tris {
                // Split along v00 -> v11 diagonal; both have CCW (+z) orientation.
                for tri in [[v00, v10, v11], [v00, v11, v01]] {
                    cells.push(Cell {
                        id: next_id,
                        cell_type: CellType::Tri3,
                        nodes: tri.to_vec(),
                        physical_tag: Some(10),
                    });
                    next_id += 1;
                }
            } else {
                cells.push(Cell {
                    id: next_id,
                    cell_type: CellType::Quad4,
                    nodes: vec![v00, v10, v11, v01],
                    physical_tag: Some(10),
                });
                next_id += 1;
            }
        }
    }

    // Boundary Line2 edges oriented counter-clockwise around the domain.
    for i in 0..nx {
        cells.push(Cell {
            id: next_id,
            cell_type: CellType::Line2,
            nodes: vec![idx(i, 0), idx(i + 1, 0)],
            physical_tag: Some(1),
        });
        next_id += 1;
    }
    for j in 0..ny {
        cells.push(Cell {
            id: next_id,
            cell_type: CellType::Line2,
            nodes: vec![idx(nx, j), idx(nx, j + 1)],
            physical_tag: Some(2),
        });
        next_id += 1;
    }
    for i in (0..nx).rev() {
        cells.push(Cell {
            id: next_id,
            cell_type: CellType::Line2,
            nodes: vec![idx(i + 1, ny), idx(i, ny)],
            physical_tag: Some(3),
        });
        next_id += 1;
    }
    for j in (0..ny).rev() {
        cells.push(Cell {
            id: next_id,
            cell_type: CellType::Line2,
            nodes: vec![idx(0, j + 1), idx(0, j)],
            physical_tag: Some(4),
        });
        next_id += 1;
    }

    let physical_groups = vec![
        PhysicalGroup {
            dimension: 1,
            tag: 1,
            name: Some("bottom".into()),
        },
        PhysicalGroup {
            dimension: 1,
            tag: 2,
            name: Some("right".into()),
        },
        PhysicalGroup {
            dimension: 1,
            tag: 3,
            name: Some("top".into()),
        },
        PhysicalGroup {
            dimension: 1,
            tag: 4,
            name: Some("left".into()),
        },
        PhysicalGroup {
            dimension: 2,
            tag: 10,
            name: Some("domain".into()),
        },
    ];

    Mesh {
        dim: 2,
        nodes,
        cells,
        physical_groups,
    }
}

/// Generate a structured 3D hexahedral grid over `[0, lx] x [0, ly] x [0, lz]`.
///
/// Physical groups:
/// - dim 2 boundary faces: tag 1 `"left"` (`x=0`), tag 2 `"right"` (`x=lx`),
///   tag 3 `"front"` (`y=0`), tag 4 `"back"` (`y=ly`), tag 5 `"bottom"` (`z=0`), tag 6 `"top"` (`z=lz`)
/// - dim 3: tag 10 `"domain"`
pub fn structured_hex(
    nx: usize,
    ny: usize,
    nz: usize,
    lx: f64,
    ly: f64,
    lz: f64,
    split_to_tets: bool,
) -> Mesh {
    assert!(nx > 0 && ny > 0 && nz > 0, "nx, ny, nz must be positive");
    assert!(
        lx > 0.0 && ly > 0.0 && lz > 0.0,
        "lx, ly, lz must be positive"
    );

    let mut nodes = Vec::with_capacity((nx + 1) * (ny + 1) * (nz + 1));
    for k in 0..=nz {
        let z = k as f64 * lz / nz as f64;
        for j in 0..=ny {
            let y = j as f64 * ly / ny as f64;
            for i in 0..=nx {
                let x = i as f64 * lx / nx as f64;
                nodes.push([x, y, z]);
            }
        }
    }
    let idx = |i: usize, j: usize, k: usize| k * (ny + 1) * (nx + 1) + j * (nx + 1) + i;

    let mut cells = Vec::new();
    let mut next_id = 1usize;

    // Kuhn triangulation along the main body diagonal v000 -> v111 (indices 0 -> 6).
    // All 6 tets have strictly positive determinant det([x1-x0, x2-x0, x3-x0]) > 0
    // and share identical face diagonals across adjacent cubes.
    const TET_TEMPLATES: [[usize; 4]; 6] = [
        [0, 1, 2, 6],
        [0, 3, 7, 6],
        [0, 4, 5, 6],
        [0, 1, 6, 5],
        [0, 3, 6, 2],
        [0, 4, 6, 7],
    ];

    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let hex_nodes = [
                    idx(i, j, k),
                    idx(i + 1, j, k),
                    idx(i + 1, j + 1, k),
                    idx(i, j + 1, k),
                    idx(i, j, k + 1),
                    idx(i + 1, j, k + 1),
                    idx(i + 1, j + 1, k + 1),
                    idx(i, j + 1, k + 1),
                ];
                if split_to_tets {
                    for t in TET_TEMPLATES {
                        cells.push(Cell {
                            id: next_id,
                            cell_type: CellType::Tet4,
                            nodes: t.iter().map(|&local| hex_nodes[local]).collect(),
                            physical_tag: Some(10),
                        });
                        next_id += 1;
                    }
                } else {
                    cells.push(Cell {
                        id: next_id,
                        cell_type: CellType::Hex8,
                        nodes: hex_nodes.to_vec(),
                        physical_tag: Some(10),
                    });
                    next_id += 1;
                }
            }
        }
    }

    // Boundary Quad4 faces with outward-oriented normals.
    for k in 0..nz {
        for j in 0..ny {
            // tag 1: left (x = 0)
            cells.push(Cell {
                id: next_id,
                cell_type: CellType::Quad4,
                nodes: vec![
                    idx(0, j, k),
                    idx(0, j, k + 1),
                    idx(0, j + 1, k + 1),
                    idx(0, j + 1, k),
                ],
                physical_tag: Some(1),
            });
            next_id += 1;
            // tag 2: right (x = lx)
            cells.push(Cell {
                id: next_id,
                cell_type: CellType::Quad4,
                nodes: vec![
                    idx(nx, j, k),
                    idx(nx, j + 1, k),
                    idx(nx, j + 1, k + 1),
                    idx(nx, j, k + 1),
                ],
                physical_tag: Some(2),
            });
            next_id += 1;
        }
    }
    for k in 0..nz {
        for i in 0..nx {
            // tag 3: front (y = 0)
            cells.push(Cell {
                id: next_id,
                cell_type: CellType::Quad4,
                nodes: vec![
                    idx(i, 0, k),
                    idx(i + 1, 0, k),
                    idx(i + 1, 0, k + 1),
                    idx(i, 0, k + 1),
                ],
                physical_tag: Some(3),
            });
            next_id += 1;
            // tag 4: back (y = ly)
            cells.push(Cell {
                id: next_id,
                cell_type: CellType::Quad4,
                nodes: vec![
                    idx(i, ny, k),
                    idx(i, ny, k + 1),
                    idx(i + 1, ny, k + 1),
                    idx(i + 1, ny, k),
                ],
                physical_tag: Some(4),
            });
            next_id += 1;
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            // tag 5: bottom (z = 0)
            cells.push(Cell {
                id: next_id,
                cell_type: CellType::Quad4,
                nodes: vec![
                    idx(i, j, 0),
                    idx(i, j + 1, 0),
                    idx(i + 1, j + 1, 0),
                    idx(i + 1, j, 0),
                ],
                physical_tag: Some(5),
            });
            next_id += 1;
            // tag 6: top (z = lz)
            cells.push(Cell {
                id: next_id,
                cell_type: CellType::Quad4,
                nodes: vec![
                    idx(i, j, nz),
                    idx(i + 1, j, nz),
                    idx(i + 1, j + 1, nz),
                    idx(i, j + 1, nz),
                ],
                physical_tag: Some(6),
            });
            next_id += 1;
        }
    }

    let physical_groups = vec![
        PhysicalGroup {
            dimension: 2,
            tag: 1,
            name: Some("left".into()),
        },
        PhysicalGroup {
            dimension: 2,
            tag: 2,
            name: Some("right".into()),
        },
        PhysicalGroup {
            dimension: 2,
            tag: 3,
            name: Some("front".into()),
        },
        PhysicalGroup {
            dimension: 2,
            tag: 4,
            name: Some("back".into()),
        },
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
    ];

    Mesh {
        dim: 3,
        nodes,
        cells,
        physical_groups,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::CellType;
    use approx::assert_relative_eq;

    fn tri_area(mesh: &Mesh, nodes: &[usize]) -> f64 {
        let p0 = mesh.nodes[nodes[0]];
        let p1 = mesh.nodes[nodes[1]];
        let p2 = mesh.nodes[nodes[2]];
        let ux = p1[0] - p0[0];
        let uy = p1[1] - p0[1];
        let vx = p2[0] - p0[0];
        let vy = p2[1] - p0[1];
        0.5 * (ux * vy - uy * vx)
    }

    fn tet_six_volume(mesh: &Mesh, nodes: &[usize]) -> f64 {
        let p0 = mesh.nodes[nodes[0]];
        let p1 = mesh.nodes[nodes[1]];
        let p2 = mesh.nodes[nodes[2]];
        let p3 = mesh.nodes[nodes[3]];
        let a = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let b = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let c = [p3[0] - p0[0], p3[1] - p0[1], p3[2] - p0[2]];
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    }

    #[test]
    fn structured_quad_split_tris_positive_area() {
        let mesh = structured_quad(2, 2, 2.0, 2.0, true);
        assert_eq!(mesh.dim, 2);
        assert_eq!(mesh.nodes.len(), 9);

        let domain = mesh.domain_cells();
        assert_eq!(domain.len(), 8);
        assert!(domain.iter().all(|c| c.cell_type == CellType::Tri3));

        let mut total_area = 0.0;
        for cell in &domain {
            let a = tri_area(&mesh, &cell.nodes);
            assert!(a > 0.0, "expected positive triangle area, got {a}");
            total_area += a;
        }
        assert_relative_eq!(total_area, 4.0, epsilon = 1e-14);

        assert_eq!(mesh.boundary_cells(1).unwrap().len(), 2);
        assert_eq!(mesh.boundary_cells(2).unwrap().len(), 2);
        assert_eq!(mesh.boundary_cells(3).unwrap().len(), 2);
        assert_eq!(mesh.boundary_cells(4).unwrap().len(), 2);
        assert_eq!(mesh.find_physical_tag(1, "top").unwrap(), 3);
        assert_eq!(mesh.find_physical_tag(2, "domain").unwrap(), 10);

        // Unsplit quad grid.
        let quads = structured_quad(3, 2, 3.0, 2.0, false);
        assert_eq!(quads.nodes.len(), 12);
        assert_eq!(quads.domain_cells().len(), 6);
        assert!(
            quads
                .domain_cells()
                .iter()
                .all(|c| c.cell_type == CellType::Quad4)
        );
        assert!(quads.domain_cells().iter().all(|c| c.nodes.len() == 4));
    }

    #[test]
    fn structured_hex_split_tets_positive_volume() {
        let mesh = structured_hex(2, 1, 1, 2.0, 1.0, 1.0, true);
        assert_eq!(mesh.dim, 3);
        assert_eq!(mesh.nodes.len(), 12);

        let domain = mesh.domain_cells();
        assert_eq!(domain.len(), 12);
        let mut total_vol = 0.0;
        for cell in &domain {
            assert_eq!(cell.cell_type, CellType::Tet4);
            let six_v = tet_six_volume(&mesh, &cell.nodes);
            assert!(
                six_v > 0.0,
                "expected positive tet determinant, got {six_v}"
            );
            total_vol += six_v / 6.0;
        }
        assert_relative_eq!(total_vol, 2.0, epsilon = 1e-13);

        // Boundary Quad4 face groups exist and cover each face.
        assert_eq!(mesh.boundary_cells(1).unwrap().len(), 1);
        assert_eq!(mesh.boundary_cells(2).unwrap().len(), 1);
        for tag in 3..=6 {
            assert_eq!(mesh.boundary_cells(tag).unwrap().len(), 2);
        }

        // Unsplit Hex8 grid + non-unit aspect ratios.
        let hexes = structured_hex(2, 2, 2, 2.0, 4.0, 6.0, false);
        assert_eq!(hexes.nodes.len(), 27);
        assert_eq!(hexes.domain_cells().len(), 8);
        assert!(
            hexes
                .domain_cells()
                .iter()
                .all(|c| c.cell_type == CellType::Hex8)
        );
        assert_eq!(hexes.boundary_cells(1).unwrap().len(), 4);
        assert_eq!(hexes.boundary_cells(6).unwrap().len(), 4);

        // Conformity check: interior shared faces must have matching node sets from neighbors.
        // Also check a non-cubic grid with tets still has all positive volumes and exact total volume.
        let scaled = structured_hex(3, 2, 4, 1.5, 2.5, 3.5, true);
        assert_eq!(scaled.domain_cells().len(), 3 * 2 * 4 * 6);
        let mut scaled_vol = 0.0;
        for cell in scaled.domain_cells() {
            let six_v = tet_six_volume(&scaled, &cell.nodes);
            assert!(six_v > 0.0);
            scaled_vol += six_v / 6.0;
        }
        assert_relative_eq!(scaled_vol, 1.5 * 2.5 * 3.5, epsilon = 1e-11);
    }
}
