mod common;

use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::DMatrix;

use rust_fem::analysis::{NonlinearAnalysisResult, NonlinearStaticAnalysis};
use rust_fem::element::element_for_cell;
use rust_fem::error::FemError;
use rust_fem::io::{CaseConfig, DirichletSpec, MaterialSpec, NonlinearConfig, SurfaceTractionSpec};
use rust_fem::material::{ElasticityKind, MaterialModel, NeoHookean, von_mises_stress};
use rust_fem::mesh::{Cell, CellType, Mesh, structured_hex, structured_quad};

const E: f64 = 1000.0;
const NU: f64 = 0.3;

fn neo_material(kind: ElasticityKind) -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::NeoHookean,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind,
        yield_stress: None,
        hardening_modulus: None,
    }
}

fn base_case(material: MaterialSpec, nonlinear: Option<NonlinearConfig>) -> CaseConfig {
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material,
        dirichlet: Vec::new(),
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear,
        fracture: None,
        shell: None,
        contact: None,
    }
}

fn lame_constants(e: f64, nu: f64) -> (f64, f64) {
    let mu = e / (2.0 * (1.0 + nu));
    let lambda = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
    (mu, lambda)
}

/// Solve the homogeneous uniaxial first Piola stress condition `P_xx = traction`
/// with zero lateral first Piola stress for compressible Neo-Hookean.
///
/// Returns `(lambda_axial, lambda_lateral)`.
fn uniaxial_stretches(traction: f64, plane_strain: bool) -> (f64, f64) {
    let (mu, lambda) = lame_constants(E, NU);
    let k = mu / lambda;
    let axial = |s: f64| {
        let exponential = (k * (1.0 - s * s)).exp();
        if plane_strain {
            exponential / s
        } else {
            exponential / (s * s)
        }
    };
    let residual = |s: f64| {
        let l = axial(s);
        mu * (l - s * s / l) - traction
    };
    let mut lo = 0.25_f64;
    let mut hi = 4.0_f64;
    assert!(residual(lo) > 0.0);
    assert!(residual(hi) < 0.0);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if residual(mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let s = 0.5 * (lo + hi);
    (axial(s), s)
}

fn analytic_cauchy_von_mises(traction: f64, plane_strain: bool) -> f64 {
    let (lambda1, s) = uniaxial_stretches(traction, plane_strain);
    let (_, lambda) = lame_constants(E, NU);
    if plane_strain {
        let j = lambda1 * s;
        let sxx = traction * lambda1 / j;
        let szz = lambda * j.ln() / j;
        von_mises_stress(sxx, 0.0, szz, 0.0, 0.0, 0.0)
    } else {
        let j = lambda1 * s * s;
        let sxx = traction * lambda1 / j;
        von_mises_stress(sxx, 0.0, 0.0, 0.0, 0.0, 0.0)
    }
}

fn node_index_at(mesh: &Mesh, target: [f64; 3]) -> usize {
    mesh.nodes
        .iter()
        .position(|p| (0..3).all(|k| (p[k] - target[k]).abs() < 1e-12))
        .unwrap_or_else(|| panic!("no node at {target:?}"))
}

fn boundary_flags(mesh: &Mesh) -> Vec<bool> {
    let dim = mesh.dim;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in &mesh.nodes {
        for k in 0..dim {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    mesh.nodes
        .iter()
        .map(|p| (0..dim).any(|k| (p[k] - min[k]).abs() < 1e-12 || (p[k] - max[k]).abs() < 1e-12))
        .collect()
}

fn affine_displacement(f: &[[f64; 3]; 3], p: [f64; 3], dim: usize) -> [f64; 3] {
    let mut u = [0.0_f64; 3];
    for i in 0..dim {
        for j in 0..dim {
            let delta = if i == j { 1.0 } else { 0.0 };
            u[i] += (f[i][j] - delta) * p[j];
        }
    }
    u
}

fn affine_case(
    mesh: &Mesh,
    kind: ElasticityKind,
    f: [[f64; 3]; 3],
    nonlinear: NonlinearConfig,
) -> CaseConfig {
    let dim = mesh.dim;
    let flags = boundary_flags(mesh);
    let mut dirichlet = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        if !flags[node] {
            continue;
        }
        let u = affine_displacement(&f, *p, dim);
        for (comp, &value) in u.iter().enumerate().take(dim) {
            dirichlet.push(DirichletSpec {
                group: None,
                node: Some(node),
                components: vec![comp],
                value: Some(value),
            });
        }
    }
    let mut cfg = base_case(neo_material(kind), Some(nonlinear));
    cfg.dirichlet = dirichlet;
    cfg
}

fn assert_affine_result(
    mesh: &Mesh,
    f: &[[f64; 3]; 3],
    result: &NonlinearAnalysisResult,
    expected_von_mises: f64,
) {
    let dim = mesh.dim;
    for (node, p) in mesh.nodes.iter().enumerate() {
        let exact = affine_displacement(f, *p, dim);
        for (comp, &exact_comp) in exact.iter().enumerate().take(dim) {
            assert_relative_eq!(
                result.u_full[node * dim + comp],
                exact_comp,
                max_relative = 1e-7,
                epsilon = 1e-10
            );
        }
    }
    assert!(result.nodal_equivalent_plastic_strain.is_none());
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_von_mises, max_relative = 1e-6, epsilon = 1e-6);
    }
    for &value in &result.report.reaction_sum {
        assert_abs_diff_eq!(
            value,
            0.0,
            epsilon = 1e-6 * expected_von_mises.abs().max(1.0)
        );
    }
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);
}

