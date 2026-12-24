//! Standard patch test: imposing a linear displacement field `u(x) = A x + c` on all
//! outer boundary nodes with no external loads must reproduce `u(x)` exactly at all
//! interior nodes and constant strain `sym(A)` / stress `D * strain` at all Gauss points,
//! even on irregular (perturbed interior-node) meshes.

use approx::{assert_abs_diff_eq, assert_relative_eq};
use rust_fem::assembly::assemble_and_solve;
use rust_fem::element::{element_field_at, element_for_cell};
use rust_fem::material::{ConstitutiveModel, ElasticityKind, LinearElastic};
use rust_fem::mesh::{Mesh, structured_hex, structured_quad};

/// Deterministic fixed-seed LCG returning values in [-1, 1).
struct Lcg {
    state: u64,
}

impl Lcg {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_signed(&mut self) -> f64 {
        self.state = self
            .state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let unit = ((self.state >> 11) as f64) / ((1u64 << 53) as f64);
        2.0 * unit - 1.0
    }
}

#[test]
fn test_patch_tri3_q4() {
    let mat = LinearElastic::new(200e9, 0.25, ElasticityKind::PlaneStrain).unwrap();
    let (lx, ly) = (2.0, 1.5);
    let dx = lx / 4.0;
    let dy = ly / 3.0;

    let a = [[0.012, -0.005], [0.003, 0.007]];
    let c = [0.004, -0.002];
    let u_exact = |x: f64, y: f64| [a[0][0] * x + a[0][1] * y + c[0], a[1][0] * x + a[1][1] * y + c[1]];
    let target_strain = [a[0][0], a[1][1], a[0][1] + a[1][0]];
    let target_stress = mat.stress(&target_strain);

    for &split in &[true, false] {
        let mut mesh: Mesh = structured_quad(4, 3, lx, ly, split);
        let mut rng = Lcg::new(0x5EED_1234_5678_9ABC);

        // Perturb strictly interior nodes by up to ±12% of grid spacing.
        for p in &mut mesh.nodes {
            let interior = p[0] > 1e-12 && p[0] < lx - 1e-12 && p[1] > 1e-12 && p[1] < ly - 1e-12;
            if interior {
                p[0] += 0.12 * dx * rng.next_signed();
                p[1] += 0.12 * dy * rng.next_signed();
            }
        }

        let mut dirichlet = Vec::new();
        for (node, p) in mesh.nodes.iter().enumerate() {
            let on_boundary = p[0].abs() < 1e-12
                || (p[0] - lx).abs() < 1e-12
                || p[1].abs() < 1e-12
                || (p[1] - ly).abs() < 1e-12;
            if on_boundary {
                let u = u_exact(p[0], p[1]);
                for (comp, &val) in u.iter().enumerate() {
                    dirichlet.push((node, comp, val));
                }
            }
        }

        let res = assemble_and_solve(&mesh, &mat, &dirichlet, &[], &[], [0.0, 0.0, 0.0])
            .expect("patch test solve failed");
        assert!(res.relative_residual < 1e-12, "relative_residual {}", res.relative_residual);

        let mut max_u_err = 0.0_f64;
        for (node, p) in mesh.nodes.iter().enumerate() {
            let exact = u_exact(p[0], p[1]);
            for (comp, &ex_val) in exact.iter().enumerate() {
                let got = res.u_full[2 * node + comp];
                let err = (got - ex_val).abs();
                max_u_err = max_u_err.max(err);
                assert_abs_diff_eq!(got, ex_val, epsilon = 1e-11);
            }
        }

        let mut max_stress_rel = 0.0_f64;
        for cell in mesh.domain_cells() {
            let elem = element_for_cell(cell.cell_type).unwrap();
            let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
            let u_e: Vec<f64> = cell
                .nodes
                .iter()
                .flat_map(|&n| [res.u_full[2 * n], res.u_full[2 * n + 1]])
                .collect();
            let resp = elem.compute(&coords, &mat).unwrap();
            for gp in &resp.gauss {
                assert!(gp.det_j > 0.0);
                let (strain, stress) = element_field_at(
                    elem.as_ref(),
                    &coords,
                    &u_e,
                    &gp.local_coords,
                    &mat,
                )
                .unwrap();
                for k in 0..3 {
                    assert_abs_diff_eq!(strain[k], target_strain[k], epsilon = 1e-13);
                    assert_relative_eq!(
                        stress[k],
                        target_stress[k],
                        max_relative = 1e-9,
                        epsilon = 1e-3
                    );
                    max_stress_rel = max_stress_rel.max((stress[k] - target_stress[k]).abs() / target_stress[k].abs());
                }
            }
        }
        println!(
            "2D patch (split_to_tris={split}): max interior/all u err = {max_u_err:.3e}, max stress rel err = {max_stress_rel:.3e}"
        );
    }
}

