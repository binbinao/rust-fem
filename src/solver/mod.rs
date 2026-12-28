use std::sync::Arc;
use std::time::{Duration, Instant};

use faer::linalg::solvers::Solve;
use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
use faer::sparse::{SparseColMatRef, SymbolicSparseColMat};
use faer::{Mat, Side};

use crate::error::{FemError, FemResult};
use crate::sparse::{LowerCsrMatrix, LowerCsrPattern};

/// Residual acceptance policy shared by the sparse solver and assembly
/// post-processing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResidualCheck {
    /// Scale the free-DOF residual by the RHS/internal-force norms
    /// (continuum default).
    RelativeToRhs,
    /// Normwise backward error `||r|| / (||K||_F ||u|| + ||b||)` for
    /// ill-conditioned thin-shell systems.
    BackwardError,
}

/// Frobenius norm of the symmetric matrix held as its lower triangle.
pub(crate) fn symmetric_frobenius_norm(matrix: &LowerCsrMatrix) -> f64 {
    let mut norm_sq = 0.0;
    for (row, col, value) in matrix.iter_lower() {
        norm_sq += if row == col {
            value * value
        } else {
            2.0 * value * value
        };
    }
    norm_sq.sqrt()
}

/// Phase timings for the crate-private opt-in benchmark solver path.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct SolveTimings {
    pub(crate) sparse_build: Duration,
    pub(crate) symbolic: Duration,
    pub(crate) numeric: Duration,
    pub(crate) solve: Duration,
    pub(crate) residual_check: Duration,
    pub(crate) total: Duration,
    pub(crate) relative_residual: f64,
}

struct SymbolicCache {
    pattern: Arc<LowerCsrPattern>,
    csc_symbolic: SymbolicSparseColMat<usize>,
    symbolic_llt: SymbolicLlt<usize>,
    lower_to_csc: Vec<usize>,
}

/// Reusable sparse SPD solver that caches the symbolic `LLᵀ` factorization for
/// the lower-triangle CSR pattern it was last used with.
///
/// When the matrix pattern is unchanged, numeric factorization reuses the
/// cached [`SymbolicLlt`]. A changed pattern triggers a fresh symbolic
/// factorization; symbolic/numeric failure clears the cache and returns a
/// structured [`FemError::SolverFailed`] so the next solve rebuilds safely.
pub struct SpdSolver {
    cache: Option<SymbolicCache>,
    csc_values: Vec<f64>,
    #[cfg(test)]
    symbolic_builds: usize,
}

impl Default for SpdSolver {
    fn default() -> Self {
        Self::new()
    }
}

impl SpdSolver {
    /// Create a solver handle with no cached symbolic factorization.
    pub fn new() -> Self {
        Self {
            cache: None,
            csc_values: Vec::new(),
            #[cfg(test)]
            symbolic_builds: 0,
        }
    }

    /// Drop the cached symbolic factorization and scratch values.
    pub fn clear_symbolic(&mut self) {
        self.cache = None;
        self.csc_values.clear();
    }

    /// Solve `A x = b` for a symmetric positive-definite lower-triangle CSR
    /// matrix, reusing symbolic factorization when the pattern is unchanged.
    ///
    /// Equation indices are validated from the pattern; non-finite matrix/rhs
    /// values, non-SPD factorizations, non-finite solutions, and relative
    /// residuals above `1e-10` return [`FemError::SolverFailed`].
    pub fn solve(&mut self, matrix: &LowerCsrMatrix, rhs: &[f64]) -> FemResult<Vec<f64>> {
        self.solve_with_check(matrix, rhs, ResidualCheck::RelativeToRhs)
    }

