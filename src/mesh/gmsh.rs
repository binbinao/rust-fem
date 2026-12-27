use super::{Cell, CellType, Mesh, PhysicalGroup};
use crate::error::{FemError, FemResult};
use std::collections::HashMap;
use std::path::Path;

pub fn read_gmsh_22(path: &Path) -> Result<Mesh, FemError> {
    let text = std::fs::read_to_string(path)?;
    read_gmsh_22_str(&text)
}

fn parse_err(msg: impl Into<String>) -> FemError {
    FemError::GmshParse(msg.into())
}

fn unsupported_element_type_name(code: u32) -> &'static str {
    match code {
        6 => "Prism6 wedge: unsupported element type",
        7 => "Pyramid5: unsupported element type",
        8 => "Line3 second-order: unsupported element type",
        9 => "Tri6 second-order: unsupported element type",
        10 => "Quad9 second-order: unsupported element type",
        11 => "Tet10 second-order: unsupported element type",
        12 => "Hex27 second-order: unsupported element type",
        13 => "Prism18 second-order: unsupported element type",
        14 => "Pyramid14 second-order: unsupported element type",
        16 => "Quad8 second-order: unsupported element type",
        17 => "Hex20 second-order: unsupported element type",
        18 => "Prism15 second-order: unsupported element type",
        19 => "Pyramid13 second-order: unsupported element type",
        _ => "unknown/unsupported element type",
    }
}

fn next_nonempty<'a, I>(lines: &mut I) -> FemResult<&'a str>
where
    I: Iterator<Item = &'a str>,
{
    for line in lines.by_ref() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }
    Err(parse_err("unexpected end of file inside section"))
}

fn skip_block<'a, I>(section: &str, lines: &mut I) -> FemResult<()>
where
    I: Iterator<Item = &'a str>,
{
    let end_tag = format!("$End{section}");
    for line in lines.by_ref() {
        if line.trim() == end_tag {
            return Ok(());
        }
    }
    Err(parse_err(format!("missing closing tag {end_tag}")))
}

