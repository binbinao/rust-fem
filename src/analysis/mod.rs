use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::assembly::{NodalForce, SurfaceTraction, SystemResult, assemble_and_solve};
use crate::element::{element_field_at, element_for_cell};
use crate::error::FemError;
use crate::io::config::{CaseConfig, DirichletSpec};
use crate::io::vtu::write_vtu;
use crate::material::{ElasticityKind, LinearElastic, von_mises_stress};
use crate::mesh::{CellType, Mesh};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalysisReport {
    pub n_nodes: usize,
    pub n_elements: usize,
    pub n_total_dof: usize,
    pub n_free_dof: usize,
    pub relative_residual: f64,
    pub equilibrium_rel_error: f64,
    pub max_displacement_norm: f64,
    pub reaction_sum: [f64; 3],
}

/// Build deduplicated, sorted `(node, component, value)` Dirichlet tuples from specs.
pub fn build_dirichlet_dofs(
    mesh: &Mesh,
    specs: &[DirichletSpec],
) -> Result<Vec<(usize, usize, f64)>, FemError> {
    if mesh.dim == 0 {
        return Err(FemError::Config("mesh dimension must be positive".into()));
    }

    let mut dedup: BTreeMap<(usize, usize), f64> = BTreeMap::new();

    for spec in specs {
        if spec.group.is_some() == spec.node.is_some() {
            return Err(FemError::Config(
                "Dirichlet spec must specify exactly one of 'group' or 'node'".into(),
            ));
        }
        if spec.components.is_empty() {
            return Err(FemError::Config(
                "Dirichlet 'components' must be non-empty".into(),
            ));
        }
        for &comp in &spec.components {
            if comp >= mesh.dim {
                return Err(FemError::Config(format!(
                    "Dirichlet component {comp} out of bounds for mesh.dim = {}",
                    mesh.dim
                )));
            }
        }
        let value = spec.value.unwrap_or(0.0);
        if !value.is_finite() {
            return Err(FemError::Config(format!(
                "Dirichlet value must be finite, got {value}"
            )));
        }

        let nodes: BTreeSet<usize> = if let Some(node) = spec.node {
            if node >= mesh.nodes.len() {
                return Err(FemError::Config(format!(
                    "Dirichlet node {node} out of bounds (n_nodes = {})",
                    mesh.nodes.len()
                )));
            }
            BTreeSet::from([node])
        } else {
            let group_name = spec.group.as_deref().unwrap();
            let mut node_set = BTreeSet::new();

            // 1. Standard (dim - 1) physical group lookup by name or numeric tag.
            if let Ok(tag) = mesh.find_physical_tag(mesh.dim - 1, group_name) {
                for cell in &mesh.cells {
                    if cell.cell_type.dim() == mesh.dim - 1 && cell.physical_tag == Some(tag) {
                        node_set.extend(cell.nodes.iter().copied());
                    }
                }
            }

            // 2. Named physical groups across non-domain dimensions (e.g. 0D point sets).
            let matching_tags: BTreeSet<(usize, i32)> = mesh
                .physical_groups
                .iter()
                .filter(|g| g.name.as_deref() == Some(group_name))
                .map(|g| (g.dimension, g.tag))
                .collect();
            for cell in &mesh.cells {
                if cell.cell_type.dim() >= mesh.dim {
                    continue;
                }
                if let Some(tag) = cell.physical_tag
                    && matching_tags.contains(&(cell.cell_type.dim(), tag))
                {
                    node_set.extend(cell.nodes.iter().copied());
                }
            }

            // 3. Numeric tag string fallback on non-domain cells.
            if let Ok(parsed_tag) = group_name.trim().parse::<i32>() {
                for cell in &mesh.cells {
                    if cell.cell_type.dim() < mesh.dim && cell.physical_tag == Some(parsed_tag) {
                        node_set.extend(cell.nodes.iter().copied());
                    }
                }
            }

            if node_set.is_empty() {
                return Err(FemError::Config(format!(
                    "no nodes found for Dirichlet physical group '{group_name}'"
                )));
            }
            node_set
        };

        for node in nodes {
            for &comp in &spec.components {
                if let Some(&prev) = dedup.get(&(node, comp)) {
                    let tol = 1e-12 * prev.abs().max(value.abs()).max(1.0);
                    if (prev - value).abs() > tol {
                        return Err(FemError::ConflictingConstraint {
                            dof: node * mesh.dim + comp,
                            v1: prev,
                            v2: value,
                        });
                    }
                }
                dedup.entry((node, comp)).or_insert(value);
            }
        }
    }

    Ok(dedup
        .into_iter()
        .map(|((node, comp), value)| (node, comp, value))
        .collect())
}