    /// Same solve as [`Self::solve`] while recording per-phase timings for the
    /// opt-in core benchmark.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn solve_timed(
        &mut self,
        matrix: &LowerCsrMatrix,
        rhs: &[f64],
    ) -> FemResult<(Vec<f64>, SolveTimings)> {
        let mut timings = Some(SolveTimings::default());
        let (solution, _) =
            self.solve_inner(matrix, rhs, &mut timings, ResidualCheck::RelativeToRhs)?;
        Ok((solution, timings.unwrap_or_default()))
    }

    /// Solve using an explicit residual acceptance policy.
    ///
    /// [`ResidualCheck::BackwardError`] uses the normwise backward error
    /// `||b - A x||_2 / (||A||_F ||x||_2 + ||b||_2)` instead of the RHS-relative
    /// residual. Thin Reissner–Mindlin shells have a physical transverse-shear
    /// penalty ratio of order `(L/t)^2`, so a rounded f64 solution can have an
    /// RHS-relative residual above `1e-10` while remaining backward stable to
    /// machine precision.
    pub(crate) fn solve_with_check(
        &mut self,
        matrix: &LowerCsrMatrix,
        rhs: &[f64],
        check: ResidualCheck,
    ) -> FemResult<Vec<f64>> {
        let (solution, _) = self.solve_inner(matrix, rhs, &mut None, check)?;
        Ok(solution)
    }

    fn solve_inner(
        &mut self,
        matrix: &LowerCsrMatrix,
        rhs: &[f64],
        timings: &mut Option<SolveTimings>,
        check: ResidualCheck,
    ) -> FemResult<(Vec<f64>, f64)> {
        let total_start = timings.is_some().then(Instant::now);
        let pattern = matrix.pattern();
        let n = pattern.n();
        validate_rhs(n, rhs)?;
        matrix.validate_finite()?;

        if n == 0 {
            if let Some(t) = timings {
                t.total = total_start.map(|start| start.elapsed()).unwrap_or_default();
            }
            return Ok((Vec::new(), 0.0));
        }

        let build_start = timings.is_some().then(Instant::now);
        let reuse_symbolic = match &self.cache {
            Some(cache) => {
                Arc::ptr_eq(&cache.pattern, matrix.pattern_handle())
                    || cache.pattern.as_ref() == pattern
            }
            None => false,
        };

        if !reuse_symbolic {
            let (csc_symbolic, lower_to_csc) = build_csc_lower_symbolic(pattern)?;
            let symbolic_start = timings.is_some().then(Instant::now);
            let symbolic_llt = match SymbolicLlt::try_new(csc_symbolic.as_ref(), Side::Lower) {
                Ok(symbolic) => symbolic,
                Err(err) => {
                    self.clear_symbolic();
                    return Err(FemError::SolverFailed(format!(
                        "symbolic Cholesky failed: {err}"
                    )));
                }
            };
            if let Some(t) = timings {
                t.symbolic = symbolic_start
                    .map(|start| start.elapsed())
                    .unwrap_or_default();
            }
            self.cache = Some(SymbolicCache {
                pattern: matrix.pattern_arc(),
                csc_symbolic,
                symbolic_llt,
                lower_to_csc,
            });
            self.csc_values.clear();
            self.csc_values.resize(pattern.nnz(), 0.0);
            #[cfg(test)]
            {
                self.symbolic_builds += 1;
            }
        } else if self.csc_values.len() != pattern.nnz() {
            self.csc_values.resize(pattern.nnz(), 0.0);
        }

        {
            let cache = self.cache.as_ref().expect("symbolic cache ensured above");
            for (lower_position, &value) in matrix.values().iter().enumerate() {
                self.csc_values[cache.lower_to_csc[lower_position]] = value;
            }
        }
        if let Some(t) = timings {
            t.sparse_build = build_start.map(|start| start.elapsed()).unwrap_or_default();
        }

        let numeric_start = timings.is_some().then(Instant::now);
        let mat = {
            let cache = self.cache.as_ref().expect("symbolic cache ensured above");
            SparseColMatRef::<usize, f64>::new(cache.csc_symbolic.as_ref(), &self.csc_values)
        };
        let llt = match Llt::try_new_with_symbolic(
            self.cache
                .as_ref()
                .expect("symbolic cache ensured above")
                .symbolic_llt
                .clone(),
            mat,
            Side::Lower,
        ) {
            Ok(llt) => llt,
            Err(err) => {
                self.clear_symbolic();
                return Err(FemError::SolverFailed(format!(
                    "numeric Cholesky failed (non-SPD or singular): {err}"
                )));
            }
        };
        if let Some(t) = timings {
            t.numeric = numeric_start
                .map(|start| start.elapsed())
                .unwrap_or_default();
        }

        let solve_start = timings.is_some().then(Instant::now);
        let mut x_mat = Mat::<f64>::from_fn(n, 1, |i, _| rhs[i]);
        llt.solve_in_place(x_mat.as_mut());

        let x: Vec<f64> = (0..n).map(|i| x_mat[(i, 0)]).collect();
        if x.iter().any(|xi| !xi.is_finite()) {
            return Err(FemError::SolverFailed(
                "solution contains non-finite values".to_string(),
            ));
        }
        if let Some(t) = timings {
            t.solve = solve_start.map(|start| start.elapsed()).unwrap_or_default();
        }

        let residual_start = timings.is_some().then(Instant::now);
        // Compute residual r = b - A*x with symmetric expansion of the lower triangle.
        let mut ax = vec![0.0_f64; n];
        let values = matrix.values();
        for row in 0..n {
            let start = pattern.row_ptr()[row];
            let end = pattern.row_ptr()[row + 1];
            for (&col, &value) in pattern.col_idx()[start..end]
                .iter()
                .zip(&values[start..end])
            {
                ax[row] += value * x[col];
                if row != col {
                    ax[col] += value * x[row];
                }
            }
        }
        let r_norm_sq: f64 = rhs
            .iter()
            .zip(&ax)
            .map(|(b_i, ax_i)| (b_i - ax_i) * (b_i - ax_i))
            .sum();
        let r_norm = r_norm_sq.sqrt();
        let b_norm = rhs.iter().map(|b| b * b).sum::<f64>().sqrt();
        let rel_residual = match check {
            ResidualCheck::RelativeToRhs => r_norm / b_norm.max(1e-30),
            ResidualCheck::BackwardError => {
                let x_norm = x.iter().map(|v| v * v).sum::<f64>().sqrt();
                let a_norm = symmetric_frobenius_norm(matrix);
                r_norm / (a_norm * x_norm + b_norm).max(1e-30)
            }
        };

        if !rel_residual.is_finite() || rel_residual >= 1e-10 {
            return Err(FemError::SolverFailed(match check {
                ResidualCheck::RelativeToRhs => {
                    format!("relative residual {rel_residual:.3e} exceeds tolerance 1e-10")
                }
                ResidualCheck::BackwardError => {
                    format!("relative backward error {rel_residual:.3e} exceeds tolerance 1e-10")
                }
            }));
        }
        if let Some(t) = timings {
            t.residual_check = residual_start
                .map(|start| start.elapsed())
                .unwrap_or_default();
            t.total = total_start.map(|start| start.elapsed()).unwrap_or_default();
            t.relative_residual = rel_residual;
        }

        Ok((x, rel_residual))
    }
}

