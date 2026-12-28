//! Shared element/Gauss geometry precomputation and narrow element-kernel seam.
//!
//! [`FemWorkspace`] owns everything that depends only on mesh geometry:
//! per-element connectivity and node-interleaved DOF indices, quadrature points
//! and weights, shape functions, Voigt `B` matrices, reference shape gradients,
//! validated physical integration factors `weight * det(J)`, and total domain
//! volume. Linear, nonlinear (J2/Neo-Hookean) and phase-field solvers share
//! this precomputation instead of rebuilding `B`/Jacobian/shape data in every
//! analysis path.
//!
//! Material- and physics-specific work stays behind [`ElementKernel`]: a kernel
//! receives precomputed [`ElementData`]/[`GaussData`] views and appends only
//! residual, stiffness or tangent contributions. The seam exposes enough
//! geometry metadata (natural coordinates, shape functions, reference
//! gradients, `B`, `det_j`, weight, physical factor and nodal connectivity) for
//! future shell/contact contributions without another solver copy.

use std::cell::RefCell;

use nalgebra::DMatrix;

use crate::element::shell_quad4::{SHELL_DOF_PER_NODE, ShellQuad4};
use crate::element::{element_for_cell, element_gauss_geometry};
use crate::error::FemError;
use crate::mesh::{CellType, Mesh};

/// Row width of the per-thread element scratch buffer. It fits the widest
/// current per-Gauss tangent scratch: 3D Neo-Hookean gradients (`dim * dim = 9`)
/// and 3D Voigt strain rows (`6`).
pub(crate) const ELEMENT_SCRATCH_COMPONENTS: usize = 9;

thread_local! {
    static ELEMENT_SCRATCH: RefCell<Vec<[f64; ELEMENT_SCRATCH_COMPONENTS]>> =
        const { RefCell::new(Vec::new()) };
}

/// Run `f` with a zeroed thread-local scratch buffer holding at least `rows`
/// rows. Callers pass [`FemWorkspace::max_edof`] so parallel workers reuse
/// per-element tangent scratch instead of allocating inside hot closures.
pub(crate) fn with_element_scratch<R>(
    rows: usize,
    f: impl FnOnce(&mut [[f64; ELEMENT_SCRATCH_COMPONENTS]]) -> R,
) -> R {
    ELEMENT_SCRATCH.with(|cell| {
        let mut buffer = cell.borrow_mut();
        if buffer.len() < rows {
            buffer.resize(rows, [0.0; ELEMENT_SCRATCH_COMPONENTS]);
        }
        let scratch = &mut buffer[..rows];
        for row in scratch.iter_mut() {
            row.fill(0.0);
        }
        f(scratch)
    })
}

/// Precomputed geometry at one Gauss point of a domain element.
#[derive(Debug, Clone, PartialEq)]
pub struct GaussData {
    /// Natural coordinates of this Gauss point.
    pub local_coords: Vec<f64>,
    /// Quadrature weight in the element's natural domain.
    pub weight: f64,
    /// Positive Jacobian determinant `det(J)` validated against `<= 1e-14`.
    pub det_j: f64,
    /// Physical integration factor `weight * det_j`, validated finite and `> 0`.
    pub fac: f64,
    /// Shape functions `N_a` at this Gauss point.
    pub shape: Vec<f64>,
    /// Voigt strain-displacement matrix `B` (`3 x 2*n_nodes` in 2D,
    /// `6 x 3*n_nodes` in 3D).
    pub b: DMatrix<f64>,
    /// Reference-configuration shape gradients `dN_a/dX_J` for each node
    /// (2D entries store `[dN/dX, dN/dY, 0.0]`).
    pub grads: Vec<[f64; 3]>,
}

/// Precomputed geometry for one domain element.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementData {
    /// Mesh cell identifier used to tag element-local errors.
    pub cell_id: usize,
    /// Element topology.
    pub cell_type: CellType,
    /// Global node indices in element-local order.
    pub nodes: Vec<usize>,
    /// Uniform nodal-displacement DOF indices in node-interleaved order
    /// (`node * dim + component`). Future 6 DOF/node shell/contact kernels can
    /// map `nodes` to their own DOF layout while reusing `shape`/`grads`/`b`.
    pub dofs: Vec<usize>,
    /// Gauss points in the element's quadrature order.
    pub gauss: Vec<GaussData>,
}

/// Narrow element-kernel seam over precomputed element/Gauss geometry.
///
/// Implementors consume the shared geometry and accumulate physics-specific
/// contributions (residual, stiffness/tangent, internal variables). Material
/// models are passed to or owned by the kernel rather than forced into one
/// oversized trait.
pub trait ElementKernel {
    /// Called once per element in domain-cell order before its Gauss points.
    fn begin_element(&mut self, _element: &ElementData) -> Result<(), FemError> {
        Ok(())
    }