fn cauchy_von_mises_from_f(kind: ElasticityKind, f: [[f64; 3]; 3]) -> f64 {
    let material = NeoHookean::new(E, NU, kind).unwrap();
    let response = match kind {
        ElasticityKind::PlaneStrain => material
            .evaluate_plane_strain(&[[f[0][0], f[0][1]], [f[1][0], f[1][1]]])
            .unwrap(),
        _ => material.evaluate(&f).unwrap(),
    };
    let c = response.cauchy;
    von_mises_stress(c[0][0], c[1][1], c[2][2], c[0][1], c[1][2], c[2][0])
}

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

fn tetrahedral_mesh(nx: usize, ny: usize, nz: usize, lx: f64, ly: f64, lz: f64) -> Mesh {
    let mut mesh = structured_hex(nx, ny, nz, lx, ly, lz, true);
    let mut next_id = mesh.cells.iter().map(|cell| cell.id).max().unwrap_or(0) + 1;
    let mut cells = Vec::with_capacity(mesh.cells.len() * 2);
    for cell in &mesh.cells {
        if cell.cell_type == CellType::Quad4 && cell.cell_type.dim() == mesh.dim - 1 {
            let (a, b, c, d) = (cell.nodes[0], cell.nodes[1], cell.nodes[2], cell.nodes[3]);
            cells.push(Cell {
                id: cell.id,
                cell_type: CellType::Tri3,
                nodes: vec![a, b, c],
                physical_tag: cell.physical_tag,
            });
            cells.push(Cell {
                id: next_id,
                cell_type: CellType::Tri3,
                nodes: vec![a, c, d],
                physical_tag: cell.physical_tag,
            });
            next_id += 1;
        } else {
            cells.push(cell.clone());
        }
    }
    mesh.cells = cells;
    mesh
}

fn uniaxial_case_2d(mesh: &Mesh, traction: f64, nonlinear: NonlinearConfig) -> CaseConfig {
    let origin = node_index_at(mesh, [0.0, 0.0, 0.0]);
    let mut cfg = base_case(neo_material(ElasticityKind::PlaneStrain), Some(nonlinear));
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(origin),
            components: vec![1],
            value: None,
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [traction, 0.0, 0.0],
    }];
    cfg
}

fn uniaxial_case_3d(mesh: &Mesh, ly: f64, traction: f64, nonlinear: NonlinearConfig) -> CaseConfig {
    let origin = node_index_at(mesh, [0.0, 0.0, 0.0]);
    let y_axis = node_index_at(mesh, [0.0, ly, 0.0]);
    let mut cfg = base_case(
        neo_material(ElasticityKind::ThreeDimensional),
        Some(nonlinear),
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(origin),
            components: vec![1, 2],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(y_axis),
            components: vec![2],
            value: None,
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [traction, 0.0, 0.0],
    }];
    cfg
}

