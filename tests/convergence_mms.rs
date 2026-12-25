//! Manufactured Solution Method (MMS) convergence-order verification
//! for Tri3, Quad4, Tet4, and Hex8 elements using exact quadratic
//! displacement fields on `[0, L]^d` with Dirichlet boundary conditions
//! and constant exact body force `b = -div(sigma(u*))`.

use approx::assert_abs_diff_eq;
use nalgebra::DMatrix;
use rust_fem::assembly::assemble_and_solve;
use rust_fem::element::element_for_cell;
use rust_fem::material::{ConstitutiveModel, ElasticityKind, LinearElastic};
use rust_fem::mesh::{Mesh, structured_hex, structured_quad};

const L2D: f64 = 2.0;
const L3D: f64 = 1.0;

// 2D coefficients: u_x = c1*x^2 + c2*x*y, u_y = c3*y^2 + c4*x*y.
const C1: f64 = 0.01;
const C2: f64 = 0.004;
const C3: f64 = -0.006;
const C4: f64 = 0.003;

// 3D coefficients:
// u_x = c1*x^2 + c2*x*y + c5*x*z
// u_y = c3*y^2 + c4*x*y + c6*y*z
// u_z = c7*z^2 + c8*x*z + c9*y*z
const D1: f64 = 0.01;
const D2: f64 = 0.004;
const D3: f64 = -0.006;
const D4: f64 = 0.003;
const D5: f64 = 0.002;
const D6: f64 = -0.003;
const D7: f64 = 0.005;
const D8: f64 = -0.002;
const D9: f64 = 0.004;

fn exact_disp_2d(x: f64, y: f64) -> [f64; 2] {
    [C1 * x * x + C2 * x * y, C3 * y * y + C4 * x * y]
}

/// Analytical displacement gradient `grad[i][j] = du_i / dx_j` in 2D.
fn exact_grad_2d(x: f64, y: f64) -> [[f64; 2]; 2] {
    [
        [2.0 * C1 * x + C2 * y, C2 * x],
        [C4 * y, C4 * x + 2.0 * C3 * y],
    ]
}

/// Voigt strain `[eps_xx, eps_yy, gamma_xy]`.
fn exact_strain_2d(x: f64, y: f64) -> Vec<f64> {
    vec![
        2.0 * C1 * x + C2 * y,
        C4 * x + 2.0 * C3 * y,
        C2 * x + C4 * y,
    ]
}

fn exact_disp_3d(x: f64, y: f64, z: f64) -> [f64; 3] {
    [
        D1 * x * x + D2 * x * y + D5 * x * z,
        D3 * y * y + D4 * x * y + D6 * y * z,
        D7 * z * z + D8 * x * z + D9 * y * z,
    ]
}

/// Analytical displacement gradient `grad[i][j] = du_i / dx_j` in 3D.
fn exact_grad_3d(x: f64, y: f64, z: f64) -> [[f64; 3]; 3] {
    [
        [2.0 * D1 * x + D2 * y + D5 * z, D2 * x, D5 * x],
        [D4 * y, 2.0 * D3 * y + D4 * x + D6 * z, D6 * y],
        [D8 * z, D9 * z, 2.0 * D7 * z + D8 * x + D9 * y],
    ]
}

/// Voigt strain `[eps_xx, eps_yy, eps_zz, gamma_xy, gamma_yz, gamma_zx]`.
fn exact_strain_3d(x: f64, y: f64, z: f64) -> Vec<f64> {
    let g = exact_grad_3d(x, y, z);
    vec![
        g[0][0],
        g[1][1],
        g[2][2],
        g[0][1] + g[1][0],
        g[1][2] + g[2][1],
        g[2][0] + g[0][2],
    ]
}

/// Constant body force `b = -div(sigma)` for 2D PlaneStrain material.
fn body_force_2d(mat: &LinearElastic) -> [f64; 3] {
    let deps_dx = [2.0 * C1, C4, C2];
    let deps_dy = [C2, 2.0 * C3, C4];
    let dsig_x = mat.stress(&deps_dx);
    let dsig_y = mat.stress(&deps_dy);
    // Stress Voigt order: [sigma_xx, sigma_yy, tau_xy]
    [-(dsig_x[0] + dsig_y[2]), -(dsig_x[2] + dsig_y[1]), 0.0]
}