fn validate_rhs(n: usize, rhs: &[f64]) -> FemResult<()> {
    if rhs.len() != n {
        return Err(FemError::SolverFailed(format!(
            "rhs length {} does not match system size {n}",
            rhs.len()
        )));
    }
    if rhs.iter().any(|b| !b.is_finite()) {
        return Err(FemError::SolverFailed(
            "rhs contains non-finite values".to_string(),
        ));
    }
    Ok(())
}

/// Convert a lower-triangle CSR pattern into a sorted lower-triangle CSC
/// symbolic structure plus a mapping from lower-CSR value positions to CSC
/// value positions.
fn build_csc_lower_symbolic(
    pattern: &LowerCsrPattern,
) -> FemResult<(SymbolicSparseColMat<usize>, Vec<usize>)> {
    let n = pattern.n();
    let nnz = pattern.nnz();
    let mut col_counts = vec![0usize; n];
    for &col in pattern.col_idx() {
        col_counts[col] += 1;
    }
    let mut col_ptr = vec![0usize; n + 1];
    for col in 0..n {
        col_ptr[col + 1] = col_ptr[col] + col_counts[col];
    }
    let mut cursor = col_ptr[..n].to_vec();
    let mut row_idx = vec![0usize; nnz];
    let mut lower_to_csc = vec![0usize; nnz];
    for row in 0..n {
        let start = pattern.row_ptr()[row];
        let end = pattern.row_ptr()[row + 1];
        for (offset, &col) in pattern.col_idx()[start..end].iter().enumerate() {
            let lower_position = start + offset;
            let csc_position = cursor[col];
            cursor[col] += 1;
            row_idx[csc_position] = row;
            lower_to_csc[lower_position] = csc_position;
        }
    }
    let csc_symbolic = SymbolicSparseColMat::<usize>::new_checked(n, n, col_ptr, None, row_idx);
    Ok((csc_symbolic, lower_to_csc))
}

/// Solves a symmetric positive-definite linear system `A x = b` given by
/// lower-triangle triplets (`row >= col`) and a right-hand side `rhs`.
///
/// Only lower-triangle entries are passed to the Cholesky factorization with
/// `Side::Lower`. The solution is verified against the symmetrically expanded
/// matrix `A` via the relative 2-norm residual `||b - A*x|| / max(||b||, 1e-30) < 1e-10`.
pub fn solve_spd_triplets(
    n: usize,
    lower_triplets: &[(usize, usize, f64)],
    rhs: &[f64],
) -> FemResult<Vec<f64>> {
    validate_rhs(n, rhs)?;
    let matrix = LowerCsrMatrix::from_lower_triplets(n, lower_triplets)?;
    let mut solver = SpdSolver::new();
    solver.solve(&matrix, rhs)
}

