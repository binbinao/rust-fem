use std::path::Path;

use crate::element::shell_quad4::SHELL_DOF_PER_NODE;
use crate::error::FemError;
use crate::io::fs::write_text_file;
use crate::mesh::{Cell, CellType, Mesh};

fn vtk_cell_type(ct: CellType) -> u8 {
    match ct {
        CellType::Point => 1,
        CellType::Line2 => 3,
        CellType::Tri3 => 5,
        CellType::Quad4 => 9,
        CellType::Tet4 => 10,
        CellType::Hex8 => 12,
    }
}

/// Write an ASCII VTK XML UnstructuredGrid file for visualization.
///
/// Only domain cells (`mesh.domain_cells()`) are written so ParaView displays a
/// clean volume/surface domain without overlapping boundary edge/face elements.
/// VTK connectivity indices are **0-based** node indices; `offsets` are cumulative
/// vertex counts (1-based cumulative end positions).
pub fn write_vtu(
    path: &Path,
    mesh: &Mesh,
    u_full: &[f64],
    nodal_von_mises: Option<&[f64]>,
) -> Result<(), FemError> {
    write_vtu_with_fields(path, mesh, u_full, nodal_von_mises, None)
}

fn push_scalar_array(out: &mut String, name: &str, values: &[f64]) {
    out.push_str(&format!(
        "        <DataArray type=\"Float64\" Name=\"{name}\" NumberOfComponents=\"1\" format=\"ascii\">\n"
    ));
    for (i, &v) in values.iter().enumerate() {
        if i % 6 == 5 || i + 1 == values.len() {
            out.push_str(&format!("{v:.15e}\n"));
        } else {
            out.push_str(&format!("{v:.15e} "));
        }
    }
    out.push_str("        </DataArray>\n");
}

/// Write an ASCII VTU file with optional nodal von Mises and optional
/// equivalent plastic strain point fields.
pub fn write_vtu_with_fields(
    path: &Path,
    mesh: &Mesh,
    u_full: &[f64],
    nodal_von_mises: Option<&[f64]>,
    nodal_equivalent_plastic_strain: Option<&[f64]>,
) -> Result<(), FemError> {
    write_vtu_impl(
        path,
        mesh,
        u_full,
        nodal_von_mises,
        nodal_equivalent_plastic_strain,
        None,
        None,
    )
}

/// Write an ASCII VTU file carrying phase-field damage point data alongside
/// optional nodal von Mises values.
pub fn write_vtu_with_damage(
    path: &Path,
    mesh: &Mesh,
    u_full: &[f64],
    nodal_von_mises: Option<&[f64]>,
    nodal_damage: &[f64],
) -> Result<(), FemError> {
    write_vtu_impl(
        path,
        mesh,
        u_full,
        nodal_von_mises,
        None,
        Some(nodal_damage),
        None,
    )
}

/// Write an ASCII VTU file for a nonlinear/contact result with optional nodal
/// von Mises, equivalent plastic strain, and contact pressure point fields.
///
/// Field order is deterministic: `Displacement`, `NodalVonMises`,
/// `EquivalentPlasticStrain` (when present), and `ContactPressure` (when
/// present). Non-contact callers passing `None` produce the exact same output
/// as [`write_vtu_with_fields`].
pub fn write_vtu_with_contact_pressure(
    path: &Path,
    mesh: &Mesh,
    u_full: &[f64],
    nodal_von_mises: Option<&[f64]>,
    nodal_equivalent_plastic_strain: Option<&[f64]>,
    nodal_contact_pressure: Option<&[f64]>,
) -> Result<(), FemError> {
    write_vtu_impl(
        path,
        mesh,
        u_full,
        nodal_von_mises,
        nodal_equivalent_plastic_strain,
        None,
        nodal_contact_pressure,
    )
}