fn assert_uniaxial_result(
    mesh: &Mesh,
    plane_strain: bool,
    traction: f64,
    face_measure: f64,
    result: &NonlinearAnalysisResult,
) {
    let (lambda1, s) = uniaxial_stretches(traction, plane_strain);
    assert!(result.nodal_equivalent_plastic_strain.is_none());
    assert_abs_diff_eq!(
        result.load_steps.last().unwrap().load_factor,
        1.0,
        epsilon = 1e-12
    );
    let dim = mesh.dim;
    for (node, p) in mesh.nodes.iter().enumerate() {
        let expect_x = (lambda1 - 1.0) * p[0];
        let expect_y = (s - 1.0) * p[1];
        let expect_z = (s - 1.0) * p[2];
        assert_relative_eq!(
            result.u_full[dim * node],
            expect_x,
            max_relative = 1e-6,
            epsilon = 1e-9
        );
        assert_relative_eq!(
            result.u_full[dim * node + 1],
            expect_y,
            max_relative = 1e-6,
            epsilon = 1e-9
        );
        if dim == 3 {
            assert_relative_eq!(
                result.u_full[dim * node + 2],
                expect_z,
                max_relative = 1e-6,
                epsilon = 1e-9
            );
        }
    }
    let expected_vm = analytic_cauchy_von_mises(traction, plane_strain);
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-6);
    }
    assert_relative_eq!(
        result.report.reaction_sum[0],
        -traction * face_measure,
        max_relative = 1e-6,
        epsilon = 1e-6
    );
    assert_abs_diff_eq!(result.report.reaction_sum[1], 0.0, epsilon = 1e-6);
    assert_abs_diff_eq!(result.report.reaction_sum[2], 0.0, epsilon = 1e-12);
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);
}

#[test]
fn neo_hookean_uniaxial_tension_and_compression_match_closed_form_all_elements() {
    let nonlinear = NonlinearConfig {
        initial_increment: 0.25,
        max_increment: 0.25,
        ..Default::default()
    };
    let meshes_2d = [
        ("Tri3", structured_quad(2, 2, 2.0, 1.0, true)),
        ("Quad4", structured_quad(2, 2, 2.0, 1.0, false)),
    ];
    for (name, mesh) in meshes_2d {
        for traction in [80.0_f64, -50.0_f64] {
            let cfg = uniaxial_case_2d(&mesh, traction, nonlinear);
            let result = NonlinearStaticAnalysis::solve(&mesh, &cfg)
                .unwrap_or_else(|err| panic!("{name} 2D Neo-Hookean solve failed: {err}"));
            assert_uniaxial_result(&mesh, true, traction, 1.0, &result);
        }
    }

    let meshes_3d = [
        ("Tet4", tetrahedral_mesh(2, 2, 2, 2.0, 1.0, 1.0)),
        ("Hex8", structured_hex(2, 2, 2, 2.0, 1.0, 1.0, false)),
    ];
    for (name, mesh) in meshes_3d {
        for traction in [80.0_f64, -50.0_f64] {
            let cfg = uniaxial_case_3d(&mesh, 1.0, traction, nonlinear);
            let result = NonlinearStaticAnalysis::solve(&mesh, &cfg)
                .unwrap_or_else(|err| panic!("{name} 3D Neo-Hookean solve failed: {err}"));
            assert_uniaxial_result(&mesh, false, traction, 1.0, &result);
        }
    }
}

