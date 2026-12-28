//! Deterministic lower-triangle CSR sparse pattern, matrix assembly, and
//! free-DOF scatter maps.
//!
//! The pattern stores structural entries for the lower triangle of a symmetric
//! sparse matrix in row-major order: rows are contiguous through `row_ptr`, and
//! each row's column indices are strictly increasing and satisfy `col <= row`.
//! Duplicate or unsorted structural entries are sorted and deduplicated when the
//! pattern is built, so the resulting nonzero ordering is deterministic and
//! independent of insertion/hash/thread order.

use std::ops::Range;
use std::sync::Arc;

use crate::error::FemError;
use crate::workspace::FemWorkspace;

/// Sentinel stored in a per-cell scatter map for entries that are not part of
/// the free lower-triangle pattern (upper triangle or constrained DOF).
pub const NO_ENTRY: usize = usize::MAX;

/// Deterministic compressed sparse row pattern for a symmetric matrix's lower
/// triangle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowerCsrPattern {
    n: usize,
    row_ptr: Vec<usize>,
    col_idx: Vec<usize>,
}

impl LowerCsrPattern {
    /// Start a builder for an `n x n` lower-triangle pattern.
    pub fn builder(n: usize) -> LowerCsrPatternBuilder {
        LowerCsrPatternBuilder::new(n)
    }

    /// Build a deterministic lower-triangle pattern from structural entries.
    ///
    /// Entries must satisfy `row < n`, `col < n`, and `row >= col`; duplicates
    /// are merged and the final ordering is sorted by `(row, col)`.
    pub fn from_lower_entries<I>(n: usize, entries: I) -> Result<Self, FemError>
    where
        I: IntoIterator<Item = (usize, usize)>,
    {
        let mut builder = LowerCsrPatternBuilder::new(n);
        for (row, col) in entries {
            builder.add_entry(row, col)?;
        }
        Ok(builder.build())
    }

    /// Matrix dimension (number of rows/columns).
    pub fn n(&self) -> usize {
        self.n
    }

    /// Number of stored lower-triangle entries.
    pub fn nnz(&self) -> usize {
        self.col_idx.len()
    }

    /// Whether the pattern has no stored entries.
    pub fn is_empty(&self) -> bool {
        self.col_idx.is_empty()
    }

    /// CSR row pointers of length `n + 1`.
    pub fn row_ptr(&self) -> &[usize] {
        &self.row_ptr
    }

    /// CSR column indices of length `nnz`.
    pub fn col_idx(&self) -> &[usize] {
        &self.col_idx
    }

    /// Index range of row `row` in [`Self::col_idx`] and matching values.
    pub fn row_range(&self, row: usize) -> Range<usize> {
        self.row_ptr[row]..self.row_ptr[row + 1]
    }

    /// Position of lower-triangle entry `(row, col)` in the CSR value array.
    pub fn lookup(&self, row: usize, col: usize) -> Option<usize> {
        if row >= self.n || col > row {
            return None;
        }
        let start = self.row_ptr[row];
        let end = self.row_ptr[row + 1];
        self.col_idx[start..end]
            .binary_search(&col)
            .ok()
            .map(|offset| start + offset)
    }

    /// Iterate all `(row, col)` entries in deterministic `(row, col)` order.
    pub fn lower_entries(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (0..self.n).flat_map(move |row| {
            let start = self.row_ptr[row];
            let end = self.row_ptr[row + 1];
            self.col_idx[start..end].iter().map(move |&col| (row, col))
        })
    }
}

/// Builder that collects structural lower-triangle entries and produces a
/// deterministic sorted/deduplicated [`LowerCsrPattern`].
#[derive(Debug, Clone)]
pub struct LowerCsrPatternBuilder {
    n: usize,
    entries: Vec<(usize, usize)>,
}

impl LowerCsrPatternBuilder {
    /// Create a builder for an `n x n` lower-triangle pattern.
    pub fn new(n: usize) -> Self {
        Self {
            n,
            entries: Vec::new(),
        }
    }

    /// Create a builder with reserved capacity for `capacity` entries.
    pub fn with_capacity(n: usize, capacity: usize) -> Self {
        Self {
            n,
            entries: Vec::with_capacity(capacity),
        }
    }