fn push_points_and_cells(out: &mut String, mesh: &Mesh, domain_cells: &[&Cell]) {
    out.push_str("      <Points>\n        <DataArray type=\"Float64\" NumberOfComponents=\"3\" format=\"ascii\">\n");
    for p in &mesh.nodes {
        out.push_str(&format!("{} {} {}\n", p[0], p[1], p[2]));
    }
    out.push_str("        </DataArray>\n      </Points>\n");

    // Cells (0-based connectivity, cumulative offsets)
    out.push_str("      <Cells>\n");
    out.push_str("        <DataArray type=\"Int32\" Name=\"connectivity\" format=\"ascii\">\n");
    for cell in domain_cells {
        let line: Vec<String> = cell.nodes.iter().map(|n| n.to_string()).collect();
        out.push_str(&line.join(" "));
        out.push('\n');
    }
    out.push_str("        </DataArray>\n");
    out.push_str("        <DataArray type=\"Int32\" Name=\"offsets\" format=\"ascii\">\n");
    let mut offset = 0usize;
    for cell in domain_cells {
        offset += cell.nodes.len();
        out.push_str(&format!("{offset}\n"));
    }
    out.push_str("        </DataArray>\n");
    out.push_str("        <DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">\n");
    for cell in domain_cells {
        out.push_str(&format!("{}\n", vtk_cell_type(cell.cell_type)));
    }
    out.push_str("        </DataArray>\n");
    out.push_str("      </Cells>\n");
}

/// Write an ASCII VTU file for a 6-DOF/node shell result with 3-component
/// `Displacement` and `Rotation` point data and no nodal von Mises/stress
/// resultant fields.
pub fn write_shell_vtu(path: &Path, mesh: &Mesh, u_full: &[f64]) -> Result<(), FemError> {
    let n_nodes = mesh.nodes.len();
    let expected = n_nodes * SHELL_DOF_PER_NODE;
    if u_full.len() != expected {
        return Err(FemError::Config(format!(
            "shell u_full length {} does not match 6 * n_nodes = {expected}",
            u_full.len()
        )));
    }
    let domain_cells = mesh.domain_cells();
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\"?>\n");
    out.push_str(
        "<VTKFile type=\"UnstructuredGrid\" version=\"0.1\" byte_order=\"LittleEndian\">\n",
    );
    out.push_str("  <UnstructuredGrid>\n");
    out.push_str(&format!(
        "    <Piece NumberOfPoints=\"{n_nodes}\" NumberOfCells=\"{}\">\n",
        domain_cells.len()
    ));
    out.push_str("      <PointData Vectors=\"Displacement\">\n");
    out.push_str("        <DataArray type=\"Float64\" Name=\"Displacement\" NumberOfComponents=\"3\" format=\"ascii\">\n");
    for node in 0..n_nodes {
        let base = node * SHELL_DOF_PER_NODE;
        out.push_str(&format!(
            "{:.15e} {:.15e} {:.15e}\n",
            u_full[base],
            u_full[base + 1],
            u_full[base + 2]
        ));
    }
    out.push_str("        </DataArray>\n");
    out.push_str("        <DataArray type=\"Float64\" Name=\"Rotation\" NumberOfComponents=\"3\" format=\"ascii\">\n");
    for node in 0..n_nodes {
        let base = node * SHELL_DOF_PER_NODE;
        out.push_str(&format!(
            "{:.15e} {:.15e} {:.15e}\n",
            u_full[base + 3],
            u_full[base + 4],
            u_full[base + 5]
        ));
    }
    out.push_str("        </DataArray>\n");
    out.push_str("      </PointData>\n");
    push_points_and_cells(&mut out, mesh, &domain_cells);
    out.push_str("    </Piece>\n  </UnstructuredGrid>\n</VTKFile>\n");
    write_text_file(path, &out)?;
    Ok(())
}