#[cfg(test)]
mod tests {
    use super::{SpdSolver, solve_spd_triplets};
    use crate::error::FemError;
    use crate::sparse::{LowerCsrMatrix, LowerCsrPattern};
    use approx::assert_abs_diff_eq;
    use std::sync::Arc;

    fn matrix_with_values(
        pattern: &Arc<LowerCsrPattern>,
        entries: &[(usize, usize, f64)],
    ) -> LowerCsrMatrix {
        let mut matrix = LowerCsrMatrix::zeros(Arc::clone(pattern));
        for &(row, col, value) in entries {
            let position = pattern
                .lookup(row, col)
                .expect("test matrix entry must be in pattern");
            matrix.values_mut()[position] = value;
        }
        matrix
    }

    #[test]
    fn solves_known_2x2_spd_system() {
        // A = [[4, 1], [1, 3]], b = [1, 2] -> x = [1/11, 7/11]
        let lower_triplets = [(0, 0, 4.0), (1, 0, 1.0), (1, 1, 3.0)];
        let rhs = [1.0, 2.0];

        let x = solve_spd_triplets(2, &lower_triplets, &rhs).expect("SPD solve should succeed");

        assert_eq!(x.len(), 2);
        assert_abs_diff_eq!(x[0], 1.0 / 11.0, epsilon = 1e-14);
        assert_abs_diff_eq!(x[1], 7.0 / 11.0, epsilon = 1e-14);
    }

    #[test]
    fn rejects_non_spd_or_singular_matrix() {
        // Indefinite: A = [[1, 2], [2, 1]]
        let indefinite = [(0, 0, 1.0), (1, 0, 2.0), (1, 1, 1.0)];
        let res_indef = solve_spd_triplets(2, &indefinite, &[1.0, 1.0]);
        assert!(res_indef.is_err(), "indefinite matrix must be rejected");

        // Singular: A = [[1, 1], [1, 1]]
        let singular = [(0, 0, 1.0), (1, 0, 1.0), (1, 1, 1.0)];
        let res_sing = solve_spd_triplets(2, &singular, &[1.0, 1.0]);
        assert!(res_sing.is_err(), "singular matrix must be rejected");
    }

    #[test]
    fn assembles_diagonal_symmetry_from_lower_only() {
        // A = [[10, 2, -1], [2, 8, 3], [-1, 3, 12]] (diagonally dominant SPD)
        // Only lower-triangle entries are provided.
        let lower_triplets = [
            (0, 0, 10.0),
            (1, 0, 2.0),
            (2, 0, -1.0),
            (1, 1, 8.0),
            (2, 1, 3.0),
            (2, 2, 12.0),
        ];
        let expected_x = [1.0, -2.0, 3.0];
        // b = A * expected_x = [3, -5, 29]
        let rhs = [3.0, -5.0, 29.0];

        let x = solve_spd_triplets(3, &lower_triplets, &rhs).expect("SPD solve should succeed");

        assert_eq!(x.len(), 3);
        for i in 0..3 {
            assert_abs_diff_eq!(x[i], expected_x[i], epsilon = 1e-12);
        }

        // Verify A*x = b under full symmetric expansion of lower_triplets
        let mut ax = [0.0_f64; 3];
        for &(r, c, v) in &lower_triplets {
            ax[r] += v * x[c];
            if r != c {
                ax[c] += v * x[r];
            }
        }
        for i in 0..3 {
            assert_abs_diff_eq!(ax[i], rhs[i], epsilon = 1e-12);
        }
    }

    #[test]
    fn rejects_invalid_input_indices_and_non_finite_values() {
        let out_of_bounds = [(0, 0, 2.0), (2, 0, 1.0), (1, 1, 2.0)];
        assert!(solve_spd_triplets(2, &out_of_bounds, &[1.0, 1.0]).is_err());

        let nan_val = [(0, 0, f64::NAN), (1, 1, 1.0)];
        assert!(solve_spd_triplets(2, &nan_val, &[1.0, 1.0]).is_err());

        let bad_rhs_len = [(0, 0, 1.0)];
        assert!(matches!(
            solve_spd_triplets(2, &bad_rhs_len, &[1.0]),
            Err(FemError::SolverFailed(_))
        ));
    }

