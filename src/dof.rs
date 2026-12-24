//! Degree-of-freedom numbering and Dirichlet constraint tracking.

use crate::error::FemError;

/// Maps mesh nodal components to global and free-system DOF indices.
#[derive(Debug, Clone, PartialEq)]
pub struct DofMap {
    pub n_nodes: usize,
    pub dim: usize,
    pub n_total: usize,
    pub is_fixed: Vec<bool>,
    pub prescribed_value: Vec<f64>,
    pub free_index: Vec<Option<usize>>,
    pub n_free: usize,
}

impl DofMap {
    /// Create a new unconstrained DOF map for `n_nodes` nodes with `dim` components each.
    pub fn new(n_nodes: usize, dim: usize) -> Self {
        let n_total = n_nodes * dim;
        Self {
            n_nodes,
            dim,
            n_total,
            is_fixed: vec![false; n_total],
            prescribed_value: vec![0.0; n_total],
            free_index: vec![None; n_total],
            n_free: 0,
        }
    }

    /// Constrain component `comp` (`0..dim`) at `node` to prescribed `value`.
    ///
    /// Identical (or numerically indistinguishable within `1e-12` relative) duplicates
    /// are deduplicated; conflicting values return [`FemError::ConflictingConstraint`].
    pub fn add_dirichlet(&mut self, node: usize, comp: usize, value: f64) -> Result<(), FemError> {
        if node >= self.n_nodes {
            return Err(FemError::Mesh(format!(
                "Dirichlet node index {node} out of bounds (n_nodes = {})",
                self.n_nodes
            )));
        }
        if comp >= self.dim {
            return Err(FemError::Mesh(format!(
                "Dirichlet component {comp} out of bounds (dim = {})",
                self.dim
            )));
        }
        if !value.is_finite() {
            return Err(FemError::Config(format!(
                "prescribed Dirichlet value must be finite, got {value}"
            )));
        }

        let dof = node * self.dim + comp;
        if self.is_fixed[dof] {
            let old = self.prescribed_value[dof];
            let tol = 1e-12 * old.abs().max(value.abs()).max(1.0);
            if (old - value).abs() > tol {
                return Err(FemError::ConflictingConstraint {
                    dof,
                    v1: old,
                    v2: value,
                });
            }
            return Ok(());
        }

        self.is_fixed[dof] = true;
        self.prescribed_value[dof] = value;
        Ok(())
    }

    /// Assign contiguous `free_index` entries to unconstrained DOFs and set `n_free`.
    pub fn finalize(&mut self) {
        let mut count = 0;
        for dof in 0..self.n_total {
            if self.is_fixed[dof] {
                self.free_index[dof] = None;
            } else {
                self.free_index[dof] = Some(count);
                count += 1;
            }
        }
        self.n_free = count;
    }
}

#[cfg(test)]
mod tests {
    use super::DofMap;
    use crate::error::FemError;
    use approx::assert_abs_diff_eq;

    #[test]
    fn dof_map_deduplicates_and_rejects_conflicts() {
        let mut map = DofMap::new(3, 2);
        assert_eq!(map.n_nodes, 3);
        assert_eq!(map.dim, 2);
        assert_eq!(map.n_total, 6);
        assert_eq!(map.is_fixed.len(), 6);
        assert_eq!(map.prescribed_value.len(), 6);
        assert_eq!(map.free_index.len(), 6);
        assert_eq!(map.n_free, 0);

        map.add_dirichlet(0, 0, 1.0).unwrap();
        map.add_dirichlet(0, 0, 1.0).unwrap();
        map.add_dirichlet(0, 0, 1.0 + 1e-14).unwrap();
        map.finalize();
        assert_eq!(map.n_free, 5);
        assert!(map.is_fixed[0]);
        assert_abs_diff_eq!(map.prescribed_value[0], 1.0, epsilon = 1e-14);

        let err = map.add_dirichlet(0, 0, 2.0).unwrap_err();
        assert!(matches!(
            err,
            FemError::ConflictingConstraint {
                dof: 0,
                v1: 1.0,
                v2: 2.0
            }
        ));

        // Out-of-range node and component.
        assert!(matches!(
            map.add_dirichlet(3, 0, 0.0),
            Err(FemError::Mesh(_))
        ));
        assert!(matches!(
            map.add_dirichlet(0, 2, 0.0),
            Err(FemError::Mesh(_))
        ));

        // Non-finite prescribed values.
        assert!(map.add_dirichlet(1, 0, f64::NAN).is_err());
        assert!(map.add_dirichlet(1, 0, f64::INFINITY).is_err());
        assert!(map.add_dirichlet(1, 0, f64::NEG_INFINITY).is_err());

        // Contiguous free indices and unaffected DOFs.
        map.add_dirichlet(2, 1, -0.5).unwrap();
        map.finalize();
        assert_eq!(map.n_free, 4);
        assert_eq!(map.free_index[0], None);
        assert_eq!(map.free_index[1], Some(0));
        assert_eq!(map.free_index[2], Some(1));
        assert_eq!(map.free_index[3], Some(2));
        assert_eq!(map.free_index[4], Some(3));
        assert_eq!(map.free_index[5], None);
        assert_abs_diff_eq!(map.prescribed_value[5], -0.5, epsilon = 1e-15);
    }
}