    /// Called once per Gauss point in element/quadrature order. `gp_index` is
    /// the deterministic global Gauss-point index (matching state/history
    /// arrays).
    fn visit_gauss_point(
        &mut self,
        element: &ElementData,
        gauss: &GaussData,
        gp_index: usize,
    ) -> Result<(), FemError>;

    /// Called once per element after all of its Gauss points.
    fn end_element(&mut self, _element: &ElementData) -> Result<(), FemError> {
        Ok(())
    }
}

struct FnKernel<F>(F);

impl<F> ElementKernel for FnKernel<F>
where
    F: FnMut(&ElementData, &GaussData, usize) -> Result<(), FemError>,
{
    fn visit_gauss_point(
        &mut self,
        element: &ElementData,
        gauss: &GaussData,
        gp_index: usize,
    ) -> Result<(), FemError> {
        (self.0)(element, gauss, gp_index)
    }
}

/// Shared precomputed element geometry for a mesh.
#[derive(Debug, Clone)]
pub struct FemWorkspace<'a> {
    mesh: &'a Mesh,
    cells: Vec<ElementData>,
    n_gp: usize,
    max_edof: usize,
    domain_volume: f64,
}

impl<'a> FemWorkspace<'a> {
    /// Precompute geometry, Gauss data, `B` matrices and element DOF indices for
    /// all domain cells of `mesh`.
    ///
    /// # Errors
    /// - [`FemError::Mesh`] for out-of-bounds nodes, invalid element
    ///   connectivity or unsupported cell types.
    /// - [`FemError::NegativeJacobian`] (tagged with the offending `cell_id`)
    ///   when any Gauss point has `det(J) <= 1e-14` or a non-finite/non-positive
    ///   physical integration factor. The determinant is never taken with `abs`.
    pub fn new(mesh: &'a Mesh) -> Result<Self, FemError> {
        let dim = mesh.dim;
        if dim != 2 && dim != 3 {
            return Err(FemError::Config(format!(
                "element geometry requires a 2D or 3D mesh, got mesh.dim = {dim}"
            )));
        }
        let domain_cells = mesh.domain_cells();
        let mut cells = Vec::with_capacity(domain_cells.len());
        let mut n_gp = 0usize;
        let mut max_edof = 0usize;
        let mut domain_volume = 0.0_f64;
        let strain_rows = if dim == 2 { 3 } else { 6 };

        for cell in domain_cells {
            if cell.nodes.iter().any(|&node| node >= mesh.nodes.len()) {
                return Err(FemError::Mesh(format!(
                    "cell {} references out-of-bounds node",
                    cell.id
                )));
            }
            let elem = element_for_cell(cell.cell_type)?;
            if cell.nodes.len() != elem.n_nodes() {
                return Err(FemError::Mesh(format!(
                    "expected {} node coordinates, got {}",
                    elem.n_nodes(),
                    cell.nodes.len()
                )));
            }
            let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&node| mesh.nodes[node]).collect();
            let geometry = element_gauss_geometry(cell.cell_type, &coords)
                .map_err(|err| err.with_element_id(cell.id))?;
            let expected_edof = cell.nodes.len() * dim;
            let mut dofs = Vec::with_capacity(expected_edof);
            for &node in &cell.nodes {
                for comp in 0..dim {
                    dofs.push(node * dim + comp);
                }
            }
            let mut gauss = Vec::with_capacity(geometry.len());
            for raw in geometry {
                if raw.b.nrows() != strain_rows
                    || raw.b.ncols() != expected_edof
                    || raw.shape.len() != cell.nodes.len()
                {
                    return Err(FemError::Config(format!(
                        "element {:?} produced incompatible field dimensions",
                        cell.cell_type
                    )));
                }
                let fac = raw.weight * raw.det_j;
                if !fac.is_finite() || fac <= 0.0 {
                    return Err(FemError::NegativeJacobian {
                        element_id: cell.id,
                        det_j: raw.det_j,
                    });
                }
                let mut grads = Vec::with_capacity(cell.nodes.len());
                for a in 0..cell.nodes.len() {
                    let g = match dim {
                        2 => [raw.b[(0, 2 * a)], raw.b[(1, 2 * a + 1)], 0.0],
                        3 => [
                            raw.b[(0, 3 * a)],
                            raw.b[(1, 3 * a + 1)],
                            raw.b[(2, 3 * a + 2)],
                        ],
                        _ => unreachable!("validated mesh dimension is 2 or 3"),
                    };
                    grads.push(g);
                }
                domain_volume += fac;
                gauss.push(GaussData {
                    local_coords: raw.local_coords,
                    weight: raw.weight,
                    det_j: raw.det_j,
                    fac,
                    shape: raw.shape,
                    b: raw.b,
                    grads,
                });
            }
            max_edof = max_edof.max(dofs.len());
            n_gp += gauss.len();
            cells.push(ElementData {
                cell_id: cell.id,
                cell_type: cell.cell_type,
                nodes: cell.nodes.clone(),
                dofs,
                gauss,
            });
        }