    #[test]
    fn reuses_symbolic_factorization_and_safely_rebuilds_on_pattern_change_or_failure() {
        let pattern =
            Arc::new(LowerCsrPattern::from_lower_entries(2, [(0, 0), (1, 0), (1, 1)]).unwrap());
        let matrix_a = matrix_with_values(&pattern, &[(0, 0, 4.0), (1, 0, 1.0), (1, 1, 3.0)]);
        let matrix_b = matrix_with_values(&pattern, &[(0, 0, 5.0), (1, 0, -1.0), (1, 1, 4.0)]);

        let mut solver = SpdSolver::new();
        let x_a = solver.solve(&matrix_a, &[1.0, 2.0]).unwrap();
        assert_abs_diff_eq!(x_a[0], 1.0 / 11.0, epsilon = 1e-14);
        assert_abs_diff_eq!(x_a[1], 7.0 / 11.0, epsilon = 1e-14);
        assert_eq!(solver.symbolic_builds, 1);

        // Same pattern, new numeric values: symbolic factorization is reused.
        let rhs_b = [5.0 / 9.0, 17.0 / 18.0];
        let x_b = solver.solve(&matrix_b, &rhs_b).unwrap();
        assert_abs_diff_eq!(x_b[0], 1.0 / 6.0, epsilon = 1e-13);
        assert_abs_diff_eq!(x_b[1], 5.0 / 18.0, epsilon = 1e-13);
        assert_eq!(solver.symbolic_builds, 1);

        // Structurally different pattern: symbolic factorization is rebuilt.
        let matrix_c = LowerCsrMatrix::from_lower_triplets(
            3,
            &[
                (0, 0, 10.0),
                (1, 0, 2.0),
                (1, 1, 8.0),
                (2, 0, -1.0),
                (2, 1, 3.0),
                (2, 2, 12.0),
            ],
        )
        .unwrap();
        let x_c = solver.solve(&matrix_c, &[3.0, -5.0, 29.0]).unwrap();
        assert_abs_diff_eq!(x_c[0], 1.0, epsilon = 1e-12);
        assert_abs_diff_eq!(x_c[1], -2.0, epsilon = 1e-12);
        assert_abs_diff_eq!(x_c[2], 3.0, epsilon = 1e-12);
        assert_eq!(solver.symbolic_builds, 2);

        // Numeric factorization failure returns a structured error and clears
        // the cache; the next valid solve rebuilds symbolic safely.
        let bad = LowerCsrMatrix::from_lower_triplets(2, &[(0, 0, 1.0), (1, 0, 2.0), (1, 1, 1.0)])
            .unwrap();
        let err = solver.solve(&bad, &[1.0, 1.0]).unwrap_err();
        assert!(matches!(err, FemError::SolverFailed(_)), "got {err:?}");
        assert!(err.to_string().contains("non-SPD"));
        assert!(solver.cache.is_none());

        let x_rebuilt = solver.solve(&matrix_a, &[1.0, 2.0]).unwrap();
        assert_abs_diff_eq!(x_rebuilt[0], 1.0 / 11.0, epsilon = 1e-14);
        assert_abs_diff_eq!(x_rebuilt[1], 7.0 / 11.0, epsilon = 1e-14);
        // The failed 2x2 pattern itself required a symbolic build before its
        // numeric factorization failed; the subsequent solve rebuilds too.
        assert_eq!(solver.symbolic_builds, 4);
    }

    #[test]
    fn matrix_solver_rejects_non_finite_values_rhs_and_empty_systems() {
        let mut solver = SpdSolver::new();
        let empty = LowerCsrMatrix::from_lower_triplets(0, &[]).unwrap();
        assert!(solver.solve(&empty, &[]).unwrap().is_empty());
        assert!(matches!(
            solver.solve(&empty, &[1.0]),
            Err(FemError::SolverFailed(_))
        ));

        let pattern =
            Arc::new(LowerCsrPattern::from_lower_entries(2, [(0, 0), (1, 0), (1, 1)]).unwrap());
        let mut matrix = matrix_with_values(&pattern, &[(0, 0, 4.0), (1, 0, 1.0), (1, 1, 3.0)]);
        matrix.values_mut()[0] = f64::NAN;
        assert!(matches!(
            solver.solve(&matrix, &[1.0, 2.0]),
            Err(FemError::SolverFailed(_))
        ));

        let valid = matrix_with_values(&pattern, &[(0, 0, 4.0), (1, 0, 1.0), (1, 1, 3.0)]);
        assert!(matches!(
            solver.solve(&valid, &[f64::INFINITY, 2.0]),
            Err(FemError::SolverFailed(_))
        ));
    }
}