fn write_vtu_impl(
    path: &Path,
    mesh: &Mesh,
    u_full: &[f64],
    nodal_von_mises: Option<&[f64]>,
    nodal_equivalent_plastic_strain: Option<&[f64]>,
    nodal_damage: Option<&[f64]>,
    nodal_contact_pressure: Option<&[f64]>,
) -> Result<(), FemError> {
    let n_nodes = mesh.nodes.len();
    let dim = mesh.dim;
    if u_full.len() != n_nodes * dim {
        return Err(FemError::Config(format!(
            "u_full length {} does not match n_nodes*dim = {}",
            u_full.len(),
            n_nodes * dim
        )));
    }
    if let Some(vm) = nodal_von_mises
        && vm.len() != n_nodes
    {
        return Err(FemError::Config(format!(
            "nodal_von_mises length {} does not match n_nodes = {n_nodes}",
            vm.len()
        )));
    }
    if let Some(peeq) = nodal_equivalent_plastic_strain
        && peeq.len() != n_nodes
    {
        return Err(FemError::Config(format!(
            "nodal_equivalent_plastic_strain length {} does not match n_nodes = {n_nodes}",
            peeq.len()
        )));
    }
    if let Some(damage) = nodal_damage
        && damage.len() != n_nodes
    {
        return Err(FemError::Config(format!(
            "nodal_damage length {} does not match n_nodes = {n_nodes}",
            damage.len()
        )));
    }
    if let Some(pressure) = nodal_contact_pressure
        && pressure.len() != n_nodes
    {
        return Err(FemError::Config(format!(
            "nodal_contact_pressure length {} does not match n_nodes = {n_nodes}",
            pressure.len()
        )));
    }

    let domain_cells = mesh.domain_cells();
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\"?>\n");
    out.push_str(
        "<VTKFile type=\"UnstructuredGrid\" version=\"0.1\" byte_order=\"LittleEndian\">\n",
    );
    out.push_str("  <UnstructuredGrid>\n");
    out.push_str(&format!(
        "    <Piece NumberOfPoints=\"{n_nodes}\" NumberOfCells=\"{}\">\n",
        domain_cells.len()
    ));

    // PointData
    if nodal_von_mises.is_some() {
        out.push_str("      <PointData Scalars=\"NodalVonMises\" Vectors=\"Displacement\">\n");
    } else if nodal_equivalent_plastic_strain.is_some() {
        out.push_str(
            "      <PointData Scalars=\"EquivalentPlasticStrain\" Vectors=\"Displacement\">\n",
        );
    } else if nodal_damage.is_some() {
        out.push_str("      <PointData Scalars=\"Damage\" Vectors=\"Displacement\">\n");
    } else if nodal_contact_pressure.is_some() {
        out.push_str("      <PointData Scalars=\"ContactPressure\" Vectors=\"Displacement\">\n");
    } else {
        out.push_str("      <PointData Vectors=\"Displacement\">\n");
    }
    out.push_str("        <DataArray type=\"Float64\" Name=\"Displacement\" NumberOfComponents=\"3\" format=\"ascii\">\n");
    for node in 0..n_nodes {
        let ux = u_full[node * dim];
        let uy = if dim >= 2 {
            u_full[node * dim + 1]
        } else {
            0.0
        };
        let uz = if dim >= 3 {
            u_full[node * dim + 2]
        } else {
            0.0
        };
        out.push_str(&format!("{ux:.15e} {uy:.15e} {uz:.15e}\n"));
    }
    out.push_str("        </DataArray>\n");
    if let Some(vm) = nodal_von_mises {
        push_scalar_array(&mut out, "NodalVonMises", vm);
    }
    if let Some(peeq) = nodal_equivalent_plastic_strain {
        push_scalar_array(&mut out, "EquivalentPlasticStrain", peeq);
    }
    if let Some(damage) = nodal_damage {
        push_scalar_array(&mut out, "Damage", damage);
    }
    if let Some(pressure) = nodal_contact_pressure {
        push_scalar_array(&mut out, "ContactPressure", pressure);
    }
    out.push_str("      </PointData>\n");

    push_points_and_cells(&mut out, mesh, &domain_cells);
    out.push_str("    </Piece>\n  </UnstructuredGrid>\n</VTKFile>\n");
    write_text_file(path, &out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::structured_quad;

    #[test]
    fn write_vtu_emits_domain_cells_and_point_data() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let u = vec![0.0; mesh.nodes.len() * mesh.dim];
        let vm = vec![1.5; mesh.nodes.len()];
        let path =
            std::env::temp_dir().join(format!("rust-fem-vtu-unit-{}.vtu", std::process::id()));
        write_vtu(&path, &mesh, &u, Some(&vm)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("<VTKFile type=\"UnstructuredGrid\""));
        assert!(text.contains("Name=\"Displacement\""));
        assert!(text.contains("Name=\"NodalVonMises\""));
        assert!(text.contains("Name=\"connectivity\""));
        assert!(text.contains("Name=\"offsets\""));
        assert!(text.contains("Name=\"types\""));
        // Only 1 domain Quad4 cell despite 4 boundary Line2 cells.
        assert!(text.contains("NumberOfCells=\"1\""));
        assert!(write_vtu(&path, &mesh, &u[..2], Some(&vm)).is_err());
        assert!(write_vtu(&path, &mesh, &u, Some(&vm[..1])).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