        Ok(Self {
            mesh,
            cells,
            n_gp,
            max_edof,
            domain_volume,
        })
    }

    /// Precompute domain element connectivity and 6-DOF/node shell index maps
    /// for all Quad4 surface cells of `mesh`.
    ///
    /// Shell local frames, MITC4 assumed shear, and through-thickness
    /// quadrature geometry are owned by [`ShellQuad4`], so `ElementData::gauss`
    /// is empty for shell workspaces. Each element's flat-facet frame and
    /// positive-Jacobian geometry are validated through the shell kernel here,
    /// and `ElementData::dofs` stores node-interleaved
    /// `node * 6 + component` indices compatible with the 6-DOF [`crate::dof::DofMap`].
    pub fn new_shell(mesh: &'a Mesh) -> Result<Self, FemError> {
        if mesh.dim != 2 {
            return Err(FemError::Mesh(format!(
                "shell workspace requires a 2D surface mesh (mesh.dim = 2), got {}",
                mesh.dim
            )));
        }
        let domain_cells = mesh.domain_cells();
        let mut cells = Vec::with_capacity(domain_cells.len());
        let mut max_edof = 0usize;
        let shell = ShellQuad4;
        for cell in domain_cells {
            if cell.cell_type != CellType::Quad4 {
                return Err(FemError::Mesh(format!(
                    "shell workspace supports only Quad4 domain cells, got {:?} at cell {}",
                    cell.cell_type, cell.id
                )));
            }
            if cell.nodes.iter().any(|&node| node >= mesh.nodes.len()) {
                return Err(FemError::Mesh(format!(
                    "cell {} references out-of-bounds node",
                    cell.id
                )));
            }
            if cell.nodes.len() != 4 {
                return Err(FemError::Mesh(format!(
                    "cell {} expected 4 node coordinates, got {}",
                    cell.id,
                    cell.nodes.len()
                )));
            }
            let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&node| mesh.nodes[node]).collect();
            shell.frame(cell.id, &coords)?;
            let mut dofs = Vec::with_capacity(cell.nodes.len() * SHELL_DOF_PER_NODE);
            for &node in &cell.nodes {
                for comp in 0..SHELL_DOF_PER_NODE {
                    dofs.push(node * SHELL_DOF_PER_NODE + comp);
                }
            }
            max_edof = max_edof.max(dofs.len());
            cells.push(ElementData {
                cell_id: cell.id,
                cell_type: cell.cell_type,
                nodes: cell.nodes.clone(),
                dofs,
                gauss: Vec::new(),
            });
        }
        Ok(Self {
            mesh,
            cells,
            n_gp: 0,
            max_edof,
            domain_volume: 0.0,
        })
    }

    /// Mesh this workspace was built from.
    pub fn mesh(&self) -> &'a Mesh {
        self.mesh
    }

    /// Precomputed domain elements in mesh domain-cell order.
    pub fn cells(&self) -> &[ElementData] {
        &self.cells
    }

    /// Total number of Gauss points across all domain elements.
    pub fn n_gp(&self) -> usize {
        self.n_gp
    }

    /// Maximum element DOF count (for reusable kernel scratch buffers).
    pub fn max_edof(&self) -> usize {
        self.max_edof
    }

    /// Integrated physical domain volume `sum(weight * det_j)`.
    pub fn domain_volume(&self) -> f64 {
        self.domain_volume
    }

    /// Run a narrow element kernel over every element/Gauss point in
    /// deterministic mesh and quadrature order.
    pub fn run_kernel<K: ElementKernel + ?Sized>(&self, kernel: &mut K) -> Result<(), FemError> {
        let mut gp_index = 0usize;
        for element in &self.cells {
            kernel.begin_element(element)?;
            for gauss in &element.gauss {
                kernel.visit_gauss_point(element, gauss, gp_index)?;
                gp_index += 1;
            }
            kernel.end_element(element)?;
        }
        Ok(())
    }

    /// Convenience callback adapter for kernels that do not need per-element
    /// begin/end boundaries.
    pub fn for_each_gauss_point<F>(&self, visit: F) -> Result<(), FemError>
    where
        F: FnMut(&ElementData, &GaussData, usize) -> Result<(), FemError>,
    {
        let mut kernel = FnKernel(visit);
        self.run_kernel(&mut kernel)
    }
}