pub fn read_gmsh_22_str(text: &str) -> Result<Mesh, FemError> {
    let mut lines = text.lines();
    let mut saw_format = false;
    let mut physical_groups: Vec<PhysicalGroup> = Vec::new();
    let mut nodes: Vec<[f64; 3]> = Vec::new();
    let mut node_map: HashMap<usize, usize> = HashMap::new();
    let mut saw_nodes = false;
    let mut cells: Vec<Cell> = Vec::new();
    let mut saw_elements = false;

    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        match line {
            "$MeshFormat" => {
                let fmt_line = next_nonempty(&mut lines)?;
                let parts: Vec<&str> = fmt_line.split_whitespace().collect();
                if parts.len() < 2 {
                    return Err(parse_err(format!(
                        "malformed $MeshFormat line: '{fmt_line}'"
                    )));
                }
                let version: f64 = parts[0]
                    .parse()
                    .map_err(|_| parse_err(format!("invalid Gmsh version '{}'", parts[0])))?;
                if (version - 2.2).abs() > 1e-12 {
                    return Err(parse_err(format!(
                        "unsupported Gmsh version {version}; only 2.2 ASCII is supported"
                    )));
                }
                let file_type: u32 = parts[1]
                    .parse()
                    .map_err(|_| parse_err(format!("invalid file_type '{}'", parts[1])))?;
                if file_type != 0 {
                    return Err(parse_err(
                        "only ASCII Gmsh format (file_type = 0) is supported",
                    ));
                }
                skip_block("MeshFormat", &mut lines)?;
                saw_format = true;
            }
            "$PhysicalNames" => {
                let count: usize = next_nonempty(&mut lines)?
                    .parse()
                    .map_err(|_| parse_err("invalid $PhysicalNames count"))?;
                for _ in 0..count {
                    let entry = next_nonempty(&mut lines)?;
                    let mut tokens = entry.splitn(3, char::is_whitespace);
                    let dim_str = tokens
                        .next()
                        .ok_or_else(|| parse_err("missing physical dimension"))?;
                    let tag_str = tokens
                        .next()
                        .ok_or_else(|| parse_err("missing physical tag"))?;
                    let rest = tokens
                        .next()
                        .ok_or_else(|| parse_err("missing physical name"))?
                        .trim();
                    let dimension: usize = dim_str.parse().map_err(|_| {
                        parse_err(format!("invalid physical dimension '{dim_str}'"))
                    })?;
                    let tag: i32 = tag_str
                        .parse()
                        .map_err(|_| parse_err(format!("invalid physical tag '{tag_str}'")))?;
                    let name = if rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2 {
                        rest[1..rest.len() - 1].to_string()
                    } else {
                        return Err(parse_err(format!("physical name must be quoted: '{rest}'")));
                    };
                    physical_groups.push(PhysicalGroup {
                        dimension,
                        tag,
                        name: Some(name),
                    });
                }
                skip_block("PhysicalNames", &mut lines)?;
            }
            "$Nodes" => {
                let count: usize = next_nonempty(&mut lines)?
                    .parse()
                    .map_err(|_| parse_err("invalid $Nodes count"))?;
                for _ in 0..count {
                    let row = next_nonempty(&mut lines)?;
                    let parts: Vec<&str> = row.split_whitespace().collect();
                    if parts.len() < 4 {
                        return Err(parse_err(format!("malformed node line: '{row}'")));
                    }
                    let ext_id: usize = parts[0]
                        .parse()
                        .map_err(|_| parse_err(format!("invalid node id '{}'", parts[0])))?;
                    if ext_id == 0 {
                        return Err(parse_err("Gmsh node IDs must be positive (>= 1)"));
                    }
                    if node_map.contains_key(&ext_id) {
                        return Err(parse_err(format!("duplicate node id {ext_id}")));
                    }
                    let x: f64 = parts[1]
                        .parse()
                        .map_err(|_| parse_err(format!("invalid x coordinate '{}'", parts[1])))?;
                    let y: f64 = parts[2]
                        .parse()
                        .map_err(|_| parse_err(format!("invalid y coordinate '{}'", parts[2])))?;
                    let z: f64 = parts[3]
                        .parse()
                        .map_err(|_| parse_err(format!("invalid z coordinate '{}'", parts[3])))?;
                    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                        return Err(parse_err(format!(
                            "node {ext_id} coordinates must be finite, got ({x}, {y}, {z})"
                        )));
                    }
                    let dense = nodes.len();
                    node_map.insert(ext_id, dense);
                    nodes.push([x, y, z]);
                }
                skip_block("Nodes", &mut lines)?;
                saw_nodes = true;
            }
            "$Elements" => {
                let count: usize = next_nonempty(&mut lines)?
                    .parse()
                    .map_err(|_| parse_err("invalid $Elements count"))?;
                for _ in 0..count {
                    let row = next_nonempty(&mut lines)?;
                    let parts: Vec<&str> = row.split_whitespace().collect();
                    if parts.len() < 3 {
                        return Err(parse_err(format!("malformed element line: '{row}'")));
                    }
                    let elm_id: usize = parts[0]
                        .parse()
                        .map_err(|_| parse_err(format!("invalid element id '{}'", parts[0])))?;
                    let type_code: u32 = parts[1]
                        .parse()
                        .map_err(|_| parse_err(format!("invalid element type '{}'", parts[1])))?;

                    let cell_type = match type_code {
                        15 => CellType::Point,
                        1 => CellType::Line2,
                        2 => CellType::Tri3,
                        3 => CellType::Quad4,
                        4 => CellType::Tet4,
                        5 => CellType::Hex8,
                        other => {
                            return Err(parse_err(format!(
                                "unsupported Gmsh element type {other} ({}) at element {elm_id}",
                                unsupported_element_type_name(other)
                            )));
                        }
                    };

                    let num_tags: usize = parts[2]
                        .parse()
                        .map_err(|_| parse_err(format!("invalid num_tags '{}'", parts[2])))?;
                    let data_start = 3 + num_tags;
                    if parts.len() < data_start + cell_type.node_count() {
                        return Err(parse_err(format!(
                            "element {elm_id} has {} tokens, expected at least {}",
                            parts.len(),
                            data_start + cell_type.node_count()
                        )));
                    }
                    let physical_tag = if num_tags > 0 {
                        Some(parts[3].parse::<i32>().map_err(|_| {
                            parse_err(format!("invalid physical tag '{}'", parts[3]))
                        })?)
                    } else {
                        None
                    };

                    let mut cell_nodes = Vec::with_capacity(cell_type.node_count());
                    for tok in &parts[data_start..data_start + cell_type.node_count()] {
                        let ext_id: usize = tok.parse().map_err(|_| {
                            parse_err(format!(
                                "invalid node reference '{tok}' in element {elm_id}"
                            ))
                        })?;
                        if ext_id == 0 {
                            return Err(parse_err(format!(
                                "element {elm_id} references node 0 (Gmsh IDs are 1-based)"
                            )));
                        }
                        let &dense = node_map.get(&ext_id).ok_or_else(|| {
                            parse_err(format!(
                                "element {elm_id} references nonexistent node id {ext_id}"
                            ))
                        })?;
                        cell_nodes.push(dense);
                    }

                    cells.push(Cell {
                        id: elm_id,
                        cell_type,
                        nodes: cell_nodes,
                        physical_tag,
                    });
                }
                skip_block("Elements", &mut lines)?;
                saw_elements = true;
            }
            other if other.starts_with('$') && !other.starts_with("$End") => {
                let section = &other[1..];
                skip_block(section, &mut lines)?;
            }
            other => {
                return Err(parse_err(format!(
                    "unexpected line outside section: '{other}'"
                )));
            }
        }
    }

    if !saw_format {
        return Err(parse_err("missing $MeshFormat section"));
    }
    if !saw_nodes {
        return Err(parse_err("missing $Nodes section"));
    }
    if !saw_elements {
        return Err(parse_err("missing $Elements section"));
    }

    let dim = cells
        .iter()
        .map(|c| c.cell_type.dim())
        .max()
        .or_else(|| physical_groups.iter().map(|g| g.dimension).max())
        .unwrap_or(2);

    if dim != 2 && dim != 3 {
        return Err(parse_err(format!(
            "mesh dimension {dim} is unsupported (expected 2 or 3)"
        )));
    }

    Ok(Mesh {
        dim,
        nodes,
        cells,
        physical_groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::CellType;

    const FIXTURE: &str = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
2
1 10 "TopEdge"
2 1 "Domain"
$EndPhysicalNames
$Nodes
4
10 0.0 0.0 0.0
25 1.0 0.0 0.0
40 1.0 1.0 0.0
99 0.0 1.0 0.0
$EndNodes
$Elements
7
1 1 2 10 1 10 25
2 1 2 10 1 25 40
3 2 2 1 1 10 25 40
4 2 2 1 1 10 40 99
5 1 0 40 99
6 2 3 1 5 2 10 25 99
7 15 2 20 1 10
$EndElements
$NodeData
1
"dummy"
1
0.0
3
0
1 0.0
$EndNodeData
"#;

    #[test]
    fn parses_gmsh_22_with_physical_names_and_tags() {
        let mesh = read_gmsh_22_str(FIXTURE).expect("valid Gmsh 2.2 mesh");
        assert_eq!(mesh.dim, 2);
        assert_eq!(mesh.nodes.len(), 4);
        // Non-contiguous Gmsh node IDs mapped to dense 0-based indices.
        assert_eq!(mesh.nodes[0], [0.0, 0.0, 0.0]);
        assert_eq!(mesh.nodes[1], [1.0, 0.0, 0.0]);
        assert_eq!(mesh.nodes[2], [1.0, 1.0, 0.0]);
        assert_eq!(mesh.nodes[3], [0.0, 1.0, 0.0]);

        assert_eq!(mesh.physical_groups.len(), 2);
        assert_eq!(mesh.physical_groups[0].dimension, 1);
        assert_eq!(mesh.physical_groups[0].tag, 10);
        assert_eq!(mesh.physical_groups[0].name.as_deref(), Some("TopEdge"));
        assert_eq!(mesh.physical_groups[1].dimension, 2);
        assert_eq!(mesh.physical_groups[1].tag, 1);
        assert_eq!(mesh.physical_groups[1].name.as_deref(), Some("Domain"));

        // 3 Tri3 domain cells (types 1,2,3 have tags; point type 15 is dimension 0, not domain).
        let domain = mesh.domain_cells();
        assert_eq!(domain.len(), 3);
        assert!(domain.iter().all(|c| c.cell_type == CellType::Tri3));
        assert_eq!(domain[0].nodes, vec![0, 1, 2]);

        // Gmsh type 15 point elements are parsed as CellType::Point with physical tag.
        assert!(mesh.cells.iter().any(|c| {
            c.id == 7
                && c.cell_type == CellType::Point
                && c.nodes == vec![0]
                && c.physical_tag == Some(20)
        }));

        // num_tags = 0 gives physical_tag = None; num_tags = 3 takes first tag.
        assert!(mesh.cells.iter().any(|c| {
            c.cell_type == CellType::Line2 && c.nodes == vec![2, 3] && c.physical_tag.is_none()
        }));
        assert!(mesh.cells.iter().any(|c| {
            c.cell_type == CellType::Tri3 && c.nodes == vec![0, 1, 3] && c.physical_tag == Some(1)
        }));

        let boundary = mesh.boundary_cells(10).expect("TopEdge boundary exists");
        assert_eq!(boundary.len(), 2);
        assert_eq!(boundary[0].nodes, vec![0, 1]);
        assert_eq!(boundary[1].nodes, vec![1, 2]);

        assert_eq!(mesh.find_physical_tag(2, "Domain").unwrap(), 1);
        assert_eq!(mesh.find_physical_tag(1, "TopEdge").unwrap(), 10);
        assert_eq!(mesh.find_physical_tag(2, "1").unwrap(), 1);
        assert!(mesh.find_physical_tag(2, "MissingName").is_err());
        // Tag 10 is a boundary tag; domain dimension 2 has only tag 1 declared.
        assert!(mesh.boundary_cells(1).is_err());
    }

    #[test]
    fn rejects_unsupported_gmsh_4_1_or_corrupt_indices() {
        let gmsh41 = FIXTURE.replace("2.2 0 8", "4.1 0 8");
        assert!(matches!(
            read_gmsh_22_str(&gmsh41),
            Err(FemError::GmshParse(_))
        ));

        // Out-of-bounds / nonexistent node ID 12345 referenced by a cell.
        let bad_node = FIXTURE.replace("1 1 2 10 1 10 25", "1 1 2 10 1 10 12345");
        assert!(matches!(
            read_gmsh_22_str(&bad_node),
            Err(FemError::GmshParse(_))
        ));

        // Node index 0 (Gmsh IDs are 1-based positive integers).
        let zero_node = FIXTURE.replace("1 1 2 10 1 10 25", "1 1 2 10 1 10 0");
        assert!(matches!(
            read_gmsh_22_str(&zero_node),
            Err(FemError::GmshParse(_))
        ));

        // Unsupported second-order Hex20 (Gmsh type code 8) must be rejected.
        let hex20 = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$Nodes
8
1 0 0 0
2 1 0 0
3 1 1 0
4 0 1 0
5 0 0 1
6 1 0 1
7 1 1 1
8 0 1 1
$EndNodes
$Elements
1
1 8 2 1 1 1 2 3 4 5 6 7 8
$EndElements
"#;
        assert!(matches!(
            read_gmsh_22_str(hex20),
            Err(FemError::GmshParse(_))
        ));
    }

    #[test]
    fn point_elements_and_non_finite_node_coords() {
        // Type 15 point elements must be parsed (not skipped) with physical tag and dense node index.
        let mesh = read_gmsh_22_str(FIXTURE).expect("valid mesh with type 15 point element");
        let pt = mesh
            .cells
            .iter()
            .find(|c| c.id == 7)
            .expect("element 7 (Gmsh type 15) must be parsed into a cell");
        assert_eq!(pt.cell_type.dim(), 0);
        assert_eq!(pt.nodes, vec![0]); // external node 10 -> dense 0
        assert_eq!(pt.physical_tag, Some(20));

        // Non-finite coordinates NaN, inf, -inf must be rejected with GmshParse.
        for bad in ["NaN", "inf", "-inf"] {
            let bad_mesh = FIXTURE.replace("10 0.0 0.0 0.0", &format!("10 {bad} 0.0 0.0"));
            assert!(
                matches!(read_gmsh_22_str(&bad_mesh), Err(FemError::GmshParse(_))),
                "expected GmshParse error for coordinate '{bad}'"
            );
        }
        // Non-finite coordinate inside a Point element's node must also be rejected.
        let bad_pt = FIXTURE.replace("40 1.0 1.0 0.0", "40 1.0 NaN 0.0");
        assert!(matches!(
            read_gmsh_22_str(&bad_pt),
            Err(FemError::GmshParse(_))
        ));
    }

    #[test]
    fn parses_tet4_and_hex8_gmsh_types_and_solves_tet4_traction() {
        // 1 Hex8 cube [1,2]x[0,1]x[0,1] and 1 Tet4 [0,0,0]-[1,0,0]-[0,1,0]-[0,0,1]
        // with positive orientation det([x1-x0, x2-x0, x3-x0]) > 0.
        let msh = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
2
2 6 "TopFace"
3 10 "Domain"
$EndPhysicalNames
$Nodes
12
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 0.0 1.0 0.0
4 0.0 0.0 1.0
5 1.0 1.0 0.0
6 1.0 1.0 1.0
7 2.0 0.0 0.0
8 2.0 1.0 0.0
9 2.0 0.0 1.0
10 1.0 0.0 1.0
11 2.0 1.0 1.0
12 1.5 0.5 0.5
$EndNodes
$Elements
8
1 4 2 10 10 1 2 3 4
2 5 2 10 10 2 7 8 5 10 9 11 6
3 2 2 6 6 4 6 3
4 3 2 6 6 6 11 9 10
5 2 2 6 6 4 10 6
6 2 2 6 6 6 10 9
7 4 2 10 10 2 5 8 7
8 15 2 99 1 12
$EndElements
"#;
        let mesh = read_gmsh_22_str(msh).unwrap();
        assert_eq!(mesh.dim, 3);
        let domain = mesh.domain_cells();
        assert_eq!(domain.len(), 3);
        assert_eq!(
            domain
                .iter()
                .filter(|c| c.cell_type == CellType::Tet4)
                .count(),
            2
        );
        assert_eq!(
            domain
                .iter()
                .filter(|c| c.cell_type == CellType::Hex8)
                .count(),
            1
        );
        let pts: Vec<_> = mesh
            .cells
            .iter()
            .filter(|c| c.cell_type.dim() == 0)
            .collect();
        assert_eq!(pts.len(), 1);
        assert_eq!(pts[0].physical_tag, Some(99));

        // End-to-end solve on a Tet4 mesh parsed from Gmsh (type 4 cells + Tri3 face traction).
        let tet_mesh = read_gmsh_22_str(
            r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
2
2 6 "Face234"
2 5 "Bottom"
3 10 "Domain"
$EndPhysicalNames
$Nodes
4
1 0.0 0.0 0.0
2 1.0 0.0 0.0
3 0.0 1.0 0.0
4 0.0 0.0 1.0
$EndNodes
$Elements
5
1 4 2 10 10 1 2 3 4
2 2 2 6 6 2 3 4
3 2 2 5 5 1 3 2
4 2 2 5 5 1 4 3
5 2 2 5 5 1 2 4
$EndElements
"#,
        )
        .unwrap();
        let mat = crate::material::LinearElastic::new(
            200e9,
            0.3,
            crate::material::ElasticityKind::ThreeDimensional,
        )
        .unwrap();
        // Non-redundant 3-2-1 minimal rigid-body constraints (no over-constraint of vertical traction).
        let dir = vec![
            (0, 0, 0.0),
            (0, 1, 0.0),
            (0, 2, 0.0),
            (1, 1, 0.0),
            (1, 2, 0.0),
            (2, 2, 0.0),
        ];
        let tr = [crate::assembly::SurfaceTraction {
            physical_name_or_tag: "Face234".into(),
            traction: [0.0, 0.0, 1000.0],
        }];
        let res =
            crate::assembly::assemble_and_solve(&tet_mesh, &mat, &dir, &[], &tr, [0.0, 0.0, 0.0])
                .unwrap();
        assert!(res.relative_residual < 1e-10);
        let fz_reac: f64 = res.reaction_forces.iter().skip(2).step_by(3).sum();
        // Face (2,3,4) has area sqrt(3)/2, traction z = 1000 -> F_z = 500*sqrt(3).
        approx::assert_relative_eq!(fz_reac, -500.0 * 3.0_f64.sqrt(), max_relative = 1e-10);
    }
}