fn rotation_2d(angle: f64) -> [[f64; 3]; 3] {
    let (s, c) = (angle.sin(), angle.cos());
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn rotation_3d(axis: [f64; 3], angle: f64) -> [[f64; 3]; 3] {
    let norm = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let (x, y, z) = (axis[0] / norm, axis[1] / norm, axis[2] / norm);
    let (s, c) = (angle.sin(), angle.cos());
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}

fn mat_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

#[test]
fn neo_hookean_rigid_rotation_objectivity_is_preserved() {
    let nonlinear = NonlinearConfig {
        initial_increment: 0.5,
        max_increment: 0.5,
        ..Default::default()
    };

    let mesh_2d = structured_quad(3, 2, 2.0, 1.0, false);
    let f_2d = [[1.15, 0.05, 0.0], [-0.02, 0.92, 0.0], [0.0, 0.0, 1.0]];
    let r_2d = rotation_2d(0.6);
    let rf_2d = mat_mul(r_2d, f_2d);
    let unrotated = NonlinearStaticAnalysis::solve(
        &mesh_2d,
        &affine_case(&mesh_2d, ElasticityKind::PlaneStrain, f_2d, nonlinear),
    )
    .unwrap();
    let rotated = NonlinearStaticAnalysis::solve(
        &mesh_2d,
        &affine_case(&mesh_2d, ElasticityKind::PlaneStrain, rf_2d, nonlinear),
    )
    .unwrap();
    let expected_vm_2d = cauchy_von_mises_from_f(ElasticityKind::PlaneStrain, rf_2d);
    assert_affine_result(&mesh_2d, &rf_2d, &rotated, expected_vm_2d);
    for (a, b) in unrotated
        .nodal_von_mises
        .iter()
        .zip(&rotated.nodal_von_mises)
    {
        assert_relative_eq!(*a, *b, max_relative = 1e-7, epsilon = 1e-6);
    }

    let mesh_3d = structured_hex(2, 2, 2, 2.0, 1.0, 1.0, false);
    let f_3d = [
        [1.12, 0.04, -0.02],
        [-0.03, 0.94, 0.03],
        [0.02, -0.01, 1.06],
    ];
    let r_3d = rotation_3d([1.0, 2.0, 3.0], 0.7);
    let rf_3d = mat_mul(r_3d, f_3d);
    let unrotated_3d = NonlinearStaticAnalysis::solve(
        &mesh_3d,
        &affine_case(&mesh_3d, ElasticityKind::ThreeDimensional, f_3d, nonlinear),
    )
    .unwrap();
    let rotated_3d = NonlinearStaticAnalysis::solve(
        &mesh_3d,
        &affine_case(&mesh_3d, ElasticityKind::ThreeDimensional, rf_3d, nonlinear),
    )
    .unwrap();
    let expected_vm_3d = cauchy_von_mises_from_f(ElasticityKind::ThreeDimensional, rf_3d);
    assert_affine_result(&mesh_3d, &rf_3d, &rotated_3d, expected_vm_3d);
    for (a, b) in unrotated_3d
        .nodal_von_mises
        .iter()
        .zip(&rotated_3d.nodal_von_mises)
    {
        assert_relative_eq!(*a, *b, max_relative = 1e-7, epsilon = 1e-6);
    }
}

#[test]
fn neo_hookean_four_element_patch_tests_reproduce_affine_field() {
    let nonlinear = NonlinearConfig {
        initial_increment: 0.5,
        max_increment: 0.5,
        ..Default::default()
    };
    let (lx, ly) = (2.0_f64, 1.5_f64);
    let (dx, dy) = (lx / 4.0, ly / 3.0);
    let f_2d = [[1.10, 0.04, 0.0], [-0.03, 0.95, 0.0], [0.0, 0.0, 1.0]];
    let expected_vm_2d = cauchy_von_mises_from_f(ElasticityKind::PlaneStrain, f_2d);

    for split in [true, false] {
        let mut mesh = structured_quad(4, 3, lx, ly, split);
        let mut rng = Lcg::new(0x5EED_1234_5678_9ABC);
        for p in &mut mesh.nodes {
            let interior = p[0] > 1e-12 && p[0] < lx - 1e-12 && p[1] > 1e-12 && p[1] < ly - 1e-12;
            if interior {
                p[0] += 0.12 * dx * rng.next_signed();
                p[1] += 0.12 * dy * rng.next_signed();
            }
        }
        let cfg = affine_case(&mesh, ElasticityKind::PlaneStrain, f_2d, nonlinear);
        let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap();
        assert_affine_result(&mesh, &f_2d, &result, expected_vm_2d);
    }

    let (lx, ly, lz) = (2.0_f64, 1.5_f64, 1.2_f64);
    let (dx, dy, dz) = (lx / 3.0, ly / 2.0, lz / 2.0);
    let min_spacing = dx.min(dy).min(dz);
    let f_3d = [
        [1.10, 0.03, -0.02],
        [-0.01, 0.96, 0.02],
        [0.02, -0.01, 1.08],
    ];
    let expected_vm_3d = cauchy_von_mises_from_f(ElasticityKind::ThreeDimensional, f_3d);

    for split in [true, false] {
        let mut mesh = structured_hex(3, 2, 2, lx, ly, lz, split);
        let mut rng = Lcg::new(0x3D3D_CAFE_BABE_0001);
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
        let cfg = affine_case(&mesh, ElasticityKind::ThreeDimensional, f_3d, nonlinear);
        let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).unwrap();
        assert_affine_result(&mesh, &f_3d, &result, expected_vm_3d);
    }
}

