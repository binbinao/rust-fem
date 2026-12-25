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

                    // Gmsh point elements (type 15) are metadata-only; skip gracefully.
                    if type_code == 15 {
                        continue;
                    }
                    let cell_type = match type_code {
                        1 => CellType::Line2,
                        2 => CellType::Tri3,
                        3 => CellType::Quad4,
                        4 => CellType::Tet4,
                        5 => CellType::Hex8,
                        other => {
                            return Err(parse_err(format!(
                                "unsupported Gmsh element type {other} at element {elm_id}"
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

        // 3 Tri3 domain cells (types 1,2,3 have tags; point type 15 is skipped).
        let domain = mesh.domain_cells();
        assert_eq!(domain.len(), 3);
        assert!(domain.iter().all(|c| c.cell_type == CellType::Tri3));
        assert_eq!(domain[0].nodes, vec![0, 1, 2]);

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
}
