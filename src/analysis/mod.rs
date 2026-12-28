use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use nalgebra::DVector;

use crate::assembly::{
    NodalForce, SurfaceTraction, SystemResult, assemble_and_solve_with_topology,
};
use crate::error::FemError;
use crate::io::config::{CaseConfig, DirichletSpec};
use crate::io::{write_json_result, write_vtu_result};
use crate::material::{ConstitutiveModel, ElasticityKind, LinearElastic, von_mises_stress};
use crate::mesh::{CellType, Mesh, MeshTopology};
use crate::workspace::FemWorkspace;

mod nonlinear;
mod phase_field;
mod shell;
pub use nonlinear::{
    ContactLoadStepSummary, ContactSummary, LoadStepSummary, NonlinearAnalysisResult,
    NonlinearCliReport, NonlinearStaticAnalysis,
};
pub use phase_field::{
    PhaseFieldAnalysisResult, PhaseFieldCliReport, PhaseFieldLoadStepSummary,
    PhaseFieldStaticAnalysis,
};
pub use shell::{ShellCliReport, ShellStaticAnalysis};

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

#[derive(Debug, Clone, PartialEq)]
pub struct AnalysisResult {
    pub report: AnalysisReport,
    pub u_full: Vec<f64>,
    pub reaction_forces: Vec<f64>,
    pub nodal_von_mises: Vec<f64>,
}

/// Number of degrees of freedom per node for linear Quad4 MITC4 shell
/// analyses: 3 global translations followed by 3 global rotations.
///
/// Re-exported from the shell element kernel so the element formulation and
/// analysis layer share one source of truth.
pub use crate::element::shell_quad4::SHELL_DOF_PER_NODE;

/// Result of a linear static Quad4 MITC4 flat-facet shell analysis.
///
/// # Result contract
/// - `report.n_total_dof == 6 * report.n_nodes` and `report.n_free_dof` counts
///   the unconstrained DOFs of the 6-DOF/node system.
/// - `report.max_displacement_norm` is the maximum translational displacement
///   magnitude `sqrt(u_x^2 + u_y^2 + u_z^2)` per node (rotations excluded).
/// - `u_full` and `reaction_forces` are node-interleaved
///   `[u_x, u_y, u_z, theta_x, theta_y, theta_z]` vectors of length
///   `6 * n_nodes` (`report.n_total_dof`), indexed by `node * 6 + component`.
/// - There are no nodal von Mises/stress-resultant fields in v1.
/// - CLI output contract for the shell solver: JSON writes `u_full`,
///   `reaction_sum`, `n_free_dof`, and shell result metadata; VTU writes
///   `Displacement` (3-component) and `Rotation` (3-component) point data.
///   Stdout prints the base [`AnalysisReport`] plus shell solve summary.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellAnalysisResult {
    pub report: AnalysisReport,
    pub u_full: Vec<f64>,
    pub reaction_forces: Vec<f64>,
}

impl ShellAnalysisResult {
    /// Number of DOFs per node in a shell result.
    pub const DOF_PER_NODE: usize = SHELL_DOF_PER_NODE;

    /// Validate the [`ShellAnalysisResult`] length/DOF contract.
    pub fn validate_contract(&self) -> Result<(), FemError> {
        let expected = self
            .report
            .n_nodes
            .checked_mul(Self::DOF_PER_NODE)
            .ok_or_else(|| FemError::Config("shell DOF count overflow".into()))?;
        if self.report.n_total_dof != expected {
            return Err(FemError::Config(format!(
                "shell report n_total_dof ({}) must equal 6 * n_nodes ({expected})",
                self.report.n_total_dof
            )));
        }
        if self.report.n_free_dof > expected {
            return Err(FemError::Config(format!(
                "shell report n_free_dof ({}) exceeds n_total_dof ({expected})",
                self.report.n_free_dof
            )));
        }
        if self.u_full.len() != expected {
            return Err(FemError::Config(format!(
                "shell u_full length ({}) must equal 6 * n_nodes ({expected})",
                self.u_full.len()
            )));
        }
        if self.reaction_forces.len() != expected {
            return Err(FemError::Config(format!(
                "shell reaction_forces length ({}) must equal 6 * n_nodes ({expected})",
                self.reaction_forces.len()
            )));
        }
        Ok(())
    }
}

