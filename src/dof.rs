//! Degree-of-freedom numbering and Dirichlet constraint tracking.

use crate::error::FemError;

/// Maps mesh nodal components to global and free-system DOF indices.
#[derive(Debug, Clone, PartialEq)]
pub struct DofMap {
    pub n_nodes: usize,
    /// Uniform component count, or the maximum per-node DOF count for variable layouts.
    pub dim: usize,
    pub n_total: usize,
    /// Prefix-sum offsets into the global DOF space, with length `n_nodes + 1`.
    /// `node_offsets[node]` is the first global DOF of `node`, and
    /// `node_offsets[n_nodes] == n_total`.
    pub node_offsets: Vec<usize>,
    pub is_fixed: Vec<bool>,
    pub prescribed_value: Vec<f64>,
    pub free_index: Vec<Option<usize>>,
    pub n_free: usize,
}

impl DofMap {
    /// Create a new unconstrained DOF map for `n_nodes` nodes with `dim` components each.
    ///
    /// Uniform layouts preserve `dof = node * dim + comp`.
    pub fn new(n_nodes: usize, dim: usize) -> Self {
        let n_total = n_nodes * dim;
        let node_offsets = (0..=n_nodes).map(|node| node * dim).collect();
        Self {
            n_nodes,
            dim,
            n_total,
            node_offsets,
            is_fixed: vec![false; n_total],
            prescribed_value: vec![0.0; n_total],
            free_index: vec![None; n_total],
            n_free: 0,
        }
    }

    /// Create an unconstrained DOF map with an explicit per-node DOF count.
    ///
    /// Global DOFs are interleaved by node in input order, so node `n` owns the
    /// contiguous range `node_offsets[n]..node_offsets[n + 1]`. Returns
    /// [`FemError::Mesh`] if the total DOF count overflows `usize`.
    pub fn from_dof_counts(counts: &[usize]) -> Result<Self, FemError> {
        let mut node_offsets = Vec::with_capacity(counts.len() + 1);
        node_offsets.push(0);
        let mut n_total = 0usize;
        let mut dim = 0usize;
        for (node, &count) in counts.iter().enumerate() {
            n_total = n_total.checked_add(count).ok_or_else(|| {
                FemError::Mesh(format!("total DOF count overflows usize at node {node}"))
            })?;
            dim = dim.max(count);
            node_offsets.push(n_total);
        }
        Ok(Self {
            n_nodes: counts.len(),
            dim,
            n_total,
            node_offsets,
            is_fixed: vec![false; n_total],
            prescribed_value: vec![0.0; n_total],
            free_index: vec![None; n_total],
            n_free: 0,
        })
    }

    /// Number of DOFs owned by `node`, or `None` if `node` is out of bounds.
    pub fn node_dof_count(&self, node: usize) -> Option<usize> {
        if node >= self.n_nodes {
            return None;
        }
        Some(self.node_offsets[node + 1] - self.node_offsets[node])
    }

    /// Global DOF index for component `comp` at `node`.
    ///
    /// Returns [`FemError::Mesh`] for an out-of-range node or a component index
    /// outside that node's DOF count.
    pub fn dof_index(&self, node: usize, comp: usize) -> Result<usize, FemError> {
        if node >= self.n_nodes {
            return Err(FemError::Mesh(format!(
                "node index {node} out of bounds (n_nodes = {})",
                self.n_nodes
            )));
        }
        let count = self.node_offsets[node + 1] - self.node_offsets[node];
        if comp >= count {
            return Err(FemError::Mesh(format!(
                "component {comp} out of bounds for node {node} (dof_count = {count})"
            )));
        }
        Ok(self.node_offsets[node] + comp)
    }