    /// Add one structural lower-triangle entry.
    ///
    /// Returns [`FemError::SolverFailed`] for out-of-bounds indices or an entry
    /// strictly above the diagonal.
    pub fn add_entry(&mut self, row: usize, col: usize) -> Result<(), FemError> {
        if row >= self.n || col >= self.n {
            return Err(FemError::SolverFailed(format!(
                "triplet index ({row}, {col}) out of bounds for size {}",
                self.n
            )));
        }
        if row < col {
            return Err(FemError::SolverFailed(format!(
                "expected lower-triangle triplet (row >= col), got ({row}, {col})"
            )));
        }
        self.entries.push((row, col));
        Ok(())
    }

    /// Sort, deduplicate and compress collected entries into CSR storage.
    pub fn build(mut self) -> LowerCsrPattern {
        self.entries.sort_unstable();
        self.entries.dedup();
        let nnz = self.entries.len();
        let mut row_ptr = vec![0usize; self.n + 1];
        let mut col_idx = Vec::with_capacity(nnz);
        for &(row, col) in &self.entries {
            row_ptr[row + 1] += 1;
            col_idx.push(col);
        }
        for row in 0..self.n {
            row_ptr[row + 1] += row_ptr[row];
        }
        LowerCsrPattern {
            n: self.n,
            row_ptr,
            col_idx,
        }
    }
}

/// Numeric lower-triangle CSR matrix whose values align with a shared
/// [`LowerCsrPattern`].
#[derive(Debug, Clone)]
pub struct LowerCsrMatrix {
    pattern: Arc<LowerCsrPattern>,
    values: Vec<f64>,
}

impl LowerCsrMatrix {
    /// Allocate a zero-valued matrix for `pattern`.
    pub fn zeros(pattern: Arc<LowerCsrPattern>) -> Self {
        let values = vec![0.0_f64; pattern.nnz()];
        Self { pattern, values }
    }

    /// Build a lower-triangle matrix from `(row, col, value)` triplets.
    ///
    /// Triplets may be unsorted and may contain duplicate entries (which are
    /// summed in input order); out-of-bounds, upper-triangle, and non-finite
    /// entries return [`FemError::SolverFailed`].
    pub fn from_lower_triplets(
        n: usize,
        lower_triplets: &[(usize, usize, f64)],
    ) -> Result<Self, FemError> {
        let mut builder = LowerCsrPatternBuilder::with_capacity(n, lower_triplets.len());
        for &(row, col, value) in lower_triplets {
            builder.add_entry(row, col)?;
            if !value.is_finite() {
                return Err(FemError::SolverFailed(format!(
                    "non-finite triplet value at ({row}, {col}): {value}"
                )));
            }
        }
        let pattern = Arc::new(builder.build());
        let mut values = vec![0.0_f64; pattern.nnz()];
        for &(row, col, value) in lower_triplets {
            let position = pattern
                .lookup(row, col)
                .expect("validated triplet must exist in pattern");
            values[position] += value;
        }
        Ok(Self { pattern, values })
    }

    /// Structural lower-triangle pattern.
    pub fn pattern(&self) -> &LowerCsrPattern {
        &self.pattern
    }

    /// Shared handle to the structural pattern.
    pub fn pattern_arc(&self) -> Arc<LowerCsrPattern> {
        Arc::clone(&self.pattern)
    }

    pub(crate) fn pattern_handle(&self) -> &Arc<LowerCsrPattern> {
        &self.pattern
    }

    /// Numeric values aligned with [`LowerCsrPattern::row_ptr`]/[`LowerCsrPattern::col_idx`].
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// Mutable numeric values aligned with the CSR pattern.
    pub fn values_mut(&mut self) -> &mut [f64] {
        &mut self.values
    }

    /// Reset all numeric values to zero while preserving the pattern.
    pub fn zero(&mut self) {
        self.values.fill(0.0);
    }

    /// Position of lower-triangle entry `(row, col)` in the value array.
    pub fn lookup(&self, row: usize, col: usize) -> Option<usize> {
        self.pattern.lookup(row, col)
    }

    /// Value of stored lower-triangle entry `(row, col)`, if present.
    pub fn get(&self, row: usize, col: usize) -> Option<f64> {
        self.pattern
            .lookup(row, col)
            .map(|position| self.values[position])
    }