#[test]
fn test_patch_tet4_hex8() {
    let mat = LinearElastic::new(200e9, 0.25, ElasticityKind::ThreeDimensional).unwrap();
    let (lx, ly, lz): (f64, f64, f64) = (2.0, 1.5, 1.2);
    let (dx, dy, dz) = (lx / 3.0, ly / 2.0, lz / 2.0);
    let min_spacing = dx.min(dy).min(dz);

    // Full constant displacement gradient tensor A.
    let a = [
        [0.012, -0.004, 0.003],
        [-0.002, 0.007, -0.005],
        [0.001, 0.004, -0.006],
    ];
    let c = [0.004, -0.002, 0.003];
    let u_exact = |x: f64, y: f64, z: f64| {
        [
            a[0][0] * x + a[0][1] * y + a[0][2] * z + c[0],
            a[1][0] * x + a[1][1] * y + a[1][2] * z + c[1],
            a[2][0] * x + a[2][1] * y + a[2][2] * z + c[2],
        ]
    };
    // Voigt order: [eps_xx, eps_yy, eps_zz, gamma_xy, gamma_yz, gamma_zx].
    let target_strain = [
        a[0][0],
        a[1][1],
        a[2][2],
        a[0][1] + a[1][0],
        a[1][2] + a[2][1],
        a[2][0] + a[0][2],
    ];
    let target_stress = mat.stress(&target_strain);
    assert!(target_stress.iter().all(|s| s.abs() > 1e6));

    for &split in &[true, false] {
        let mut mesh: Mesh = structured_hex(3, 2, 2, lx, ly, lz, split);
        let mut rng = Lcg::new(0x3D3D_CAFE_BABE_0001);

        // Perturb interior nodes by at most 10% of minimum grid spacing.
        for p in &mut mesh.nodes {
            let interior = p[0] > 1e-12
                && p[0] < lx - 1e-12
                && p[1] > 1e-12
                && p[1] < ly - 1e-12
                && p[2] > 1e-12
                && p[2] < lz - 1e-12;
            if interior {
                p[0] += 0.10 * min_spacing * rng.next_signed();
                p[1] += 0.10 * min_spacing * rng.next_signed();
                p[2] += 0.10 * min_spacing * rng.next_signed();
            }
        }

        let mut dirichlet = Vec::new();
        for (node, p) in mesh.nodes.iter().enumerate() {
            let on_boundary = p[0].abs() < 1e-12
                || (p[0] - lx).abs() < 1e-12
                || p[1].abs() < 1e-12
                || (p[1] - ly).abs() < 1e-12
                || p[2].abs() < 1e-12
                || (p[2] - lz).abs() < 1e-12;
            if on_boundary {
                let u = u_exact(p[0], p[1], p[2]);
                for (comp, &val) in u.iter().enumerate() {
                    dirichlet.push((node, comp, val));
                }
            }
        }

        let res = assemble_and_solve(&mesh, &mat, &dirichlet, &[], &[], [0.0, 0.0, 0.0])
            .expect("3D patch test solve failed");
        assert!(res.relative_residual < 1e-12, "relative_residual {}", res.relative_residual);

        let mut max_u_err = 0.0_f64;
        for (node, p) in mesh.nodes.iter().enumerate() {
            let exact = u_exact(p[0], p[1], p[2]);
            for (comp, &ex_val) in exact.iter().enumerate() {
                let got = res.u_full[3 * node + comp];
                let err = (got - ex_val).abs();
                max_u_err = max_u_err.max(err);
                assert_abs_diff_eq!(got, ex_val, epsilon = 1e-11);
            }
        }

        let mut max_stress_rel = 0.0_f64;
        for cell in mesh.domain_cells() {
            let elem = element_for_cell(cell.cell_type).unwrap();
            let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
            let u_e: Vec<f64> = cell
                .nodes
                .iter()
                .flat_map(|&n| {
                    [
                        res.u_full[3 * n],
                        res.u_full[3 * n + 1],
                        res.u_full[3 * n + 2],
                    ]
                })
                .collect();
            let resp = elem.compute(&coords, &mat).unwrap();
            for gp in &resp.gauss {
                assert!(gp.det_j > 0.0);
                let (strain, stress) = element_field_at(
                    elem.as_ref(),
                    &coords,
                    &u_e,
                    &gp.local_coords,
                    &mat,
                )
                .unwrap();
                for k in 0..6 {
                    assert_abs_diff_eq!(strain[k], target_strain[k], epsilon = 1e-13);
                    assert_relative_eq!(
                        stress[k],
                        target_stress[k],
                        max_relative = 1e-9,
                        epsilon = 1e-3
                    );
                    max_stress_rel = max_stress_rel.max((stress[k] - target_stress[k]).abs() / target_stress[k].abs());
                }
            }
        }
        println!(
            "3D patch (split_to_tets={split}): max u err = {max_u_err:.3e}, max stress rel err = {max_stress_rel:.3e}"
        );
    }
}