/// Compute integrated surface traction resultant `[Fx, Fy, Fz]` on boundary faces/edges.
fn traction_resultant(mesh: &Mesh, tractions: &[SurfaceTraction]) -> Result<[f64; 3], FemError> {
    let mut f_tot = [0.0_f64; 3];

    for st in tractions {
        let tag = mesh.find_physical_tag(mesh.dim - 1, &st.physical_name_or_tag)?;
        let bcells = mesh.boundary_cells(tag)?;
        for cell in bcells {
            match (mesh.dim, cell.cell_type) {
                (2, CellType::Line2) => {
                    let x0 = mesh.nodes[cell.nodes[0]];
                    let x1 = mesh.nodes[cell.nodes[1]];
                    let l = ((x1[0] - x0[0]).powi(2) + (x1[1] - x0[1]).powi(2)).sqrt();
                    for (f, &t) in f_tot.iter_mut().zip(st.traction.iter()) {
                        *f += t * l;
                    }
                }
                (3, CellType::Tri3) | (3, CellType::Quad4) => {
                    let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
                    let area = match cell.cell_type {
                        CellType::Tri3 => {
                            let u = [
                                coords[1][0] - coords[0][0],
                                coords[1][1] - coords[0][1],
                                coords[1][2] - coords[0][2],
                            ];
                            let v = [
                                coords[2][0] - coords[0][0],
                                coords[2][1] - coords[0][1],
                                coords[2][2] - coords[0][2],
                            ];
                            let cx = u[1] * v[2] - u[2] * v[1];
                            let cy = u[2] * v[0] - u[0] * v[2];
                            let cz = u[0] * v[1] - u[1] * v[0];
                            0.5 * (cx * cx + cy * cy + cz * cz).sqrt()
                        }
                        CellType::Quad4 => {
                            let mut area = 0.0;
                            let xi_g = 1.0 / 3.0_f64.sqrt();
                            for (xi, eta) in
                                [(-xi_g, -xi_g), (xi_g, -xi_g), (xi_g, xi_g), (-xi_g, xi_g)]
                            {
                                let dn = [
                                    [-0.25 * (1.0 - eta), -0.25 * (1.0 - xi)],
                                    [0.25 * (1.0 - eta), -0.25 * (1.0 + xi)],
                                    [0.25 * (1.0 + eta), 0.25 * (1.0 + xi)],
                                    [-0.25 * (1.0 + eta), 0.25 * (1.0 - xi)],
                                ];
                                let mut j_s = [[0.0_f64; 2]; 3];
                                for a in 0..4 {
                                    for i in 0..3 {
                                        for j in 0..2 {
                                            j_s[i][j] += dn[a][j] * coords[a][i];
                                        }
                                    }
                                }
                                let g00 = j_s[0][0] * j_s[0][0]
                                    + j_s[1][0] * j_s[1][0]
                                    + j_s[2][0] * j_s[2][0];
                                let g01 = j_s[0][0] * j_s[0][1]
                                    + j_s[1][0] * j_s[1][1]
                                    + j_s[2][0] * j_s[2][1];
                                let g11 = j_s[0][1] * j_s[0][1]
                                    + j_s[1][1] * j_s[1][1]
                                    + j_s[2][1] * j_s[2][1];
                                area += (g00 * g11 - g01 * g01).max(0.0).sqrt();
                            }
                            area
                        }
                        _ => unreachable!(),
                    };
                    for (f, &t) in f_tot.iter_mut().zip(st.traction.iter()) {
                        *f += t * area;
                    }
                }
                _ => {}
            }
        }
    }

    Ok(f_tot)
}

fn compute_domain_volume(mesh: &Mesh, mat: &LinearElastic) -> Result<f64, FemError> {
    let mut vol = 0.0;
    for cell in mesh.domain_cells() {
        let elem = element_for_cell(cell.cell_type)?;
        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
        let resp = elem.compute(&coords, mat)?;
        for gp in &resp.gauss {
            vol += gp.weight * gp.det_j;
        }
    }
    Ok(vol)
}

/// Volume-weighted nodal von Mises stress extrapolated from Gauss points
/// (explicitly for visualization only).
fn compute_nodal_von_mises(
    mesh: &Mesh,
    mat: &LinearElastic,
    u_full: &[f64],
) -> Result<Vec<f64>, FemError> {
    let dim = mesh.dim;
    let mut vm_sum = vec![0.0_f64; mesh.nodes.len()];
    let mut w_sum = vec![0.0_f64; mesh.nodes.len()];

    for cell in mesh.domain_cells() {
        let elem = element_for_cell(cell.cell_type)?;
        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
        let mut u_e = Vec::with_capacity(cell.nodes.len() * dim);
        for &n in &cell.nodes {
            for c in 0..dim {
                u_e.push(u_full[n * dim + c]);
            }
        }
        let resp = elem.compute(&coords, mat)?;
        for gp in &resp.gauss {
            let (_, stress) =
                element_field_at(elem.as_ref(), &coords, &u_e, &gp.local_coords, mat)?;
            // 2D stress Voigt order is [sigma_xx, sigma_yy, tau_xy];
            // PlaneStrain sigma_zz = nu * (sigma_xx + sigma_yy) since eps_zz = 0.
            let vm = match mat.kind {
                ElasticityKind::PlaneStress => {
                    von_mises_stress(stress[0], stress[1], 0.0, stress[2], 0.0, 0.0)
                }
                ElasticityKind::PlaneStrain => {
                    let szz = mat.poisson_ratio * (stress[0] + stress[1]);
                    von_mises_stress(stress[0], stress[1], szz, stress[2], 0.0, 0.0)
                }
                ElasticityKind::ThreeDimensional => von_mises_stress(
                    stress[0], stress[1], stress[2], stress[3], stress[4], stress[5],
                ),
            };
            let fac = gp.weight * gp.det_j;
            for &node in &cell.nodes {
                vm_sum[node] += fac * vm;
                w_sum[node] += fac;
            }
        }
    }

    Ok(vm_sum
        .into_iter()
        .zip(w_sum)
        .map(|(s, w)| if w > 0.0 { s / w } else { 0.0 })
        .collect())
}