    /// Iterate stored entries in deterministic `(row, col)` order.
    pub fn iter_lower(&self) -> impl Iterator<Item = (usize, usize, f64)> + '_ {
        (0..self.pattern.n).flat_map(move |row| {
            let start = self.pattern.row_ptr[row];
            let end = self.pattern.row_ptr[row + 1];
            self.pattern.col_idx[start..end]
                .iter()
                .enumerate()
                .map(move |(offset, &col)| (row, col, self.values[start + offset]))
        })
    }

    /// Reject any non-finite stored value with a structured solver error.
    pub fn validate_finite(&self) -> Result<(), FemError> {
        for row in 0..self.pattern.n {
            let start = self.pattern.row_ptr[row];
            let end = self.pattern.row_ptr[row + 1];
            for (offset, &value) in self.values[start..end].iter().enumerate() {
                if !value.is_finite() {
                    let col = self.pattern.col_idx[start + offset];
                    return Err(FemError::SolverFailed(format!(
                        "non-finite triplet value at ({row}, {col}): {value}"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Lower-triangle pattern plus per-element scatter positions for free-DOF
/// assembly.
#[derive(Debug, Clone)]
pub struct FreeDofPattern {
    pattern: Arc<LowerCsrPattern>,
    cell_scatter: Vec<Vec<usize>>,
}

impl FreeDofPattern {
    /// Structural lower-triangle pattern over free DOFs.
    pub fn pattern(&self) -> &LowerCsrPattern {
        &self.pattern
    }

    /// Shared handle to the structural pattern.
    pub fn pattern_arc(&self) -> Arc<LowerCsrPattern> {
        Arc::clone(&self.pattern)
    }

    /// Allocate a zero-valued matrix aligned with this pattern.
    pub fn zeros_matrix(&self) -> LowerCsrMatrix {
        LowerCsrMatrix::zeros(Arc::clone(&self.pattern))
    }

    /// Number of elements covered by the scatter map.
    pub fn cell_count(&self) -> usize {
        self.cell_scatter.len()
    }

    /// Scatter map for element `cell_index`.
    ///
    /// Entry `i * ndof + j` holds the CSR value position for local pair
    /// `(i, j)` when both DOFs are free and `free[i] >= free[j]`, or
    /// [`NO_ENTRY`] otherwise.
    pub fn scatter_for_cell(&self, cell_index: usize) -> &[usize] {
        &self.cell_scatter[cell_index]
    }
}

/// Build a deterministic free-DOF lower-triangle pattern and per-cell scatter
/// maps from element-to-global DOF lists.
///
/// `cell_dofs` yields one slice of global DOF indices per domain cell in
/// workspace element order. `free_index` maps each global DOF to its free
/// equation index (or `None` when fixed).
pub fn build_free_dof_pattern<'a, I>(
    n_free: usize,
    cell_dofs: I,
    free_index: &[Option<usize>],
) -> Result<FreeDofPattern, FemError>
where
    I: IntoIterator<Item = &'a [usize]>,
{
    build_free_dof_pattern_with_extra_blocks(
        n_free,
        cell_dofs,
        std::iter::empty::<&'a [usize]>(),
        free_index,
    )
}

fn local_free_map(
    dofs: &[usize],
    free_index: &[Option<usize>],
) -> Result<Vec<Option<usize>>, FemError> {
    let mut local_free = Vec::with_capacity(dofs.len());
    for &global in dofs {
        let free = *free_index.get(global).ok_or_else(|| {
            FemError::SolverFailed(format!(
                "global DOF {global} out of bounds for free index map of length {}",
                free_index.len()
            ))
        })?;
        local_free.push(free);
    }
    Ok(local_free)
}

fn add_local_block_entries(
    builder: &mut LowerCsrPatternBuilder,
    local_free: &[Option<usize>],
) -> Result<(), FemError> {
    for &row in local_free {
        let Some(row) = row else {
            continue;
        };
        for &col in local_free {
            let Some(col) = col else {
                continue;
            };
            if row >= col {
                builder.add_entry(row, col)?;
            }
        }
    }
    Ok(())
}

/// Build a free-DOF lower-triangle pattern with additional non-element DOF
/// blocks (for example NTS contact slave/master facet couplings).
///
/// `extra_dof_blocks` yields slices of global DOFs whose pairwise free-DOF
/// entries are added to the pattern; no per-element scatter map is produced for
/// them. Callers can then look up `(free_row, free_col)` entries directly when
/// adding the extra block contribution.
pub fn build_free_dof_pattern_with_extra_blocks<'a, I, J>(
    n_free: usize,
    cell_dofs: I,
    extra_dof_blocks: J,
    free_index: &[Option<usize>],
) -> Result<FreeDofPattern, FemError>
where
    I: IntoIterator<Item = &'a [usize]>,
    J: IntoIterator<Item = &'a [usize]>,
{
    let mut builder = LowerCsrPatternBuilder::new(n_free);
    let mut cell_local_free: Vec<Vec<Option<usize>>> = Vec::new();

    for dofs in cell_dofs {
        let local_free = local_free_map(dofs, free_index)?;
        add_local_block_entries(&mut builder, &local_free)?;
        cell_local_free.push(local_free);
    }
    for dofs in extra_dof_blocks {
        let local_free = local_free_map(dofs, free_index)?;
        add_local_block_entries(&mut builder, &local_free)?;
    }

    let pattern = Arc::new(builder.build());
    let mut cell_scatter = Vec::with_capacity(cell_local_free.len());
    for local_free in cell_local_free {
        let ndof = local_free.len();
        let mut scatter = vec![NO_ENTRY; ndof * ndof];
        for (i, &row) in local_free.iter().enumerate() {
            let Some(row) = row else {
                continue;
            };
            for (j, &col) in local_free.iter().enumerate() {
                let Some(col) = col else {
                    continue;
                };
                if row >= col {
                    let position = pattern.lookup(row, col).ok_or_else(|| {
                        FemError::SolverFailed(format!(
                            "missing lower-triangle pattern entry ({row}, {col})"
                        ))
                    })?;
                    scatter[i * ndof + j] = position;
                }
            }
        }
        cell_scatter.push(scatter);
    }

    Ok(FreeDofPattern {
        pattern,
        cell_scatter,
    })
}

/// Build a free-DOF pattern for uniform displacement DOFs from a workspace.
pub fn build_free_dof_pattern_for_workspace(
    workspace: &FemWorkspace<'_>,
    n_free: usize,
    free_index: &[Option<usize>],
) -> Result<FreeDofPattern, FemError> {
    build_free_dof_pattern(
        n_free,
        workspace.cells().iter().map(|cell| cell.dofs.as_slice()),
        free_index,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        LowerCsrMatrix, LowerCsrPattern, NO_ENTRY, build_free_dof_pattern,
        build_free_dof_pattern_for_workspace,
    };
    use crate::dof::DofMap;
    use crate::error::FemError;
    use crate::mesh::structured_quad;
    use crate::workspace::FemWorkspace;
    use approx::assert_abs_diff_eq;

    #[test]
    fn pattern_is_sorted_deduplicated_and_insertion_order_independent() {
        let unsorted = vec![(2, 0), (0, 0), (3, 2), (2, 0), (1, 1), (3, 0), (3, 2)];
        let pattern = LowerCsrPattern::from_lower_entries(4, unsorted).unwrap();
        assert_eq!(pattern.n(), 4);
        assert_eq!(pattern.nnz(), 5);
        assert_eq!(pattern.row_ptr(), &[0, 1, 2, 3, 5]);
        assert_eq!(pattern.col_idx(), &[0, 1, 0, 0, 2]);

        let sorted =
            LowerCsrPattern::from_lower_entries(4, vec![(0, 0), (1, 1), (2, 0), (3, 0), (3, 2)])
                .unwrap();
        assert_eq!(pattern, sorted);
        assert_eq!(pattern.lookup(2, 0), Some(2));
        assert_eq!(pattern.lookup(2, 1), None);
        assert_eq!(pattern.lookup(0, 1), None);
        assert_eq!(pattern.lookup(4, 0), None);
        let entries: Vec<(usize, usize)> = pattern.lower_entries().collect();
        assert_eq!(entries, vec![(0, 0), (1, 1), (2, 0), (3, 0), (3, 2)]);

        assert!(matches!(
            LowerCsrPattern::from_lower_entries(2, [(0, 1)]),
            Err(FemError::SolverFailed(_))
        ));
        assert!(matches!(
            LowerCsrPattern::from_lower_entries(2, [(2, 0)]),
            Err(FemError::SolverFailed(_))
        ));
    }

    #[test]
    fn matrix_matches_dense_reference_and_keeps_zero_entries() {
        let triplets = [
            (2, 1, 3.0),
            (0, 0, 10.0),
            (1, 0, 2.0),
            (1, 1, 8.0),
            (2, 0, -1.0),
            (2, 2, 0.0),
            (1, 0, 0.5),
        ];
        let matrix = LowerCsrMatrix::from_lower_triplets(3, &triplets).unwrap();
        assert_eq!(matrix.pattern().nnz(), 6);
        assert_eq!(matrix.lookup(2, 2), Some(5));
        assert_abs_diff_eq!(matrix.get(2, 2).unwrap(), 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(matrix.get(1, 0).unwrap(), 2.5, epsilon = 1e-15);

        let mut dense = [[0.0_f64; 3]; 3];
        for (row, col, value) in matrix.iter_lower() {
            dense[row][col] = value;
            if row != col {
                dense[col][row] = value;
            }
        }
        let expected = [[10.0, 2.5, -1.0], [2.5, 8.0, 3.0], [-1.0, 3.0, 0.0]];
        for row in 0..3 {
            for col in 0..3 {
                assert_abs_diff_eq!(dense[row][col], expected[row][col], epsilon = 1e-15);
            }
        }
        let order: Vec<(usize, usize)> = matrix
            .iter_lower()
            .map(|(row, col, _)| (row, col))
            .collect();
        assert_eq!(order, vec![(0, 0), (1, 0), (1, 1), (2, 0), (2, 1), (2, 2)]);
    }

    #[test]
    fn matrix_rejects_non_finite_and_invalid_entries() {
        assert!(matches!(
            LowerCsrMatrix::from_lower_triplets(2, &[(0, 0, f64::NAN), (1, 1, 1.0)]),
            Err(FemError::SolverFailed(_))
        ));
        assert!(matches!(
            LowerCsrMatrix::from_lower_triplets(2, &[(0, 1, 1.0)]),
            Err(FemError::SolverFailed(_))
        ));
        assert!(matches!(
            LowerCsrMatrix::from_lower_triplets(2, &[(2, 0, 1.0)]),
            Err(FemError::SolverFailed(_))
        ));

        let mut matrix =
            LowerCsrMatrix::from_lower_triplets(2, &[(0, 0, 1.0), (1, 1, 1.0)]).unwrap();
        matrix.values_mut()[0] = f64::INFINITY;
        assert!(matches!(
            matrix.validate_finite(),
            Err(FemError::SolverFailed(_))
        ));
    }

    #[test]
    fn free_dof_pattern_scatter_matches_free_lower_triangle_entries() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let workspace = FemWorkspace::new(&mesh).unwrap();
        let mut dof_map = DofMap::new(mesh.nodes.len(), 2);
        dof_map.add_dirichlet(0, 0, 0.0).unwrap();
        dof_map.add_dirichlet(0, 1, 0.0).unwrap();
        dof_map.finalize();

        let free_pattern =
            build_free_dof_pattern_for_workspace(&workspace, dof_map.n_free, &dof_map.free_index)
                .unwrap();
        assert_eq!(free_pattern.cell_count(), 1);
        let pattern = free_pattern.pattern();
        assert_eq!(pattern.n(), dof_map.n_free);

        let cell = &workspace.cells()[0];
        let ndof = cell.dofs.len();
        let scatter = free_pattern.scatter_for_cell(0);
        assert_eq!(scatter.len(), ndof * ndof);
        for i in 0..ndof {
            let row = dof_map.free_index[cell.dofs[i]];
            for j in 0..ndof {
                let col = dof_map.free_index[cell.dofs[j]];
                let position = scatter[i * ndof + j];
                match (row, col) {
                    (Some(row), Some(col)) if row >= col => {
                        assert_eq!(Some(position), pattern.lookup(row, col));
                    }
                    _ => assert_eq!(position, NO_ENTRY),
                }
            }
        }
        assert!(!pattern.is_empty());
        let matrix = free_pattern.zeros_matrix();
        assert_eq!(matrix.values().len(), pattern.nnz());
    }

    #[test]
    fn free_dof_pattern_handles_all_fixed_dofs() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let workspace = FemWorkspace::new(&mesh).unwrap();
        let free_index = vec![None; mesh.nodes.len() * 2];
        let free_pattern = build_free_dof_pattern(
            0,
            workspace.cells().iter().map(|cell| cell.dofs.as_slice()),
            &free_index,
        )
        .unwrap();
        assert_eq!(free_pattern.pattern().n(), 0);
        assert!(free_pattern.pattern().is_empty());
        assert!(
            free_pattern
                .scatter_for_cell(0)
                .iter()
                .all(|&position| position == NO_ENTRY)
        );
    }
}
