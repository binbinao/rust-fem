//! Mathematical invariant checks: rigid-body translations and infinitesimal rotations
//! must produce zero strain and zero internal nodal force (`Ke u ≈ 0`).
//!
//! Note: for infinitesimal strain `ε = sym(∇u)`, pure infinitesimal rotation
//! `u = ω × (x - x0)` is skew-symmetric and therefore gives identically zero strain
//! (only finite rotations introduce quadratic Green–Lagrange strain terms).

use nalgebra::DVector;
use rust_fem::element::{element_field_at, element_for_cell};
use rust_fem::material::{ElasticityKind, LinearElastic};
use rust_fem::mesh::{Mesh, structured_hex, structured_quad};

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn check_rigid_modes(mesh: &Mesh, mat: &LinearElastic, label: &str) {
    let dim = mesh.dim;
    let t = [0.013, -0.021, 0.017];
    let omega = [0.002, -0.003, 0.004];

    // Reference center x0 = centroid of mesh nodes.
    let mut center = [0.0_f64; 3];
    for p in &mesh.nodes {
        for k in 0..3 {
            center[k] += p[k] / mesh.nodes.len() as f64;
        }
    }

    for cell in mesh.domain_cells() {
        let elem = element_for_cell(cell.cell_type).unwrap();
        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
        let resp = elem.compute(&coords, mat).unwrap();
        for gp in &resp.gauss {
            assert!(gp.det_j > 0.0, "{label}: non-positive detJ {}", gp.det_j);
        }

        // 1. Rigid translation.
        let mut u_trans = Vec::with_capacity(dim * cell.nodes.len());
        for _ in &coords {
            for val in t.iter().take(dim) {
                u_trans.push(*val);
            }
        }
        let u_trans_vec = DVector::from_column_slice(&u_trans);
        for gp in &resp.gauss {
            let (strain, _stress) = element_field_at(
                elem.as_ref(),
                &coords,
                &u_trans,
                &gp.local_coords,
                mat,
            )
            .unwrap();
            for &e in &strain {
                assert!(e.abs() < 1e-12, "{label} translation strain {e} >= 1e-12");
            }
        }
        let f_trans = &resp.ke * &u_trans_vec;
        let ratio_trans = f_trans.norm() / (resp.ke.norm() * u_trans_vec.norm()).max(1e-30);
        assert!(ratio_trans < 1e-12, "{label} translation ||Ke u|| ratio {ratio_trans}");

        // 2. Infinitesimal rotation u = omega x (x - x0), taking mesh.dim components.
        let mut u_rot = Vec::with_capacity(dim * cell.nodes.len());
        for c in &coords {
            let r = [c[0] - center[0], c[1] - center[1], c[2] - center[2]];
            let w_cross_r = cross3(omega, r);
            for val in w_cross_r.iter().take(dim) {
                u_rot.push(*val);
            }
        }
        let u_rot_vec = DVector::from_column_slice(&u_rot);
        for gp in &resp.gauss {
            let (strain, _stress) = element_field_at(
                elem.as_ref(),
                &coords,
                &u_rot,
                &gp.local_coords,
                mat,
            )
            .unwrap();
            for &e in &strain {
                assert!(e.abs() < 1e-12, "{label} rotation strain {e} >= 1e-12");
            }
        }
        let f_rot = &resp.ke * &u_rot_vec;
        let ratio_rot = f_rot.norm() / (resp.ke.norm() * u_rot_vec.norm()).max(1e-30);
        assert!(ratio_rot < 1e-12, "{label} rotation ||Ke u|| ratio {ratio_rot}");
    }
}

#[test]
fn test_rigid_translation_and_rotation_zero_strain() {
    let mat_2d = LinearElastic::new(210e9, 0.3, ElasticityKind::PlaneStrain).unwrap();
    let mat_3d = LinearElastic::new(210e9, 0.3, ElasticityKind::ThreeDimensional).unwrap();

    // Skewed 2D meshes: perturb interior nodes deterministically (mild offsets keep detJ > 0).
    for &split in &[true, false] {
        let mut mesh = structured_quad(2, 2, 1.0, 1.0, split);
        for p in &mut mesh.nodes {
            if p[0] > 1e-12 && p[0] < 1.0 - 1e-12 && p[1] > 1e-12 && p[1] < 1.0 - 1e-12 {
                p[0] += 0.045;
                p[1] -= 0.035;
            }
        }
        let kind = if split { "Tri3 (skewed 2x2)" } else { "Quad4 (skewed 2x2)" };
        check_rigid_modes(&mesh, &mat_2d, kind);
    }

    // Skewed 3D meshes: perturb interior nodes in (0,1)^3.
    for &split in &[true, false] {
        let mut mesh = structured_hex(2, 2, 2, 1.0, 1.0, 1.0, split);
        for p in &mut mesh.nodes {
            if p[0] > 1e-12
                && p[0] < 1.0 - 1e-12
                && p[1] > 1e-12
                && p[1] < 1.0 - 1e-12
                && p[2] > 1e-12
                && p[2] < 1.0 - 1e-12
            {
                p[0] += 0.035;
                p[1] -= 0.045;
                p[2] += 0.03;
            }
        }
        let kind = if split { "Tet4 (skewed 2x2x2)" } else { "Hex8 (skewed 2x2x2)" };
        check_rigid_modes(&mesh, &mat_3d, kind);
    }
}