#[test]
fn neo_hookean_newton_iterations_show_quadratic_convergence() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, false);
    let traction = 80.0_f64;
    let tolerances = [1e-3_f64, 1e-6, 1e-9];
    let mut iterations = Vec::new();
    let mut displacements = Vec::new();
    for tol in tolerances {
        let cfg = uniaxial_case_2d(
            &mesh,
            traction,
            NonlinearConfig {
                initial_increment: 1.0,
                min_increment: 1.0,
                max_increment: 1.0,
                max_iterations: 25,
                residual_tolerance: tol,
                displacement_tolerance: 1e-14,
                max_steps: 10,
            },
        );
        let result = NonlinearStaticAnalysis::solve(&mesh, &cfg)
            .unwrap_or_else(|err| panic!("solve at tolerance {tol:e} failed: {err}"));
        assert_eq!(result.load_steps.len(), 1);
        let step = &result.load_steps[0];
        assert!(
            step.relative_residual <= tol,
            "final relative residual {} > {tol:e}",
            step.relative_residual
        );
        assert!(step.iterations >= 1);
        iterations.push(step.iterations);
        displacements.push(result.u_full);
    }
    for pair in iterations.windows(2) {
        assert!(
            pair[1] <= pair[0] + 2,
            "Newton iterations grew faster than quadratic: {iterations:?}"
        );
    }
    assert!(
        iterations.last().copied().unwrap() <= 9,
        "Newton converged too slowly: {iterations:?}"
    );
    for other in &displacements[1..] {
        for (a, b) in displacements[0].iter().zip(other) {
            assert_relative_eq!(*a, *b, max_relative = 1e-7, epsilon = 1e-10);
        }
    }
}

fn discrete_grad_from_b(b: &DMatrix<f64>, u_e: &[f64], dim: usize, out: &mut [[f64; 3]; 3]) {
    for row in out.iter_mut() {
        for value in row.iter_mut() {
            *value = 0.0;
        }
    }
    if dim == 2 {
        for a in 0..(u_e.len() / 2) {
            let ux = u_e[2 * a];
            let uy = u_e[2 * a + 1];
            out[0][0] += b[(0, 2 * a)] * ux;
            out[0][1] += b[(2, 2 * a)] * ux;
            out[1][0] += b[(2, 2 * a + 1)] * uy;
            out[1][1] += b[(1, 2 * a + 1)] * uy;
        }
    } else {
        for a in 0..(u_e.len() / 3) {
            let ux = u_e[3 * a];
            let uy = u_e[3 * a + 1];
            let uz = u_e[3 * a + 2];
            out[0][0] += b[(0, 3 * a)] * ux;
            out[0][1] += b[(3, 3 * a)] * ux;
            out[0][2] += b[(5, 3 * a)] * ux;
            out[1][0] += b[(3, 3 * a + 1)] * uy;
            out[1][1] += b[(1, 3 * a + 1)] * uy;
            out[1][2] += b[(4, 3 * a + 1)] * uy;
            out[2][0] += b[(5, 3 * a + 2)] * uz;
            out[2][1] += b[(4, 3 * a + 2)] * uz;
            out[2][2] += b[(2, 3 * a + 2)] * uz;
        }
    }
}

