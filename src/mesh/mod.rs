pub mod generate;
pub mod gmsh;
pub mod topology;

pub use generate::{structured_hex, structured_quad};
pub use gmsh::{read_gmsh_22, read_gmsh_22_str};
pub use topology::{BoundaryQuadraturePoint, FaceKey, MeshFace, MeshTopology};

use crate::error::FemError;

/// Finite element cell topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellType {
    Point,
    Line2,
    Tri3,
    Quad4,
    Tet4,
    Hex8,
}

impl CellType {
    pub fn node_count(self) -> usize {
        match self {
            Self::Point => 1,
            Self::Line2 => 2,
            Self::Tri3 => 3,
            Self::Quad4 => 4,
            Self::Tet4 => 4,
            Self::Hex8 => 8,
        }
    }

    pub fn dim(self) -> usize {
        match self {
            Self::Point => 0,
            Self::Line2 => 1,
            Self::Tri3 | Self::Quad4 => 2,
            Self::Tet4 | Self::Hex8 => 3,
        }
    }
}

/// A mesh cell.
///
/// `id` stores the original element tag from the Gmsh file (or a 1-based sequential
/// identifier for generated meshes). `nodes` always stores **0-based** dense indices
/// into `Mesh::nodes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub id: usize,
    pub cell_type: CellType,
    pub nodes: Vec<usize>,
    pub physical_tag: Option<i32>,
}

/// Named (or unnamed) physical group from `$PhysicalNames`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalGroup {
    pub dimension: usize,
    pub tag: i32,
    pub name: Option<String>,
}

/// Unstructured finite element mesh with dense 0-based node indices.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub dim: usize,
    pub nodes: Vec<[f64; 3]>,
    pub cells: Vec<Cell>,
    pub physical_groups: Vec<PhysicalGroup>,
}

impl Mesh {
    /// Derive a read-only [`MeshTopology`] index beside this mesh without
    /// mutating its nodes, cells or physical groups.
    pub fn topology(&self) -> Result<MeshTopology<'_>, FemError> {
        MeshTopology::new(self)
    }

    /// Cells whose topological dimension equals `self.dim`.
    pub fn domain_cells(&self) -> Vec<&Cell> {
        self.cells
            .iter()
            .filter(|c| c.cell_type.dim() == self.dim)
            .collect()
    }

    /// Boundary cells of dimension `self.dim - 1` with `physical_tag == Some(tag)`.
    ///
    /// If `physical_groups` has entries for dimension `dim - 1`, `tag` must be
    /// declared among them; otherwise tags are matched directly against cells.
    pub fn boundary_cells(&self, tag: i32) -> Result<Vec<&Cell>, FemError> {
        Ok(self
            .boundary_cell_indices(tag)?
            .into_iter()
            .map(|index| &self.cells[index])
            .collect())
    }

    /// Indices into `self.cells` of boundary cells matching
    /// [`Mesh::boundary_cells`] physical-group resolution.
    pub(crate) fn boundary_cell_indices(&self, tag: i32) -> Result<Vec<usize>, FemError> {
        if self.dim == 0 {
            return Err(FemError::Mesh(
                "cannot query boundary cells on a 0-dimensional mesh".into(),
            ));
        }
        let b_dim = self.dim - 1;
        let has_boundary_groups = self.physical_groups.iter().any(|g| g.dimension == b_dim);
        if has_boundary_groups
            && !self
                .physical_groups
                .iter()
                .any(|g| g.dimension == b_dim && g.tag == tag)
        {
            return Err(FemError::Mesh(format!(
                "physical tag {tag} is not declared for boundary dimension {b_dim}"
            )));
        }

        let matched: Vec<usize> = self
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| c.cell_type.dim() == b_dim && c.physical_tag == Some(tag))
            .map(|(index, _)| index)
            .collect();
        if matched.is_empty() {
            return Err(FemError::Mesh(format!(
                "no boundary cells found with physical tag {tag} (dimension {b_dim})"
            )));
        }
        Ok(matched)
    }

    /// Find a physical tag for dimension `dim` by `$PhysicalNames` name first,
    /// falling back to parsing `name_or_tag` as an integer tag.
    pub fn find_physical_tag(&self, dim: usize, name_or_tag: &str) -> Result<i32, FemError> {
        if let Some(group) = self
            .physical_groups
            .iter()
            .find(|g| g.dimension == dim && g.name.as_deref() == Some(name_or_tag))
        {
            return Ok(group.tag);
        }
        if let Ok(tag) = name_or_tag.trim().parse::<i32>() {
            return Ok(tag);
        }
        Err(FemError::Mesh(format!(
            "physical group '{name_or_tag}' not found for dimension {dim}"
        )))
    }
}