/// Constant body force `b = -div(sigma)` for 3D material.
fn body_force_3d(mat: &LinearElastic) -> [f64; 3] {
    let deps_dx = [2.0 * D1, D4, D8, D2, 0.0, D5];
    let deps_dy = [D2, 2.0 * D3, D9, D4, D6, 0.0];
    let deps_dz = [D5, D6, 2.0 * D7, 0.0, D9, D8];
    let dsig_x = mat.stress(&deps_dx);
    let dsig_y = mat.stress(&deps_dy);
    let dsig_z = mat.stress(&deps_dz);
    // Stress Voigt order: [sigma_xx, sigma_yy, sigma_zz, tau_xy, tau_yz, tau_zx]
    [
        -(dsig_x[0] + dsig_y[3] + dsig_z[5]),
        -(dsig_x[3] + dsig_y[1] + dsig_z[4]),
        -(dsig_x[5] + dsig_y[4] + dsig_z[2]),
    ]
}

/// 4th-order central finite-difference divergence of exact Cauchy stress.
fn fd_div_stress(mat: &dyn ConstitutiveModel, p: [f64; 3], dim: usize, h: f64) -> [f64; 3] {
    let stress_at = |q: [f64; 3]| -> Vec<f64> {
        if dim == 2 {
            mat.stress(&exact_strain_2d(q[0], q[1]))
        } else {
            mat.stress(&exact_strain_3d(q[0], q[1], q[2]))
        }
    };
    let d_stress = |axis: usize| -> Vec<f64> {
        let offsets = [(-2.0, 1.0), (-1.0, -8.0), (1.0, 8.0), (2.0, -1.0)];
        let mut acc = vec![0.0; mat.strain_dim()];
        for (mult, coeff) in offsets {
            let mut q = p;
            q[axis] += mult * h;
            let s = stress_at(q);
            for (a, &val) in s.iter().enumerate() {
                acc[a] += coeff * val;
            }
        }
        for v in &mut acc {
            *v /= 12.0 * h;
        }
        acc
    };
    let ds_dx = d_stress(0);
    let ds_dy = d_stress(1);
    if dim == 2 {
        [-ds_dx[0] - ds_dy[2], -ds_dx[2] - ds_dy[1], 0.0]
    } else {
        let ds_dz = d_stress(2);
        [
            -(ds_dx[0] + ds_dy[3] + ds_dz[5]),
            -(ds_dx[3] + ds_dy[1] + ds_dz[4]),
            -(ds_dx[5] + ds_dy[4] + ds_dz[2]),
        ]
    }
}

/// Discrete displacement gradient `du_i/dx_j` extracted from `B` entries.
fn discrete_grad_from_b(b: &DMatrix<f64>, u_e: &[f64], dim: usize) -> Vec<f64> {
    let mut grad = vec![0.0; dim * dim];
    if dim == 2 {
        // B row 0 col 2a = dN_a/dx, row 1 col 2a+1 = dN_a/dy,
        // row 2 col 2a = dN_a/dy, row 2 col 2a+1 = dN_a/dx.
        for a in 0..(u_e.len() / 2) {
            let ux = u_e[2 * a];
            let uy = u_e[2 * a + 1];
            grad[0] += b[(0, 2 * a)] * ux; // du_x/dx
            grad[1] += b[(2, 2 * a)] * ux; // du_x/dy
            grad[2] += b[(2, 2 * a + 1)] * uy; // du_y/dx
            grad[3] += b[(1, 2 * a + 1)] * uy; // du_y/dy
        }
    } else {
        // 3D B rows: [eps_xx, eps_yy, eps_zz, gamma_xy, gamma_yz, gamma_zx]
        for a in 0..(u_e.len() / 3) {
            let ux = u_e[3 * a];
            let uy = u_e[3 * a + 1];
            let uz = u_e[3 * a + 2];
            grad[0] += b[(0, 3 * a)] * ux; // du_x/dx
            grad[1] += b[(3, 3 * a)] * ux; // du_x/dy
            grad[2] += b[(5, 3 * a)] * ux; // du_x/dz

            grad[3] += b[(3, 3 * a + 1)] * uy; // du_y/dx
            grad[4] += b[(1, 3 * a + 1)] * uy; // du_y/dy
            grad[5] += b[(4, 3 * a + 1)] * uy; // du_y/dz

            grad[6] += b[(5, 3 * a + 2)] * uz; // du_z/dx
            grad[7] += b[(4, 3 * a + 2)] * uz; // du_z/dy
            grad[8] += b[(2, 3 * a + 2)] * uz; // du_z/dz
        }
    }
    grad
}

