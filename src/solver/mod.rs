use crate::error::{FemError, FemResult};
use faer::linalg::solvers::Solve;
use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
use faer::sparse::{SparseColMat, Triplet};
use faer::{Mat, Side};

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

    if n == 0 {
        return Ok(Vec::new());
    }

    let mat = SparseColMat::<usize, f64>::try_new_from_triplets(n, n, &triplets)
        .map_err(|e| FemError::SolverFailed(format!("failed to build sparse matrix: {e}")))?;

    let symbolic = SymbolicLlt::try_new(mat.symbolic(), Side::Lower)
        .map_err(|e| FemError::SolverFailed(format!("symbolic Cholesky failed: {e}")))?;

    let llt = Llt::try_new_with_symbolic(symbolic, mat.as_ref(), Side::Lower)
        .map_err(|e| FemError::SolverFailed(format!("numeric Cholesky failed (non-SPD or singular): {e}")))?;

    let mut x_mat = Mat::<f64>::from_fn(n, 1, |i, _| rhs[i]);
    llt.solve_in_place(x_mat.as_mut());

    let x: Vec<f64> = (0..n).map(|i| x_mat[(i, 0)]).collect();
    if x.iter().any(|xi| !xi.is_finite()) {
        return Err(FemError::SolverFailed(
            "solution contains non-finite values".to_string(),
        ));
    }

    // Compute residual r = b - A*x with symmetric expansion of lower triangle.
    let mut r_norm_sq = 0.0_f64;
    for (i, &b_i) in rhs.iter().enumerate() {
        let mut ax_i = 0.0_f64;
        for &(row, col, val) in lower_triplets {
            if row == i {
                ax_i += val * x[col];
            }
            if col == i && row != col {
                ax_i += val * x[row];
            }
        }
        let r_i = b_i - ax_i;
        r_norm_sq += r_i * r_i;
    }
    let b_norm_sq: f64 = rhs.iter().map(|b| b * b).sum();
    let rel_residual = r_norm_sq.sqrt() / b_norm_sq.sqrt().max(1e-30);

    if !rel_residual.is_finite() || rel_residual >= 1e-10 {
        return Err(FemError::SolverFailed(format!(
            "relative residual {rel_residual:.3e} exceeds tolerance 1e-10"
        )));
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
