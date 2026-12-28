use std::time::{Duration, Instant};

use crate::error::{FemError, FemResult};
use faer::linalg::solvers::Solve;
use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
use faer::sparse::{SparseColMat, Triplet};
use faer::{Mat, Side};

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
    solve_spd_triplets_inner(n, lower_triplets, rhs, &mut None)
}

/// Same solve as [`solve_spd_triplets`] while recording per-phase timings for
/// the opt-in core benchmark. Production callers use [`solve_spd_triplets`].
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn solve_spd_triplets_timed(
    n: usize,
    lower_triplets: &[(usize, usize, f64)],
    rhs: &[f64],
) -> FemResult<(Vec<f64>, SolveTimings)> {
    let mut timings = Some(SolveTimings::default());
    let solution = solve_spd_triplets_inner(n, lower_triplets, rhs, &mut timings)?;
    Ok((solution, timings.unwrap_or_default()))
}

fn solve_spd_triplets_inner(
    n: usize,
    lower_triplets: &[(usize, usize, f64)],
    rhs: &[f64],
    timings: &mut Option<SolveTimings>,
) -> FemResult<Vec<f64>> {
    let total_start = timings.is_some().then(Instant::now);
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

    let mut triplets = Vec::with_capacity(lower_triplets.len());
    for &(row, col, val) in lower_triplets {
        if row >= n || col >= n {
            return Err(FemError::SolverFailed(format!(
                "triplet index ({row}, {col}) out of bounds for size {n}"
            )));
        }
        if row < col {
            return Err(FemError::SolverFailed(format!(
                "expected lower-triangle triplet (row >= col), got ({row}, {col})"
            )));
        }
        if !val.is_finite() {
            return Err(FemError::SolverFailed(format!(
                "non-finite triplet value at ({row}, {col}): {val}"
            )));
        }
        triplets.push(Triplet::new(row, col, val));
    }

    let build_start = timings.is_some().then(Instant::now);
    if n == 0 {
        if let Some(t) = timings {
            t.total = total_start.map(|s| s.elapsed()).unwrap_or_default();
        }
        return Ok(Vec::new());
    }

    let mat = SparseColMat::<usize, f64>::try_new_from_triplets(n, n, &triplets)
        .map_err(|e| FemError::SolverFailed(format!("failed to build sparse matrix: {e}")))?;
    if let Some(t) = timings {
        t.sparse_build = build_start.map(|s| s.elapsed()).unwrap_or_default();
    }

    let symbolic_start = timings.is_some().then(Instant::now);
    let symbolic = SymbolicLlt::try_new(mat.symbolic(), Side::Lower)
        .map_err(|e| FemError::SolverFailed(format!("symbolic Cholesky failed: {e}")))?;
    if let Some(t) = timings {
        t.symbolic = symbolic_start.map(|s| s.elapsed()).unwrap_or_default();
    }

    let numeric_start = timings.is_some().then(Instant::now);
    let llt = Llt::try_new_with_symbolic(symbolic, mat.as_ref(), Side::Lower).map_err(|e| {
        FemError::SolverFailed(format!(
            "numeric Cholesky failed (non-SPD or singular): {e}"
        ))
    })?;
    if let Some(t) = timings {
        t.numeric = numeric_start.map(|s| s.elapsed()).unwrap_or_default();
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
        t.solve = solve_start.map(|s| s.elapsed()).unwrap_or_default();
    }

    let residual_start = timings.is_some().then(Instant::now);
    // Compute residual r = b - A*x with symmetric expansion of lower triangle.
    let mut ax = vec![0.0_f64; n];
    for &(row, col, val) in lower_triplets {
        ax[row] += val * x[col];
        if row != col {
            ax[col] += val * x[row];
        }
    }
    let r_norm_sq: f64 = rhs
        .iter()
        .zip(&ax)
        .map(|(b_i, ax_i)| (b_i - ax_i) * (b_i - ax_i))
        .sum();
    let b_norm_sq: f64 = rhs.iter().map(|b| b * b).sum();
    let rel_residual = r_norm_sq.sqrt() / b_norm_sq.sqrt().max(1e-30);

    if !rel_residual.is_finite() || rel_residual >= 1e-10 {
        return Err(FemError::SolverFailed(format!(
            "relative residual {rel_residual:.3e} exceeds tolerance 1e-10"
        )));
    }
    if let Some(t) = timings {
        t.residual_check = residual_start.map(|s| s.elapsed()).unwrap_or_default();
        t.total = total_start.map(|s| s.elapsed()).unwrap_or_default();
        t.relative_residual = rel_residual;
    }

    Ok(x)
}

#[cfg(test)]
mod tests {
    use super::solve_spd_triplets;
    use crate::error::FemError;
    use approx::assert_abs_diff_eq;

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
}