fn run_mms_case_2d(cell_tri: bool, nx: usize) -> (f64, f64) {
    let mat = LinearElastic::new(210e9, 0.3, ElasticityKind::PlaneStrain).unwrap();
    let mesh: Mesh = structured_quad(nx, nx, L2D, L2D, cell_tri);
    let dim = 2;

    let mut dirichlet = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        let on_boundary = p[0].abs() < 1e-12
            || (p[0] - L2D).abs() < 1e-12
            || p[1].abs() < 1e-12
            || (p[1] - L2D).abs() < 1e-12;
        if on_boundary {
            let u = exact_disp_2d(p[0], p[1]);
            dirichlet.push((node, 0, u[0]));
            dirichlet.push((node, 1, u[1]));
        }
    }

    let bf = body_force_2d(&mat);
    let res =
        assemble_and_solve(&mesh, &mat, &dirichlet, &[], &[], bf).expect("2D MMS solve failed");
    assert!(
        res.relative_residual < 1e-9,
        "2D relative residual {} >= 1e-9",
        res.relative_residual
    );

    let mut l2_sq = 0.0;
    let mut h1_sq = 0.0;

    for cell in mesh.domain_cells() {
        let elem = element_for_cell(cell.cell_type).unwrap();
        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
        let mut u_e = Vec::with_capacity(cell.nodes.len() * dim);
        for &n in &cell.nodes {
            u_e.push(res.u_full[n * dim]);
            u_e.push(res.u_full[n * dim + 1]);
        }

        let resp = elem.compute(&coords, &mat).unwrap();
        for gp in &resp.gauss {
            let nat = &gp.local_coords;
            let n_a = elem.shape_at(nat);
            let mut x_gp = [0.0; 3];
            for (a, &na) in n_a.iter().enumerate() {
                for k in 0..dim {
                    x_gp[k] += na * coords[a][k];
                }
            }
            let u_star = exact_disp_2d(x_gp[0], x_gp[1]);
            let mut u_h = [0.0; 2];
            for (a, &na) in n_a.iter().enumerate() {
                for i in 0..dim {
                    u_h[i] += na * u_e[a * dim + i];
                }
            }

            let b = elem.strain_disp_at(nat, &coords).unwrap();
            let grad_h = discrete_grad_from_b(&b, &u_e, dim);
            let grad_s = exact_grad_2d(x_gp[0], x_gp[1]);

            let dv = gp.weight * gp.det_j;
            l2_sq += dv * ((u_star[0] - u_h[0]).powi(2) + (u_star[1] - u_h[1]).powi(2));
            for i in 0..dim {
                for j in 0..dim {
                    let dg = grad_s[i][j] - grad_h[dim * i + j];
                    h1_sq += dv * dg * dg;
                }
            }
        }
    }

    (l2_sq.sqrt(), h1_sq.sqrt())
}