#[cfg(test)]
mod tests {
    use super::FemWorkspace;
    use crate::element::element_for_cell;
    use crate::error::FemError;
    use crate::material::{ElasticityKind, LinearElastic};
    use crate::mesh::{Cell, CellType, Mesh, structured_quad};
    use approx::assert_abs_diff_eq;

    #[test]
    fn workspace_matches_element_geometry_and_kernel_order() {
        let mesh = structured_quad(2, 1, 2.0, 1.0, false);
        let workspace = FemWorkspace::new(&mesh).unwrap();
        assert_eq!(workspace.cells().len(), mesh.domain_cells().len());
        assert_eq!(workspace.n_gp(), 8);
        assert_eq!(workspace.max_edof(), 8);
        assert_abs_diff_eq!(workspace.domain_volume(), 2.0, epsilon = 1e-13);

        let mat = LinearElastic::new(1000.0, 0.3, ElasticityKind::PlaneStress).unwrap();
        for element in workspace.cells() {
            let cell = mesh
                .cells
                .iter()
                .find(|cell| cell.id == element.cell_id)
                .unwrap();
            assert_eq!(element.cell_type, CellType::Quad4);
            assert_eq!(element.nodes, cell.nodes);
            for (a, &node) in element.nodes.iter().enumerate() {
                assert_eq!(element.dofs[2 * a], node * 2);
                assert_eq!(element.dofs[2 * a + 1], node * 2 + 1);
            }
            let coords: Vec<[f64; 3]> = element.nodes.iter().map(|&n| mesh.nodes[n]).collect();
            let elem = element_for_cell(element.cell_type).unwrap();
            let resp = elem.compute(&coords, &mat).unwrap();
            assert_eq!(element.gauss.len(), resp.gauss.len());
            for (gauss, reference) in element.gauss.iter().zip(&resp.gauss) {
                assert_eq!(gauss.local_coords.len(), reference.local_coords.len());
                for (got, want) in gauss.local_coords.iter().zip(&reference.local_coords) {
                    assert_abs_diff_eq!(got, want, epsilon = 1e-14);
                }
                assert_abs_diff_eq!(gauss.weight, reference.weight, epsilon = 1e-15);
                assert_abs_diff_eq!(gauss.det_j, reference.det_j, epsilon = 1e-14);
                assert_abs_diff_eq!(
                    gauss.fac,
                    reference.weight * reference.det_j,
                    epsilon = 1e-14
                );
                let shape = elem.shape_at(&gauss.local_coords);
                assert_eq!(gauss.shape.len(), shape.len());
                for (got, want) in gauss.shape.iter().zip(&shape) {
                    assert_abs_diff_eq!(got, want, epsilon = 1e-15);
                }
                let b = elem.strain_disp_at(&gauss.local_coords, &coords).unwrap();
                assert_eq!(gauss.b.nrows(), b.nrows());
                assert_eq!(gauss.b.ncols(), b.ncols());
                for row in 0..b.nrows() {
                    for col in 0..b.ncols() {
                        assert_abs_diff_eq!(gauss.b[(row, col)], b[(row, col)], epsilon = 1e-14);
                    }
                }
                assert_eq!(gauss.grads.len(), element.nodes.len());
            }
        }

        let mut seen = Vec::new();
        let mut elements = Vec::new();
        workspace
            .for_each_gauss_point(|element, gauss, gp_index| {
                seen.push((element.cell_id, gp_index, gauss.local_coords.clone()));
                elements.push(element.cell_id);
                Ok(())
            })
            .unwrap();
        assert_eq!(seen.len(), workspace.n_gp());
        for (index, (_, gp_index, _)) in seen.iter().enumerate() {
            assert_eq!(*gp_index, index);
        }
        let expected_elements: Vec<usize> = workspace
            .cells()
            .iter()
            .flat_map(|element| std::iter::repeat_n(element.cell_id, element.gauss.len()))
            .collect();
        assert_eq!(elements, expected_elements);
    }

    #[test]
    fn workspace_rejects_nonpositive_jacobians_with_element_id() {
        let mesh = Mesh {
            dim: 2,
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [2.0, 0.0, 0.0],
                [2.0, 1.0, 0.0],
            ],
            cells: vec![
                Cell {
                    id: 1,
                    cell_type: CellType::Tri3,
                    nodes: vec![0, 1, 2],
                    physical_tag: Some(1),
                },
                Cell {
                    id: 42,
                    cell_type: CellType::Tri3,
                    nodes: vec![1, 2, 3],
                    physical_tag: Some(1),
                },
            ],
            physical_groups: Vec::new(),
        };
        let err = FemWorkspace::new(&mesh).unwrap_err();
        assert!(
            matches!(err, FemError::NegativeJacobian { element_id: 42, .. }),
            "expected NegativeJacobian for cell 42, got {err:?}"
        );
    }
}
