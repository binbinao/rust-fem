//! Analytical benchmarks: uniaxial tension of a bar (PlaneStress) and the
//! Lamé thick-wall pressurized cylinder (PlaneStrain quarter annulus).

use std::path::Path;

use approx::assert_relative_eq;
use rust_fem::analysis::LinearStaticAnalysis;
use rust_fem::assembly::{SurfaceTraction, assemble_and_solve};
use rust_fem::element::{element_field_at, element_for_cell};
use rust_fem::io::config::{CaseConfig, DirichletSpec, MaterialSpec, SurfaceTractionSpec};
use rust_fem::material::{ElasticityKind, LinearElastic};
use rust_fem::mesh::{CellType, PhysicalGroup, read_gmsh_22, structured_quad};

#[test]
fn uniaxial_tension_matches_elastic_formula() {
    let (lx, ly): (f64, f64) = (4.0, 1.0);
    let e = 200e9;
    let nu = 0.3;
    let sigma0 = 1e8;
    let mat = LinearElastic::new(e, nu, ElasticityKind::PlaneStress).unwrap();

    for &split in &[false, true] {
        let mesh = structured_quad(8, 2, lx, ly, split);

        // Minimal rigid-body-only constraints:
        // - u_y = 0 on all bottom (y = 0) nodes (prevents vertical translation and rotation,
        //   allows free horizontal Poisson contraction and sliding along y = 0).
        // - u_x = 0 at the single node (0, 0) (prevents horizontal rigid translation).
        // We apply self-equilibrated axial tractions on both left (-σ0) and right (+σ0)
        // ends so the exact solution has u_x = 0 everywhere on x = 0: the point constraint
        // at (0, 0) then carries zero reaction and creates no artificial point-force
        // singularity (a one-ended load with only a point horizontal reaction would
        // produce Saint-Venant point-load stresses that violate 1e-9 pointwise stress).
        let mut dirichlet = Vec::new();
        for (node, p) in mesh.nodes.iter().enumerate() {
            if p[1].abs() < 1e-12 {
                dirichlet.push((node, 1, 0.0));
                if p[0].abs() < 1e-12 {
                    dirichlet.push((node, 0, 0.0));
                }
            }
        }
        assert_eq!(dirichlet.len(), 10); // nx = 8 -> 9 bottom u_y constraints + 1 origin u_x

        let tractions = [
            SurfaceTraction {
                physical_name_or_tag: "left".into(),
                traction: [-sigma0, 0.0, 0.0],
            },
            SurfaceTraction {
                physical_name_or_tag: "right".into(),
                traction: [sigma0, 0.0, 0.0],
            },
        ];

        let res = assemble_and_solve(&mesh, &mat, &dirichlet, &[], &tractions, [0.0, 0.0, 0.0])
            .expect("uniaxial tension solve failed");

        assert!(res.relative_residual < 1e-12);
        let rx_sum: f64 = (0..mesh.nodes.len())
            .map(|n| res.reaction_forces[2 * n])
            .sum();
        assert!(rx_sum.abs() / (sigma0 * ly) < 1e-10, "rx_sum {rx_sum}");
        let r_origin_x_rel = res.reaction_forces[0].abs() / (sigma0 * ly);

        let expected_eps_yy = -nu * sigma0 / e;
        let mut max_sxx_rel_err = 0.0_f64;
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
                let (strain, stress) =
                    element_field_at(elem.as_ref(), &coords, &u_e, &gp.local_coords, &mat).unwrap();
                assert_relative_eq!(stress[0], sigma0, max_relative = 1e-9, epsilon = 1e-2);
                assert!(
                    stress[1].abs() / sigma0 < 1e-9,
                    "sigma_yy/sigma0 = {}",
                    stress[1].abs() / sigma0
                );
                assert!(
                    stress[2].abs() / sigma0 < 1e-9,
                    "tau_xy/sigma0 = {}",
                    stress[2].abs() / sigma0
                );
                assert_relative_eq!(
                    strain[1],
                    expected_eps_yy,
                    max_relative = 1e-9,
                    epsilon = 1e-18
                );
                max_sxx_rel_err = max_sxx_rel_err.max((stress[0] - sigma0).abs() / sigma0);
            }
        }
        println!(
            "uniaxial split_to_tris={split}: max |σ_xx-σ0|/σ0 = {max_sxx_rel_err:.3e}, max |R_(0,0)x|/(σ0 H) = {r_origin_x_rel:.3e}"
        );
        assert!(
            r_origin_x_rel < 1e-10,
            "r_origin_x_rel {r_origin_x_rel} >= 1e-10"
        );
    }
}