pub struct LinearStaticAnalysis;

impl LinearStaticAnalysis {
    pub fn run(mesh: &Mesh, cfg: &CaseConfig) -> Result<(SystemResult, AnalysisReport), FemError> {
        let mat = cfg.material()?;
        let dirichlet = build_dirichlet_dofs(mesh, &cfg.dirichlet)?;
        let nodal_forces: Vec<NodalForce> = cfg
            .nodal_forces
            .iter()
            .map(|nf| NodalForce {
                node: nf.node,
                force: nf.force,
            })
            .collect();
        let tractions: Vec<SurfaceTraction> = cfg
            .surface_tractions
            .iter()
            .map(|st| SurfaceTraction {
                physical_name_or_tag: st.group.clone(),
                traction: st.traction,
            })
            .collect();

        let res = assemble_and_solve(
            mesh,
            &mat,
            &dirichlet,
            &nodal_forces,
            &tractions,
            cfg.body_force,
        )?;

        let dim = mesh.dim;
        let n_nodes = mesh.nodes.len();
        let mut reaction_sum = [0.0_f64; 3];
        for node in 0..n_nodes {
            for (k, r) in reaction_sum.iter_mut().enumerate().take(dim) {
                *r += res.reaction_forces[node * dim + k];
            }
        }

        let mut f_total = traction_resultant(mesh, &tractions)?;
        for nf in &nodal_forces {
            for (f, &nf_val) in f_total.iter_mut().take(dim).zip(nf.force.iter()) {
                *f += nf_val;
            }
        }
        let domain_vol = compute_domain_volume(mesh, &mat)?;
        for (f, &bf) in f_total.iter_mut().take(dim).zip(cfg.body_force.iter()) {
            *f += bf * domain_vol;
        }

        let diff_norm = ((reaction_sum[0] + f_total[0]).powi(2)
            + (reaction_sum[1] + f_total[1]).powi(2)
            + (reaction_sum[2] + f_total[2]).powi(2))
        .sqrt();
        let f_norm = (f_total[0].powi(2) + f_total[1].powi(2) + f_total[2].powi(2))
            .sqrt()
            .max(1.0);
        let equilibrium_rel_error = diff_norm / f_norm;
        if !equilibrium_rel_error.is_finite() || equilibrium_rel_error >= 1e-10 {
            return Err(FemError::SolverFailed(
                "global force equilibrium check failed".into(),
            ));
        }

        let mut max_displacement_norm: f64 = 0.0;
        for node in 0..n_nodes {
            let mut norm_sq = 0.0;
            for k in 0..dim {
                norm_sq += res.u_full[node * dim + k].powi(2);
            }
            max_displacement_norm = max_displacement_norm.max(norm_sq.sqrt());
        }

        let report = AnalysisReport {
            n_nodes,
            n_elements: mesh.domain_cells().len(),
            n_total_dof: n_nodes * dim,
            n_free_dof: res.n_free,
            relative_residual: res.relative_residual,
            equilibrium_rel_error,
            max_displacement_norm,
            reaction_sum,
        };

        if let Some(out_path) = &cfg.output_vtu {
            let nodal_vm = compute_nodal_von_mises(mesh, &mat, &res.u_full)?;
            write_vtu(out_path, mesh, &res.u_full, Some(&nodal_vm))?;
        }

        if let Some(out_path) = &cfg.output_json {
            #[derive(Serialize)]
            struct JsonResultExport<'a> {
                u_full: &'a [f64],
                reaction_sum: [f64; 3],
                n_free_dof: usize,
            }
            let payload = JsonResultExport {
                u_full: &res.u_full,
                reaction_sum: report.reaction_sum,
                n_free_dof: report.n_free_dof,
            };
            let text = serde_json::to_string_pretty(&payload)
                .map_err(|e| FemError::Config(format!("failed to serialize result JSON: {e}")))?;
            if let Some(parent) = out_path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(out_path, text).map_err(|e| {
                FemError::Io(std::io::Error::new(
                    e.kind(),
                    format!("failed to write '{}': {e}", out_path.display()),
                ))
            })?;
        }

        Ok((res, report))
    }
}