fn run_mms_case_3d(cell_tet: bool, n: usize) -> (f64, f64) {
    let mat = LinearElastic::new(210e9, 0.3, ElasticityKind::ThreeDimensional).unwrap();
    let mesh: Mesh = structured_hex(n, n, n, L3D, L3D, L3D, cell_tet);
    let dim = 3;

    let mut dirichlet = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        let on_boundary = p[0].abs() < 1e-12
            || (p[0] - L3D).abs() < 1e-12
            || p[1].abs() < 1e-12
            || (p[1] - L3D).abs() < 1e-12
            || p[2].abs() < 1e-12
            || (p[2] - L3D).abs() < 1e-12;
        if on_boundary {
            let u = exact_disp_3d(p[0], p[1], p[2]);
            for (comp, &val) in u.iter().enumerate() {
                dirichlet.push((node, comp, val));
            }
        }
    }

    let bf = body_force_3d(&mat);
    let res =
        assemble_and_solve(&mesh, &mat, &dirichlet, &[], &[], bf).expect("3D MMS solve failed");
    assert!(
        res.relative_residual < 1e-9,
        "3D relative residual {} >= 1e-9",
        res.relative_residual
    );

    let mut l2_sq = 0.0;
    let mut h1_sq = 0.0;

    for cell in mesh.domain_cells() {
        let elem = element_for_cell(cell.cell_type).unwrap();
        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
        let mut u_e = Vec::with_capacity(cell.nodes.len() * dim);
        for &nd in &cell.nodes {
            for k in 0..dim {
                u_e.push(res.u_full[nd * dim + k]);
            }
        }

        let resp = elem.compute(&coords, &mat).unwrap();
        for gp in &resp.gauss {
            let nat = &gp.local_coords;
            let n_a = elem.shape_at(nat);
            let mut x_gp = [0.0; 3];
            for (a, &na) in n_a.iter().enumerate() {
                for k in 0..dim {
                    x_gp[k] += na * coords[a][k];
                }
            }
            let u_star = exact_disp_3d(x_gp[0], x_gp[1], x_gp[2]);
            let mut u_h = [0.0; 3];
            for (a, &na) in n_a.iter().enumerate() {
                for i in 0..dim {
                    u_h[i] += na * u_e[a * dim + i];
                }
            }

            let b = elem.strain_disp_at(nat, &coords).unwrap();
            let grad_h = discrete_grad_from_b(&b, &u_e, dim);
            let grad_s = exact_grad_3d(x_gp[0], x_gp[1], x_gp[2]);

            let dv = gp.weight * gp.det_j;
            l2_sq += dv
                * ((u_star[0] - u_h[0]).powi(2)
                    + (u_star[1] - u_h[1]).powi(2)
                    + (u_star[2] - u_h[2]).powi(2));
            for i in 0..dim {
                for j in 0..dim {
                    let dg = grad_s[i][j] - grad_h[dim * i + j];
                    h1_sq += dv * dg * dg;
                }
            }
        }
    }

    (l2_sq.sqrt(), h1_sq.sqrt())
}

fn convergence_rates(levels: &[usize], domain_l: f64, errs: &[f64]) -> Vec<f64> {
    levels
        .windows(2)
        .zip(errs.windows(2))
        .map(|(ns, es)| {
            let h1 = domain_l / ns[0] as f64;
            let h2 = domain_l / ns[1] as f64;
            (es[0] / es[1]).ln() / (h1 / h2).ln()
        })
        .collect()
}