    /// Constrain component `comp` at `node` to prescribed `value`.
    ///
    /// `comp` must be within the node's DOF count. Identical (or numerically
    /// indistinguishable within `1e-12` relative) duplicates are deduplicated;
    /// conflicting values return [`FemError::ConflictingConstraint`].
    pub fn add_dirichlet(&mut self, node: usize, comp: usize, value: f64) -> Result<(), FemError> {
        let dof = self.dof_index(node, comp)?;
        if !value.is_finite() {
            return Err(FemError::Config(format!(
                "prescribed Dirichlet value must be finite, got {value}"
            )));
        }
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

    #[test]
    fn uniform_dof_map_preserves_node_interleaved_indexing() {
        let map = DofMap::new(4, 3);
        assert_eq!(map.n_nodes, 4);
        assert_eq!(map.dim, 3);
        assert_eq!(map.n_total, 12);
        assert_eq!(map.node_offsets, vec![0, 3, 6, 9, 12]);
        for node in 0..4 {
            assert_eq!(map.node_dof_count(node), Some(3));
            for comp in 0..3 {
                assert_eq!(
                    map.dof_index(node, comp).unwrap(),
                    node * 3 + comp,
                    "uniform indexing must stay node * dim + comp"
                );
            }
        }
        assert!(map.dof_index(4, 0).is_err());
        assert!(map.dof_index(0, 3).is_err());
    }

    #[test]
    fn variable_dof_map_supports_six_and_mixed_dof_counts() {
        let six = DofMap::from_dof_counts(&[6, 6, 6, 6]).unwrap();
        assert_eq!(six.n_nodes, 4);
        assert_eq!(six.dim, 6);
        assert_eq!(six.n_total, 24);
        assert_eq!(six.node_offsets, vec![0, 6, 12, 18, 24]);
        assert_eq!(six.free_index.len(), 24);

        let map = DofMap::from_dof_counts(&[3, 6, 3, 6]).unwrap();
        assert_eq!(map.n_nodes, 4);
        assert_eq!(map.dim, 6);
        assert_eq!(map.n_total, 18);
        assert_eq!(map.node_offsets, vec![0, 3, 9, 12, 18]);
        assert_eq!(map.node_dof_count(0), Some(3));
        assert_eq!(map.node_dof_count(1), Some(6));
        assert_eq!(map.node_dof_count(2), Some(3));
        assert_eq!(map.node_dof_count(3), Some(6));
        assert_eq!(map.node_dof_count(4), None);

        // All global DOF indices are unique and contiguous.
        let mut seen = Vec::new();
        for node in 0..map.n_nodes {
            let count = map.node_dof_count(node).unwrap();
            for comp in 0..count {
                seen.push(map.dof_index(node, comp).unwrap());
            }
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..18).collect::<Vec<_>>());
        assert_eq!(map.dof_index(1, 5).unwrap(), 8);
        assert_eq!(map.dof_index(3, 0).unwrap(), 12);

        assert!(matches!(
            DofMap::from_dof_counts(&[usize::MAX, 1]),
            Err(FemError::Mesh(_))
        ));
    }

    #[test]
    fn variable_dof_map_applies_scalar_dirichlet_and_reports_conflicts() {
        let mut map = DofMap::from_dof_counts(&[3, 6, 3, 6]).unwrap();
        map.add_dirichlet(0, 2, 0.5).unwrap();
        map.add_dirichlet(1, 5, 0.0).unwrap();
        map.add_dirichlet(3, 4, -1.25).unwrap();
        // Deduplicate within tolerance.
        map.add_dirichlet(3, 4, -1.25 + 1e-14).unwrap();

        // Conflicts on variable node/component pairs report the global DOF.
        let err = map.add_dirichlet(1, 5, 1.0).unwrap_err();
        assert!(matches!(
            err,
            FemError::ConflictingConstraint {
                dof: 8,
                v1: 0.0,
                v2: 1.0
            }
        ));

        // Component bounds are per-node, not global maximum `dim`.
        assert!(matches!(
            map.add_dirichlet(0, 3, 0.0),
            Err(FemError::Mesh(_))
        ));
        assert!(matches!(
            map.add_dirichlet(1, 6, 0.0),
            Err(FemError::Mesh(_))
        ));
        assert!(matches!(
            map.add_dirichlet(4, 0, 0.0),
            Err(FemError::Mesh(_))
        ));
        assert!(map.add_dirichlet(2, 0, f64::NAN).is_err());

        map.finalize();
        assert_eq!(map.n_free, 18 - 3);
        assert_eq!(map.free_index[2], None);
        assert_eq!(map.free_index[8], None);
        assert_eq!(map.free_index[16], None);
        assert_abs_diff_eq!(map.prescribed_value[2], 0.5, epsilon = 1e-15);
        assert_abs_diff_eq!(map.prescribed_value[8], 0.0, epsilon = 1e-15);
        assert_abs_diff_eq!(map.prescribed_value[16], -1.25, epsilon = 1e-15);

        let mut free_indices: Vec<usize> = map.free_index.iter().flatten().copied().collect();
        free_indices.sort_unstable();
        assert_eq!(free_indices, (0..map.n_free).collect::<Vec<_>>());
        assert_eq!(map.free_index[0], Some(0));
        assert_eq!(map.free_index[1], Some(1));
        assert_eq!(map.free_index[3], Some(2));
    }
}