#[test]
fn lame_thick_cylinder_matches_analytical_stress() {
    let mut mesh = read_gmsh_22(Path::new("tests/fixtures/lame_cylinder.msh"))
        .expect("failed to read Lamé cylinder fixture");

    assert_eq!(mesh.find_physical_tag(1, "inner").unwrap(), 1);
    assert_eq!(mesh.find_physical_tag(1, "outer").unwrap(), 2);
    assert_eq!(mesh.find_physical_tag(1, "y_axis").unwrap(), 3);
    assert_eq!(mesh.find_physical_tag(1, "x_axis").unwrap(), 4);
    assert_eq!(mesh.find_physical_tag(2, "domain").unwrap(), 10);

    let r_in = 1.0;
    let r_out = 2.0;
    let p = 100e6;

    // Symmetry BCs: u_y = 0 on y_axis (y = 0), u_x = 0 on x_axis (x = 0).
    let dirichlet = vec![
        DirichletSpec {
            group: Some("y_axis".into()),
            node: None,
            components: vec![1],
            value: None,
        },
        DirichletSpec {
            group: Some("x_axis".into()),
            node: None,
            components: vec![0],
            value: None,
        },
    ];

    // `SurfaceTraction` takes one constant Cartesian vector per physical group.
    // To model radial pressure on the curved inner arc cleanly without modifying
    // production code, assign each inner Line2 segment its own physical tag/name
    // and apply radial outward traction at the segment midpoint direction:
    // inner hole solid outward normal n_solid = (-cosθ, -sinθ), so fluid pressure
    // traction t = -p * n_solid = (+p cosθ, +p sinθ) (radially outward from origin).
    let inner_tag = mesh.find_physical_tag(1, "inner").unwrap();
    let inner_indices: Vec<usize> = mesh
        .cells
        .iter()
        .enumerate()
        .filter(|(_, c)| c.cell_type.dim() == 1 && c.physical_tag == Some(inner_tag))
        .map(|(i, _)| i)
        .collect();
    assert!(inner_indices.len() > 10);

    let mut seg_tractions = Vec::with_capacity(inner_indices.len());
    for (k, &cell_idx) in inner_indices.iter().enumerate() {
        let cell = &mut mesh.cells[cell_idx];
        assert_eq!(cell.cell_type, CellType::Line2);
        let tag = 1000 + k as i32;
        let name = format!("inner_seg_{k}");
        cell.physical_tag = Some(tag);
        mesh.physical_groups.push(PhysicalGroup {
            dimension: 1,
            tag,
            name: Some(name.clone()),
        });

        let x0 = mesh.nodes[cell.nodes[0]];
        let x1 = mesh.nodes[cell.nodes[1]];
        let mx = 0.5 * (x0[0] + x1[0]);
        let my = 0.5 * (x0[1] + x1[1]);
        let r_mid = (mx * mx + my * my).sqrt();
        let (cos_t, sin_t) = (mx / r_mid, my / r_mid);
        seg_tractions.push(SurfaceTractionSpec {
            group: name,
            traction: [p * cos_t, p * sin_t, 0.0],
        });
    }

    let cfg = CaseConfig {
        mesh_path: "tests/fixtures/lame_cylinder.msh".into(),
        material: MaterialSpec {
            model: rust_fem::material::MaterialModel::LinearElastic,
            youngs_modulus: 200e9,
            poisson_ratio: 0.25,
            kind: ElasticityKind::PlaneStrain,
            yield_stress: None,
            hardening_modulus: None,
        },
        dirichlet: dirichlet.clone(),
        surface_tractions: seg_tractions.clone(),
        nodal_forces: Vec::new(),
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear: None,
        fracture: None,
        shell: None,
        contact: None,
    };

    // Run via LinearStaticAnalysis to exercise the built-in global equilibrium check.
    let (sys_res, report) = LinearStaticAnalysis::run(&mesh, &cfg)
        .expect("Lamé cylinder LinearStaticAnalysis failed equilibrium/solve check");
    assert!(
        report.equilibrium_rel_error < 1e-10,
        "equilibrium_rel_error {}",
        report.equilibrium_rel_error
    );

    // Manual equilibrium cross-check using reaction sums from `sys_res`.
    let mat = cfg.material().unwrap();
    let mut f_ext_x = 0.0;
    let mut f_ext_y = 0.0;
    for cell in mesh.cells.iter().filter(|c| {
        c.cell_type == CellType::Line2
            && c.physical_tag
                .is_some_and(|t| (1000..1000 + inner_indices.len() as i32).contains(&t))
    }) {
        let x0 = mesh.nodes[cell.nodes[0]];
        let x1 = mesh.nodes[cell.nodes[1]];
        let l = ((x1[0] - x0[0]).powi(2) + (x1[1] - x0[1]).powi(2)).sqrt();
        let st = seg_tractions
            .iter()
            .find(|s| mesh.find_physical_tag(1, &s.group).unwrap() == cell.physical_tag.unwrap())
            .unwrap();
        f_ext_x += st.traction[0] * l;
        f_ext_y += st.traction[1] * l;
    }
    let r_x: f64 = (0..mesh.nodes.len())
        .map(|n| sys_res.reaction_forces[2 * n])
        .sum();
    let r_y: f64 = (0..mesh.nodes.len())
        .map(|n| sys_res.reaction_forces[2 * n + 1])
        .sum();
    assert!((r_x + f_ext_x).abs() < 1e-8 * f_ext_x);
    assert!((r_y + f_ext_y).abs() < 1e-8 * f_ext_y);

    let factor = p * r_in * r_in / (r_out * r_out - r_in * r_in);
    let mut n_gp = 0usize;
    let mut vol_total = 0.0;
    let mut sum_sq_rr = 0.0;
    let mut sum_sq_tt = 0.0;
    let mut max_abs_rr = 0.0_f64;
    let mut max_abs_tt = 0.0_f64;

    for cell in mesh.domain_cells() {
        let elem = element_for_cell(cell.cell_type).unwrap();
        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
        let u_e: Vec<f64> = cell
            .nodes
            .iter()
            .flat_map(|&n| [sys_res.u_full[2 * n], sys_res.u_full[2 * n + 1]])
            .collect();
        let resp = elem.compute(&coords, &mat).unwrap();
        for gp in &resp.gauss {
            assert!(
                gp.det_j > 0.0,
                "non-positive det_j {} in Lamé mesh",
                gp.det_j
            );
            let shape = elem.shape_at(&gp.local_coords);
            let mut x = 0.0;
            let mut y = 0.0;
            for (a, &na) in shape.iter().enumerate() {
                x += na * coords[a][0];
                y += na * coords[a][1];
            }
            let r2 = x * x + y * y;
            let r = r2.sqrt();
            let ex = x / r;
            let ey = y / r;

            let (_, stress) =
                element_field_at(elem.as_ref(), &coords, &u_e, &gp.local_coords, &mat).unwrap();
            let (sxx, syy, txy) = (stress[0], stress[1], stress[2]);
            let s_rr = sxx * ex * ex + syy * ey * ey + 2.0 * txy * ex * ey;
            let s_tt = sxx * (-ey) * (-ey) + syy * ex * ex + 2.0 * txy * (-ey) * ex;

            let rr_exact = factor * (1.0 - r_out * r_out / r2);
            let tt_exact = factor * (1.0 + r_out * r_out / r2);

            let vol_w = gp.weight * gp.det_j;
            vol_total += vol_w;
            sum_sq_rr += vol_w * (s_rr - rr_exact).powi(2);
            sum_sq_tt += vol_w * (s_tt - tt_exact).powi(2);
            max_abs_rr = max_abs_rr.max((s_rr - rr_exact).abs() / p);
            max_abs_tt = max_abs_tt.max((s_tt - tt_exact).abs() / p);
            n_gp += 1;
        }
    }

    // Volume-weighted relative L2 RMS error: sqrt(Σ w detJ (σ - σ_exact)² / Σ w detJ) / p.
    let rms_rr = (sum_sq_rr / vol_total).sqrt() / p;
    let rms_tt = (sum_sq_tt / vol_total).sqrt() / p;
    println!(
        "Lamé cylinder (n_quads={}, n_gp={n_gp}): RMS rel σ_rr = {rms_rr:.5}, RMS rel σ_θθ = {rms_tt:.5}, max rel σ_rr = {max_abs_rr:.5}, max rel σ_θθ = {max_abs_tt:.5}, equilibrium_rel_err = {:.3e}",
        mesh.domain_cells().len(),
        report.equilibrium_rel_error
    );

    assert!(rms_rr < 0.01, "σ_rr relative RMS error {rms_rr} >= 0.01");
    assert!(rms_tt < 0.01, "σ_θθ relative RMS error {rms_tt} >= 0.01");
}