#[test]
fn test_mms_exact_field_and_body_force_equilibrium() {
    let mat2 = LinearElastic::new(210e9, 0.3, ElasticityKind::PlaneStrain).unwrap();
    let bf2 = body_force_2d(&mat2);

    // Verify strain vs finite difference of displacement and Voigt shear convention.
    let (x0, y0) = (0.73, 1.21);
    let eps2 = exact_strain_2d(x0, y0);
    assert_abs_diff_eq!(eps2[0], 2.0 * C1 * x0 + C2 * y0, epsilon = 1e-15);
    assert_abs_diff_eq!(eps2[1], C4 * x0 + 2.0 * C3 * y0, epsilon = 1e-15);
    assert_abs_diff_eq!(eps2[2], C2 * x0 + C4 * y0, epsilon = 1e-15);

    let h_fd = 1e-6;
    let u_xp = exact_disp_2d(x0 + h_fd, y0);
    let u_xm = exact_disp_2d(x0 - h_fd, y0);
    let u_yp = exact_disp_2d(x0, y0 + h_fd);
    let u_ym = exact_disp_2d(x0, y0 - h_fd);
    assert_abs_diff_eq!(eps2[0], (u_xp[0] - u_xm[0]) / (2.0 * h_fd), epsilon = 1e-9);
    assert_abs_diff_eq!(eps2[1], (u_yp[1] - u_ym[1]) / (2.0 * h_fd), epsilon = 1e-9);
    assert_abs_diff_eq!(
        eps2[2],
        (u_yp[0] - u_ym[0]) / (2.0 * h_fd) + (u_xp[1] - u_xm[1]) / (2.0 * h_fd),
        epsilon = 1e-9
    );

    for (px, py) in [(0.4, 0.7), (1.1, 0.3), (1.6, 1.4)] {
        let b_fd = fd_div_stress(&mat2, [px, py, 0.0], 2, 1e-5);
        let scale = (bf2[0].abs() + bf2[1].abs()).max(1.0);
        let rel_err = ((bf2[0] - b_fd[0]).powi(2) + (bf2[1] - b_fd[1]).powi(2)).sqrt() / scale;
        assert!(rel_err < 1e-3, "2D body force mismatch rel_err={rel_err}");
        assert!(
            (bf2[0] - b_fd[0]).abs() / bf2[0].abs().max(1.0) < 1e-7,
            "bf2[0]={} b_fd[0]={}",
            bf2[0],
            b_fd[0]
        );
        assert!(
            (bf2[1] - b_fd[1]).abs() / bf2[1].abs().max(1.0) < 1e-7,
            "bf2[1]={} b_fd[1]={}",
            bf2[1],
            b_fd[1]
        );
    }

    // 3D: check analytic deps/dx_j vs finite difference of exact_strain_3d.
    let mat3 = LinearElastic::new(210e9, 0.3, ElasticityKind::ThreeDimensional).unwrap();
    let bf3 = body_force_3d(&mat3);
    let deps_dx = [2.0 * D1, D4, D8, D2, 0.0, D5];
    let deps_dy = [D2, 2.0 * D3, D9, D4, D6, 0.0];
    let deps_dz = [D5, D6, 2.0 * D7, 0.0, D9, D8];
    let (px, py, pz) = (0.31, 0.57, 0.42);
    for k in 0..6 {
        let s1_xp = exact_strain_3d(px + h_fd, py, pz)[k];
        let s1_xm = exact_strain_3d(px - h_fd, py, pz)[k];
        let s1_yp = exact_strain_3d(px, py + h_fd, pz)[k];
        let s1_ym = exact_strain_3d(px, py - h_fd, pz)[k];
        let s1_zp = exact_strain_3d(px, py, pz + h_fd)[k];
        let s1_zm = exact_strain_3d(px, py, pz - h_fd)[k];
        assert_abs_diff_eq!(deps_dx[k], (s1_xp - s1_xm) / (2.0 * h_fd), epsilon = 1e-8);
        assert_abs_diff_eq!(deps_dy[k], (s1_yp - s1_ym) / (2.0 * h_fd), epsilon = 1e-8);
        assert_abs_diff_eq!(deps_dz[k], (s1_zp - s1_zm) / (2.0 * h_fd), epsilon = 1e-8);
    }

    for p in [[0.23, 0.41, 0.67], [0.52, 0.19, 0.38], [0.78, 0.61, 0.29]] {
        let b_fd = fd_div_stress(&mat3, p, 3, 1e-5);
        let scale = (bf3[0].abs() + bf3[1].abs() + bf3[2].abs()).max(1.0);
        let rel_err =
            ((bf3[0] - b_fd[0]).powi(2) + (bf3[1] - b_fd[1]).powi(2) + (bf3[2] - b_fd[2]).powi(2))
                .sqrt()
                / scale;
        assert!(rel_err < 1e-3, "3D body force mismatch rel_err={rel_err}");
        for k in 0..3 {
            assert!(
                (bf3[k] - b_fd[k]).abs() / bf3[k].abs().max(1.0) < 1e-7,
                "bf3[{k}]={} b_fd[{k}]={}",
                bf3[k],
                b_fd[k]
            );
        }
    }
}