fn neo_hookean_mms_error(mesh: &Mesh, result: &NonlinearAnalysisResult, a: f64) -> (f64, f64) {
    let dim = mesh.dim;
    let mut l2_sq = 0.0_f64;
    let mut h1_sq = 0.0_f64;
    for cell in mesh.domain_cells() {
        let elem = element_for_cell(cell.cell_type).unwrap();
        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
        let mut u_e = Vec::with_capacity(cell.nodes.len() * dim);
        for &n in &cell.nodes {
            for comp in 0..dim {
                u_e.push(result.u_full[n * dim + comp]);
            }
        }
        let dummy = rust_fem::material::LinearElastic::new(1.0, 0.0, mesh_kind(dim)).unwrap();
        let resp = elem.compute(&coords, &dummy).unwrap();
        for gp in &resp.gauss {
            let nat = &gp.local_coords;
            let shape = elem.shape_at(nat);
            let mut x_gp = [0.0_f64; 3];
            for (node, &na) in shape.iter().enumerate() {
                for k in 0..dim {
                    x_gp[k] += na * coords[node][k];
                }
            }
            let u_star = [a * x_gp[1] * x_gp[1], 0.0, 0.0];
            let mut u_h = [0.0_f64; 3];
            for (node, &na) in shape.iter().enumerate() {
                for k in 0..dim {
                    u_h[k] += na * u_e[node * dim + k];
                }
            }
            let b = elem.strain_disp_at(nat, &coords).unwrap();
            let mut grad_h = [[0.0_f64; 3]; 3];
            discrete_grad_from_b(&b, &u_e, dim, &mut grad_h);
            let mut grad_star = [[0.0_f64; 3]; 3];
            grad_star[0][1] = 2.0 * a * x_gp[1];
            let dv = gp.weight * gp.det_j;
            for k in 0..dim {
                let du = u_star[k] - u_h[k];
                l2_sq += dv * du * du;
                for j in 0..dim {
                    let dg = grad_star[k][j] - grad_h[k][j];
                    h1_sq += dv * dg * dg;
                }
            }
        }
    }
    (l2_sq.sqrt(), h1_sq.sqrt())
}

fn mesh_kind(dim: usize) -> ElasticityKind {
    if dim == 2 {
        ElasticityKind::PlaneStrain
    } else {
        ElasticityKind::ThreeDimensional
    }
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

fn run_neo_mms(mesh: &Mesh, a: f64) -> (f64, f64) {
    let dim = mesh.dim;
    let kind = mesh_kind(dim);
    let mu = E / (2.0 * (1.0 + NU));
    let flags = boundary_flags(mesh);
    let mut dirichlet = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        if !flags[node] {
            continue;
        }
        let exact = [a * p[1] * p[1], 0.0, 0.0];
        for (comp, &exact_comp) in exact.iter().enumerate().take(dim) {
            dirichlet.push(DirichletSpec {
                group: None,
                node: Some(node),
                components: vec![comp],
                value: Some(exact_comp),
            });
        }
    }
    let mut cfg = base_case(
        neo_material(kind),
        Some(NonlinearConfig {
            initial_increment: 0.5,
            max_increment: 0.5,
            ..Default::default()
        }),
    );
    cfg.dirichlet = dirichlet;
    cfg.body_force = [-2.0 * a * mu, 0.0, 0.0];
    let result = NonlinearStaticAnalysis::solve(mesh, &cfg)
        .unwrap_or_else(|err| panic!("Neo-Hookean MMS solve failed: {err}"));
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);
    neo_hookean_mms_error(mesh, &result, a)
}