/// Build deduplicated, sorted `(node, component, value)` Dirichlet tuples from specs.
pub fn build_dirichlet_dofs(
    mesh: &Mesh,
    specs: &[DirichletSpec],
) -> Result<Vec<(usize, usize, f64)>, FemError> {
    build_dirichlet_dofs_limited(
        mesh,
        specs,
        mesh.dim,
        mesh.dim,
        DirichletComponentScope::Continuum,
    )
}

/// Build shell Dirichlet tuples with components `0..5` (3 translations + 3
/// rotations) indexed by the 6-DOF/node node-interleaved layout.
pub(crate) fn build_shell_dirichlet_dofs(
    mesh: &Mesh,
    specs: &[DirichletSpec],
) -> Result<Vec<(usize, usize, f64)>, FemError> {
    build_dirichlet_dofs_limited(
        mesh,
        specs,
        SHELL_DOF_PER_NODE,
        SHELL_DOF_PER_NODE,
        DirichletComponentScope::Shell,
    )
}

#[derive(Clone, Copy)]
enum DirichletComponentScope {
    Continuum,
    Shell,
}

fn build_dirichlet_dofs_limited(
    mesh: &Mesh,
    specs: &[DirichletSpec],
    component_limit: usize,
    dof_stride: usize,
    component_scope: DirichletComponentScope,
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
            if comp >= component_limit {
                return Err(FemError::Config(match component_scope {
                    DirichletComponentScope::Continuum => format!(
                        "Dirichlet component {comp} out of bounds for mesh.dim = {}",
                        mesh.dim
                    ),
                    DirichletComponentScope::Shell => format!(
                        "Dirichlet component {comp} out of bounds for shell analysis; valid components are 0..5"
                    ),
                }));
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

            // 1. Resolve $PhysicalNames name to ONE specific (group_dim, tag) pair.
            // Prefer dim - 1 (boundary) if a name is shared, else dimension descending.
            let mut named: Vec<(usize, i32)> = mesh
                .physical_groups
                .iter()
                .filter(|g| g.name.as_deref() == Some(group_name))
                .map(|g| (g.dimension, g.tag))
                .collect();
            if !named.is_empty() {
                named.sort_by_key(|&(g_dim, tag)| {
                    (g_dim != mesh.dim - 1, std::cmp::Reverse(g_dim), tag)
                });
                let (group_dim, tag) = named[0];
                if group_dim >= mesh.dim {
                    return Err(FemError::Config(
                        "cannot apply Dirichlet to interior domain group; specify a boundary or point group"
                            .into(),
                    ));
                }
                for cell in &mesh.cells {
                    if cell.cell_type.dim() == group_dim && cell.physical_tag == Some(tag) {
                        node_set.extend(cell.nodes.iter().copied());
                    }
                }
            } else if let Ok(tag) = group_name.trim().parse::<i32>() {
                // 2. Numeric tag: try ONLY dim - 1 boundary cells first, then ONLY dim-0 Point cells.
                for cell in &mesh.cells {
                    if cell.cell_type.dim() == mesh.dim - 1 && cell.physical_tag == Some(tag) {
                        node_set.extend(cell.nodes.iter().copied());
                    }
                }
                if node_set.is_empty() {
                    for cell in &mesh.cells {
                        if cell.cell_type == CellType::Point && cell.physical_tag == Some(tag) {
                            node_set.extend(cell.nodes.iter().copied());
                        }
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
                            dof: node * dof_stride + comp,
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
fn traction_resultant(
    topology: &MeshTopology<'_>,
    tractions: &[SurfaceTraction],
) -> Result<[f64; 3], FemError> {
    let mesh = topology.mesh();
    let mut f_tot = [0.0_f64; 3];

    for st in tractions {
        let tag = mesh.find_physical_tag(mesh.dim - 1, &st.physical_name_or_tag)?;
        for cell_index in topology.boundary_cell_indices(tag)? {
            let size = topology.boundary_cell_size(cell_index)?;
            for (f, &t) in f_tot.iter_mut().zip(st.traction.iter()) {
                *f += t * size;
            }
        }
    }

    Ok(f_tot)
}

fn compute_domain_volume(mesh: &Mesh) -> Result<f64, FemError> {
    Ok(FemWorkspace::new(mesh)?.domain_volume())
}

/// Volume-weighted nodal average of stress tensor components (visualization only,
/// not for convergence-order verification). Components are averaged per node
/// before evaluating von Mises so opposing stress states cancel properly.
fn compute_nodal_von_mises(
    mesh: &Mesh,
    mat: &LinearElastic,
    u_full: &[f64],
) -> Result<Vec<f64>, FemError> {
    let dim = mesh.dim;
    let mat_ok = (dim == 2
        && matches!(
            mat.kind,
            ElasticityKind::PlaneStress | ElasticityKind::PlaneStrain
        ))
        || (dim == 3 && mat.kind == ElasticityKind::ThreeDimensional);
    if !mat_ok {
        return Err(FemError::Config(
            "material kind incompatible with mesh dimension".into(),
        ));
    }
    let workspace = FemWorkspace::new(mesh)?;
    let mut s_sum = vec![[0.0_f64; 6]; mesh.nodes.len()];
    let mut w_sum = vec![0.0_f64; mesh.nodes.len()];

    for element in workspace.cells() {
        let mut u_e = Vec::with_capacity(element.nodes.len() * dim);
        for &n in &element.nodes {
            for c in 0..dim {
                u_e.push(u_full[n * dim + c]);
            }
        }
        let u_vec = DVector::from_column_slice(&u_e);
        for gp in &element.gauss {
            let strain_vec = &gp.b * &u_vec;
            let strain: Vec<f64> = strain_vec.iter().copied().collect();
            let stress = mat.stress(&strain);
            // Voigt order: [sxx, syy, szz, txy, tyz, tzx].
            // 2D stress is [sxx, syy, txy]; PlaneStrain szz = nu*(sxx + syy).
            let stress6 = match mat.kind {
                ElasticityKind::PlaneStress => [stress[0], stress[1], 0.0, stress[2], 0.0, 0.0],
                ElasticityKind::PlaneStrain => {
                    let szz = mat.poisson_ratio * (stress[0] + stress[1]);
                    [stress[0], stress[1], szz, stress[2], 0.0, 0.0]
                }
                ElasticityKind::ThreeDimensional => [
                    stress[0], stress[1], stress[2], stress[3], stress[4], stress[5],
                ],
                ElasticityKind::Shell => {
                    unreachable!("shell material is rejected before continuum stress averaging")
                }
            };
            let vol_w = gp.fac;
            for &node in &element.nodes {
                for k in 0..6 {
                    s_sum[node][k] += vol_w * stress6[k];
                }
                w_sum[node] += vol_w;
            }
        }
    }

    Ok(s_sum
        .into_iter()
        .zip(w_sum)
        .map(|(s, w)| {
            if w > 0.0 {
                let avg = [s[0] / w, s[1] / w, s[2] / w, s[3] / w, s[4] / w, s[5] / w];
                von_mises_stress(avg[0], avg[1], avg[2], avg[3], avg[4], avg[5])
            } else {
                0.0
            }
        })
        .collect())
}

pub struct LinearStaticAnalysis;

impl LinearStaticAnalysis {
    pub fn solve(mesh: &Mesh, cfg: &CaseConfig) -> Result<AnalysisResult, FemError> {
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

        let boundary_topology = if tractions.is_empty() {
            None
        } else {
            Some(MeshTopology::for_analysis(mesh)?)
        };
        let res = assemble_and_solve_with_topology(
            mesh,
            &mat,
            &dirichlet,
            &nodal_forces,
            &tractions,
            cfg.body_force,
            boundary_topology.as_ref(),
        )?;
        if !res.relative_residual.is_finite() || res.relative_residual >= 1e-10 {
            return Err(FemError::SolverFailed(format!(
                "relative linear residual {} exceeds 1e-10",
                res.relative_residual
            )));
        }

        let dim = mesh.dim;
        let n_nodes = mesh.nodes.len();
        let mut reaction_sum = [0.0_f64; 3];
        for node in 0..n_nodes {
            for (k, r) in reaction_sum.iter_mut().enumerate().take(dim) {
                *r += res.reaction_forces[node * dim + k];
            }
        }

        let mut f_total = match &boundary_topology {
            Some(topology) => traction_resultant(topology, &tractions)?,
            None => [0.0_f64; 3],
        };
        for nf in &nodal_forces {
            for (f, &nf_val) in f_total.iter_mut().take(dim).zip(nf.force.iter()) {
                *f += nf_val;
            }
        }
        let domain_vol = compute_domain_volume(mesh)?;
        for (f, &bf) in f_total.iter_mut().take(dim).zip(cfg.body_force.iter()) {
            *f += bf * domain_vol;
        }

        let diff_norm = ((reaction_sum[0] + f_total[0]).powi(2)
            + (reaction_sum[1] + f_total[1]).powi(2)
            + (reaction_sum[2] + f_total[2]).powi(2))
        .sqrt();
        let f_norm = (f_total[0].powi(2) + f_total[1].powi(2) + f_total[2].powi(2)).sqrt();
        let reaction_l1_norm: f64 = reaction_sum.iter().map(|r| r.abs()).sum();
        let denom = f_norm.max(0.5 * reaction_l1_norm).max(1e-30);
        let equilibrium_rel_error = diff_norm / denom;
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

        let nodal_von_mises = compute_nodal_von_mises(mesh, &mat, &res.u_full)?;

        Ok(AnalysisResult {
            report,
            u_full: res.u_full,
            reaction_forces: res.reaction_forces,
            nodal_von_mises,
        })
    }

    pub fn run(mesh: &Mesh, cfg: &CaseConfig) -> Result<(SystemResult, AnalysisReport), FemError> {
        let result = Self::solve(mesh, cfg)?;

        if let Some(out_path) = &cfg.output_vtu {
            write_vtu_result(out_path, mesh, &result)?;
        }

        if let Some(out_path) = &cfg.output_json {
            write_json_result(out_path, &result)?;
        }

        let AnalysisResult {
            report,
            u_full,
            reaction_forces,
            ..
        } = result;
        let system_result = SystemResult {
            u_full,
            reaction_forces,
            relative_residual: report.relative_residual,
            n_free: report.n_free_dof,
        };
        Ok((system_result, report))
    }
}

#[cfg(test)]
mod tests {
    use super::{LinearStaticAnalysis, build_dirichlet_dofs, compute_nodal_von_mises};
    use crate::error::FemError;
    use crate::io::config::{CaseConfig, DirichletSpec, MaterialSpec, SurfaceTractionSpec};
    use crate::material::{ElasticityKind, LinearElastic};
    use crate::mesh::{Cell, CellType, Mesh, PhysicalGroup, structured_hex};

    fn dir_spec(group: &str) -> DirichletSpec {
        DirichletSpec {
            group: Some(group.to_string()),
            node: None,
            components: vec![0],
            value: None,
        }
    }

    #[test]
    fn dirichlet_numeric_tag_never_unions_across_dimensions() {
        // 3D mesh: top face nodes 4,5,6,7 on Quad4 tag 5; Line2 tag 5 touches nodes 0,1,2 (and 5).
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let cells = vec![
            Cell {
                id: 1,
                cell_type: CellType::Quad4,
                nodes: vec![4, 5, 6, 7],
                physical_tag: Some(5),
            },
            Cell {
                id: 2,
                cell_type: CellType::Line2,
                nodes: vec![0, 1],
                physical_tag: Some(5),
            },
            Cell {
                id: 3,
                cell_type: CellType::Line2,
                nodes: vec![1, 2],
                physical_tag: Some(5),
            },
        ];
        for physical_groups in [
            Vec::new(),
            vec![
                PhysicalGroup {
                    dimension: 2,
                    tag: 5,
                    name: Some("top_face".into()),
                },
                PhysicalGroup {
                    dimension: 1,
                    tag: 5,
                    name: Some("side_curve".into()),
                },
            ],
        ] {
            let mesh = Mesh {
                dim: 3,
                nodes: nodes.clone(),
                cells: cells.clone(),
                physical_groups,
            };
            let by_num = build_dirichlet_dofs(&mesh, &[dir_spec("5")]).unwrap();
            let expected: Vec<(usize, usize, f64)> = (4..8).map(|n| (n, 0, 0.0)).collect();
            assert_eq!(
                by_num, expected,
                "numeric group '5' must constrain only dim-1 face nodes, not Line2 nodes"
            );

            if !mesh.physical_groups.is_empty() {
                let by_name = build_dirichlet_dofs(&mesh, &[dir_spec("top_face")]).unwrap();
                assert_eq!(by_num, by_name);
            }
        }

        // Numeric tag falls back to dim-0 Point cells ONLY when no dim-1 cells match.
        let mut point_mesh = Mesh {
            dim: 3,
            nodes: nodes.clone(),
            cells: vec![Cell {
                id: 10,
                cell_type: CellType::Line2,
                nodes: vec![0, 1],
                physical_tag: Some(9),
            }],
            physical_groups: vec![PhysicalGroup {
                dimension: 0,
                tag: 7,
                name: Some("fixed_pt".into()),
            }],
        };
        point_mesh.cells.push(Cell {
            id: 11,
            cell_type: CellType::Line2,
            nodes: vec![3, 4],
            physical_tag: Some(7),
        });
        // Tag 7 exists on a Line2 (dim 1 == mesh.dim - 1) and a point entry named differently:
        // numeric "7" picks Line2 in dim-1 first, whereas name "fixed_pt" targets dim 0 only.
        // Here there are no Point cells yet; add one with tag 8 and verify numeric fallback.
        point_mesh.cells.push(Cell {
            id: 12,
            cell_type: CellType::Point,
            nodes: vec![6],
            physical_tag: Some(8),
        });
        point_mesh.physical_groups.push(PhysicalGroup {
            dimension: 0,
            tag: 8,
            name: Some("corner_pt".into()),
        });
        assert_eq!(
            build_dirichlet_dofs(&point_mesh, &[dir_spec("8")]).unwrap(),
            vec![(6, 0, 0.0)]
        );
        assert_eq!(
            build_dirichlet_dofs(&point_mesh, &[dir_spec("corner_pt")]).unwrap(),
            vec![(6, 0, 0.0)]
        );
        // Name "fixed_pt" has tag 7 at dim 0, but cell 11 is Line2 so no Point cell matches tag 7.
        assert!(matches!(
            build_dirichlet_dofs(&point_mesh, &[dir_spec("fixed_pt")]),
            Err(FemError::Config(_))
        ));

        // Domain (interior volume) named group rejected to prevent whole-volume pinning.
        let domain_group_mesh = Mesh {
            dim: 3,
            nodes: nodes.clone(),
            cells: vec![Cell {
                id: 20,
                cell_type: CellType::Tet4,
                nodes: vec![0, 1, 2, 4],
                physical_tag: Some(10),
            }],
            physical_groups: vec![PhysicalGroup {
                dimension: 3,
                tag: 10,
                name: Some("volume".into()),
            }],
        };
        assert!(matches!(
            build_dirichlet_dofs(&domain_group_mesh, &[dir_spec("volume")]),
            Err(FemError::Config(_))
        ));
        assert!(matches!(
            build_dirichlet_dofs(&domain_group_mesh, &[dir_spec("999")]),
            Err(FemError::Config(_))
        ));
    }

    #[test]
    fn dirichlet_dimension_zero_physical_point_by_name_and_tag() {
        // Point group on a 2D mesh and on a Gmsh-parsed 3D mesh.
        let msh = r#"$MeshFormat
2.2 0 8
$EndMeshFormat
$PhysicalNames
3
0 21 "PinnedPoint"
2 5 "5"
3 1 "Domain"
$EndPhysicalNames
$Nodes
5
1 0 0 0
2 1 0 0
3 0 1 0
4 0 0 1
5 1 1 1
$EndNodes
$Elements
5
1 15 2 21 1 2
2 15 0 1
3 2 2 5 5 1 2 3
4 4 2 1 1 1 2 3 4
5 4 2 1 1 2 3 4 5
$EndElements
"#;
        let mesh = crate::mesh::read_gmsh_22_str(msh).unwrap();
        assert_eq!(
            build_dirichlet_dofs(&mesh, &[dir_spec("PinnedPoint")]).unwrap(),
            vec![(1, 0, 0.0)]
        );
        assert_eq!(
            build_dirichlet_dofs(&mesh, &[dir_spec("21")]).unwrap(),
            vec![(1, 0, 0.0)]
        );
        // Group literally named "5" resolves via physical_groups name lookup to (dim 2, tag 5).
        assert_eq!(
            build_dirichlet_dofs(&mesh, &[dir_spec("5")]).unwrap(),
            vec![(0, 0, 0.0), (1, 0, 0.0), (2, 0, 0.0)]
        );
    }

    #[test]
    fn nodal_von_mises_cancels_opposing_stress_tensors() {
        // Two equal-area Tri3 elements sharing ONLY node 0 at the origin.
        // Element A sees uniaxial tension +sigma_xx, element B sees -sigma_xx.
        let mat = LinearElastic::new(200e9, 0.3, ElasticityKind::PlaneStress).unwrap();
        let mesh = Mesh {
            dim: 2,
            nodes: vec![
                [0.0, 0.0, 0.0],  // 0: shared origin
                [1.0, 0.0, 0.0],  // 1
                [0.0, 1.0, 0.0],  // 2
                [-1.0, 0.0, 0.0], // 3
                [0.0, -1.0, 0.0], // 4
            ],
            cells: vec![
                Cell {
                    id: 1,
                    cell_type: CellType::Tri3,
                    nodes: vec![0, 1, 2],
                    physical_tag: Some(1),
                },
                Cell {
                    id: 2,
                    cell_type: CellType::Tri3,
                    nodes: vec![0, 3, 4],
                    physical_tag: Some(1),
                },
            ],
            physical_groups: Vec::new(),
        };
        // u = [eps*x, -nu*eps*y] on A; u = [-eps*x, nu*eps*y] on B -> u(node0) = (0,0).
        let eps = 1e-3;
        let nu = 0.3;
        let mut u_full = vec![0.0_f64; mesh.nodes.len() * 2];
        for (i, p) in mesh.nodes.iter().enumerate() {
            let sgn = if i <= 2 { 1.0 } else { -1.0 };
            u_full[2 * i] = sgn * eps * p[0];
            u_full[2 * i + 1] = -sgn * nu * eps * p[1];
        }
        let vm = compute_nodal_von_mises(&mesh, &mat, &u_full).unwrap();
        assert!(
            vm[0] < 1e-3,
            "opposing stress tensors must cancel at shared node 0, got vm[0] = {}",
            vm[0]
        );
        // Non-shared nodes retain non-zero von Mises magnitude (~E*eps).
        assert!(vm[1] > 1e8 && vm[3] > 1e8, "expected nonzero vm at {vm:?}");
    }

    #[test]
    fn tiny_loads_residual_and_equilibrium_are_scale_consistent() {
        let mut mesh = structured_hex(2, 1, 1, 2.0, 1.0, 1.0, true);
        // Convert Quad4 top boundary faces into pairs of Tri3 to exercise Tri3 traction path too.
        let top_quads: Vec<Cell> = mesh
            .cells
            .iter()
            .filter(|c| c.physical_tag == Some(6))
            .cloned()
            .collect();
        assert!(!top_quads.is_empty());
        mesh.cells.retain(|c| c.physical_tag != Some(6));
        let mut next_id = 1000;
        for q in &top_quads {
            for tri in [
                [q.nodes[0], q.nodes[1], q.nodes[2]],
                [q.nodes[0], q.nodes[2], q.nodes[3]],
            ] {
                mesh.cells.push(Cell {
                    id: next_id,
                    cell_type: CellType::Tri3,
                    nodes: tri.to_vec(),
                    physical_tag: Some(6),
                });
                next_id += 1;
            }
        }
        assert!(
            mesh.domain_cells()
                .iter()
                .all(|c| c.cell_type == CellType::Tet4)
        );

        // Pin u_z on bottom z=0, and minimal lateral constraints avoiding rigid modes.
        let mut dirichlet = Vec::new();
        for (i, p) in mesh.nodes.iter().enumerate() {
            if p[2].abs() < 1e-14 {
                dirichlet.push(DirichletSpec {
                    group: None,
                    node: Some(i),
                    components: vec![2],
                    value: Some(0.0),
                });
            }
            if p[2].abs() < 1e-14 && p[0].abs() < 1e-14 && p[1].abs() < 1e-14 {
                dirichlet.push(DirichletSpec {
                    group: None,
                    node: Some(i),
                    components: vec![0, 1],
                    value: Some(0.0),
                });
            } else if p[2].abs() < 1e-14 && (p[0] - 2.0).abs() < 1e-14 && p[1].abs() < 1e-14 {
                dirichlet.push(DirichletSpec {
                    group: None,
                    node: Some(i),
                    components: vec![1],
                    value: Some(0.0),
                });
            }
        }

        // Tri3 boundary traction case on Tet4 domain: top area = 2.0 -> F_z = area * t_z.
        let t_z = 1e-3; // tiny load ~1e-3 N per unit area
        let cfg = CaseConfig {
            mesh_path: "unused.msh".into(),
            material: MaterialSpec {
                model: crate::material::MaterialModel::LinearElastic,
                youngs_modulus: 200e9,
                poisson_ratio: 0.3,
                kind: ElasticityKind::ThreeDimensional,
                yield_stress: None,
                hardening_modulus: None,
            },
            dirichlet,
            surface_tractions: vec![SurfaceTractionSpec {
                group: "top".into(),
                traction: [0.0, 0.0, t_z],
            }],
            nodal_forces: Vec::new(),
            body_force: [0.0, 0.0, 0.0],
            output_vtu: None,
            output_json: None,
            nonlinear: None,
            fracture: None,
            shell: None,
            contact: None,
        };
        let (res, report) = LinearStaticAnalysis::run(&mesh, &cfg).unwrap();
        assert!(
            res.relative_residual < 1e-10,
            "rel_res = {}",
            res.relative_residual
        );
        assert!(
            report.equilibrium_rel_error < 1e-10,
            "eq_err = {}",
            report.equilibrium_rel_error
        );
        let expected_fz = 2.0 * t_z;
        assert!(
            ((report.reaction_sum[2] + expected_fz) / expected_fz).abs() < 1e-10,
            "reaction_sum = {:?}, expected F_z = {expected_fz}",
            report.reaction_sum
        );
    }

    #[test]
    fn domain_volume_propagates_real_element_id_on_negative_jacobian() {
        let mesh = Mesh {
            dim: 2,
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [3.0, 0.0, 0.0],
            ],
            cells: vec![
                Cell {
                    id: 7,
                    cell_type: CellType::Tri3,
                    nodes: vec![0, 1, 2],
                    physical_tag: Some(1),
                },
                Cell {
                    id: 42,
                    cell_type: CellType::Tri3,
                    nodes: vec![1, 3, 4], // clockwise -> inverted
                    physical_tag: Some(1),
                },
            ],
            physical_groups: Vec::new(),
        };
        // Check orientation of [1,3,4]: (0,0)->(0,1)->(2,0): cross = (0)*(0)-(1)*(2) = -2 < 0. Inverted.
        assert!(matches!(
            super::compute_domain_volume(&mesh),
            Err(FemError::NegativeJacobian { element_id: 42, .. })
        ));
    }
}