#[test]
fn test_convergence_cst_and_q4() {
    let levels = [16_usize, 32, 64];

    for &is_tri in &[true, false] {
        let name = if is_tri { "Tri3" } else { "Quad4" };
        let mut l2_errs = Vec::new();
        let mut h1_errs = Vec::new();
        for &n in &levels {
            let (l2, h1) = run_mms_case_2d(is_tri, n);
            l2_errs.push(l2);
            h1_errs.push(h1);
        }
        let r_l2 = convergence_rates(&levels, L2D, &l2_errs);
        let r_h1 = convergence_rates(&levels, L2D, &h1_errs);

        println!("{name} 2D MMS levels = {levels:?}");
        for i in 0..levels.len() {
            println!(
                "  {name} n={:>2}: E_L2={:.6e}, E_H1={:.6e}",
                levels[i], l2_errs[i], h1_errs[i]
            );
        }
        println!(
            "  {name} rates: r_L2 = [{:.6}, {:.6}], r_H1 = [{:.6}, {:.6}]",
            r_l2[0], r_l2[1], r_h1[0], r_h1[1]
        );

        let (l2_lo, l2_hi) = if is_tri { (1.85, 2.15) } else { (1.90, 2.10) };
        for (pair_idx, &r) in r_l2.iter().enumerate() {
            assert!(
                (l2_lo..=l2_hi).contains(&r),
                "{name} r_L2 pair {pair_idx} = {r:.6} outside [{l2_lo}, {l2_hi}]"
            );
        }
        for (pair_idx, &r) in r_h1.iter().enumerate() {
            assert!(
                (0.90..=1.10).contains(&r),
                "{name} r_H1 pair {pair_idx} = {r:.6} outside [0.90, 1.10]"
            );
        }
    }
}

#[test]
fn test_convergence_tet4_and_hex8() {
    // Levels [3, 6, 12] keep exact h-refinement ratio 2 while keeping debug
    // faer sparse Cholesky runtime well within the global ~30s cargo test budget.
    let levels = [3_usize, 6, 12];

    for &is_tet in &[true, false] {
        let name = if is_tet { "Tet4" } else { "Hex8" };
        let mut l2_errs = Vec::new();
        let mut h1_errs = Vec::new();
        for &n in &levels {
            let (l2, h1) = run_mms_case_3d(is_tet, n);
            l2_errs.push(l2);
            h1_errs.push(h1);
        }
        let r_l2 = convergence_rates(&levels, L3D, &l2_errs);
        let r_h1 = convergence_rates(&levels, L3D, &h1_errs);

        for i in 0..levels.len() {
            println!(
                "  {name} n={:>2}: E_L2={:.6e}, E_H1={:.6e}",
                levels[i], l2_errs[i], h1_errs[i]
            );
        }
        println!(
            "  {name} rates: r_L2 = [{:.6}, {:.6}], r_H1 = [{:.6}, {:.6}]",
            r_l2[0], r_l2[1], r_h1[0], r_h1[1]
        );

        let (l2_lo, l2_hi) = if is_tet { (1.85, 2.15) } else { (1.90, 2.10) };
        for (pair_idx, &r) in r_l2.iter().enumerate() {
            assert!(
                (l2_lo..=l2_hi).contains(&r),
                "{name} r_L2 pair {pair_idx} = {r:.6} outside [{l2_lo}, {l2_hi}]"
            );
        }
        for (pair_idx, &r) in r_h1.iter().enumerate() {
            assert!(
                (0.90..=1.10).contains(&r),
                "{name} r_H1 pair {pair_idx} = {r:.6} outside [0.90, 1.10]"
            );
        }
    }
}