#[test]
fn neo_hookean_mms_convergence_rates_2d_and_3d() {
    let a = 0.05_f64;
    let levels_2d = [4_usize, 8, 16];
    let expected_2d = [
        ("Tri3", true, (1.75, 2.25), (0.80, 1.20)),
        ("Quad4", false, (1.80, 2.20), (0.85, 1.15)),
    ];
    for (name, split, l2_band, h1_band) in expected_2d {
        let mut l2 = Vec::new();
        let mut h1 = Vec::new();
        for &n in &levels_2d {
            let mesh = structured_quad(n, n, 1.0, 1.0, split);
            let (l2_e, h1_e) = run_neo_mms(&mesh, a);
            l2.push(l2_e);
            h1.push(h1_e);
        }
        let r_l2 = convergence_rates(&levels_2d, 1.0, &l2);
        let r_h1 = convergence_rates(&levels_2d, 1.0, &h1);
        println!("{name} Neo-Hookean MMS 2D L2={l2:?} H1={h1:?}");
        println!("{name} rates L2={r_l2:?} H1={r_h1:?}");
        for &r in &r_l2 {
            assert!(
                (l2_band.0..=l2_band.1).contains(&r),
                "{name} r_L2 = {r} outside [{}, {}]",
                l2_band.0,
                l2_band.1
            );
        }
        for &r in &r_h1 {
            assert!(
                (h1_band.0..=h1_band.1).contains(&r),
                "{name} r_H1 = {r} outside [{}, {}]",
                h1_band.0,
                h1_band.1
            );
        }
    }

    let levels_3d = [2_usize, 4];
    let expected_3d = [
        ("Tet4", true, (1.70, 2.30), (0.75, 1.25)),
        ("Hex8", false, (1.75, 2.25), (0.80, 1.20)),
    ];
    for (name, split, l2_band, h1_band) in expected_3d {
        let mut l2 = Vec::new();
        let mut h1 = Vec::new();
        for &n in &levels_3d {
            let mesh = structured_hex(n, n, n, 1.0, 1.0, 1.0, split);
            let (l2_e, h1_e) = run_neo_mms(&mesh, a);
            l2.push(l2_e);
            h1.push(h1_e);
        }
        let r_l2 = convergence_rates(&levels_3d, 1.0, &l2);
        let r_h1 = convergence_rates(&levels_3d, 1.0, &h1);
        println!("{name} Neo-Hookean MMS 3D L2={l2:?} H1={h1:?}");
        println!("{name} rates L2={r_l2:?} H1={r_h1:?}");
        for &r in &r_l2 {
            assert!(
                (l2_band.0..=l2_band.1).contains(&r),
                "{name} r_L2 = {r} outside [{}, {}]",
                l2_band.0,
                l2_band.1
            );
        }
        for &r in &r_h1 {
            assert!(
                (h1_band.0..=h1_band.1).contains(&r),
                "{name} r_H1 = {r} outside [{}, {}]",
                h1_band.0,
                h1_band.1
            );
        }
    }
}

#[test]
fn neo_hookean_invalid_det_f_errors_without_partial_outputs() {
    let mesh = structured_quad(1, 1, 1.0, 1.0, false);
    let origin = node_index_at(&mesh, [0.0, 0.0, 0.0]);
    let dir = common::temp_dir("neo-invalid-detf");
    let vtu_path = dir.join("out/result.vtu");
    let json_path = dir.join("out/result.json");
    let mut cfg = base_case(
        neo_material(ElasticityKind::PlaneStrain),
        Some(NonlinearConfig {
            initial_increment: 0.5,
            min_increment: 0.5,
            max_increment: 0.5,
            max_steps: 4,
            ..Default::default()
        }),
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: None,
        },
        DirichletSpec {
            group: None,
            node: Some(origin),
            components: vec![1],
            value: None,
        },
        DirichletSpec {
            group: Some("right".into()),
            node: None,
            components: vec![0],
            value: Some(-2.0),
        },
    ];
    cfg.output_vtu = Some(vtu_path.clone());
    cfg.output_json = Some(json_path.clone());

    let err = NonlinearStaticAnalysis::solve(&mesh, &cfg)
        .expect_err("inverted deformation must be rejected");
    match &err {
        FemError::NonlinearSolveFailed { reason, .. } => {
            assert!(
                reason.contains("det F") || reason.contains("NeoHookean"),
                "unexpected failure reason: {reason}"
            );
        }
        other => panic!("expected NonlinearSolveFailed, got {other}"),
    }
    assert!(!vtu_path.exists());
    assert!(!json_path.exists());

    let err =
        NonlinearStaticAnalysis::run(&mesh, &cfg).expect_err("invalid final state must fail run");
    assert!(matches!(err, FemError::NonlinearSolveFailed { .. }));
    assert!(!vtu_path.exists());
    assert!(!json_path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
