use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::{DMatrix, DVector};

use rust_fem::analysis::{LinearStaticAnalysis, NonlinearAnalysisResult, NonlinearStaticAnalysis};
use rust_fem::io::{
    CaseConfig, DirichletSpec, MaterialSpec, NodalForceSpec, NonlinearConfig, SurfaceTractionSpec,
};
use rust_fem::material::{
    ElasticityKind, J2Plasticity, J2PointResult, J2State, MaterialModel, von_mises_stress,
};
use rust_fem::mesh::{Cell, CellType, Mesh, structured_hex, structured_quad};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;
const YIELD: f64 = 250.0;
const HARDENING: f64 = 10_000.0;

fn j2_material(kind: ElasticityKind) -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::J2Plasticity,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind,
        yield_stress: Some(YIELD),
        hardening_modulus: Some(HARDENING),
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

fn on_boundary_2d(p: &[f64; 3], lx: f64, ly: f64) -> bool {
    p[0].abs() < 1e-12
        || (p[0] - lx).abs() < 1e-12
        || p[1].abs() < 1e-12
        || (p[1] - ly).abs() < 1e-12
}

fn on_boundary_3d(p: &[f64; 3], lx: f64, ly: f64, lz: f64) -> bool {
    p[0].abs() < 1e-12
        || (p[0] - lx).abs() < 1e-12
        || p[1].abs() < 1e-12
        || (p[1] - ly).abs() < 1e-12
        || p[2].abs() < 1e-12
        || (p[2] - lz).abs() < 1e-12
}

fn affine_displacement_2d(strain: [f64; 3], p: &[f64; 3]) -> [f64; 2] {
    [
        strain[0] * p[0] + 0.5 * strain[2] * p[1],
        strain[1] * p[1] + 0.5 * strain[2] * p[0],
    ]
}

fn affine_displacement_3d(strain: [f64; 6], p: &[f64; 3]) -> [f64; 3] {
    [
        strain[0] * p[0] + 0.5 * strain[3] * p[1] + 0.5 * strain[5] * p[2],
        strain[1] * p[1] + 0.5 * strain[3] * p[0] + 0.5 * strain[4] * p[2],
        strain[2] * p[2] + 0.5 * strain[4] * p[1] + 0.5 * strain[5] * p[0],
    ]
}

fn uniform_benchmark_case_2d(mesh: &Mesh, lx: f64, ly: f64, strain: [f64; 3]) -> CaseConfig {
    let mut dirichlet = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        if !on_boundary_2d(p, lx, ly) {
            continue;
        }
        let u = affine_displacement_2d(strain, p);
        for (comp, &value) in u.iter().enumerate() {
            dirichlet.push(DirichletSpec {
                group: None,
                node: Some(node),
                components: vec![comp],
                value: Some(value),
            });
        }
    }
    let mut cfg = base_case(
        j2_material(ElasticityKind::PlaneStrain),
        Some(NonlinearConfig {
            initial_increment: 0.25,
            ..Default::default()
        }),
    );
    cfg.dirichlet = dirichlet;
    cfg
}

fn uniform_benchmark_case_3d(
    mesh: &Mesh,
    lx: f64,
    ly: f64,
    lz: f64,
    strain: [f64; 6],
) -> CaseConfig {
    let mut dirichlet = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        if !on_boundary_3d(p, lx, ly, lz) {
            continue;
        }
        let u = affine_displacement_3d(strain, p);
        for (comp, &value) in u.iter().enumerate() {
            dirichlet.push(DirichletSpec {
                group: None,
                node: Some(node),
                components: vec![comp],
                value: Some(value),
            });
        }
    }
    let mut cfg = base_case(
        j2_material(ElasticityKind::ThreeDimensional),
        Some(NonlinearConfig {
            initial_increment: 0.25,
            ..Default::default()
        }),
    );
    cfg.dirichlet = dirichlet;
    cfg
}

fn assert_plastic_uniform_result_2d(
    mesh: &Mesh,
    strain: [f64; 3],
    result: &rust_fem::analysis::NonlinearAnalysisResult,
) {
    assert_eq!(result.u_full.len(), mesh.nodes.len() * 2);
    assert_eq!(result.reaction_forces.len(), mesh.nodes.len() * 2);
    assert_eq!(result.nodal_von_mises.len(), mesh.nodes.len());
    let peeq = result
        .nodal_equivalent_plastic_strain
        .as_ref()
        .expect("J2 result must include PEEQ");
    assert_eq!(peeq.len(), mesh.nodes.len());
    assert_eq!(result.load_steps.len(), 4);
    assert_eq!(result.n_cutbacks, 0);

    for (node, p) in mesh.nodes.iter().enumerate() {
        let u = affine_displacement_2d(strain, p);
        assert_abs_diff_eq!(result.u_full[2 * node], u[0], epsilon = 1e-10);
        assert_abs_diff_eq!(result.u_full[2 * node + 1], u[1], epsilon = 1e-10);
    }

    let material = J2Plasticity::new(E, NU, ElasticityKind::PlaneStrain, YIELD, HARDENING).unwrap();
    let expected_point = material.update(&strain, &J2State::default()).unwrap();
    let expected_peeq = expected_point.state.equivalent_plastic_strain;
    assert!(expected_peeq > 0.0, "benchmark strain must exceed yield");
    let expected_vm = von_mises_stress(
        expected_point.stress_3d[0],
        expected_point.stress_3d[1],
        expected_point.stress_3d[2],
        expected_point.stress_3d[3],
        expected_point.stress_3d[4],
        expected_point.stress_3d[5],
    );
    for (node, &vm) in result.nodal_von_mises.iter().enumerate() {
        assert!(
            (vm - expected_vm).abs() <= 1e-8 * expected_vm.abs().max(1.0),
            "node {node} nodal von Mises mismatch: {vm} vs {expected_vm}"
        );
        assert!(
            (peeq[node] - expected_peeq).abs() <= 1e-8 * expected_peeq.abs().max(1e-10),
            "node {node} PEEQ mismatch: {} vs {expected_peeq}",
            peeq[node]
        );
    }
    for (k, &value) in result.report.reaction_sum.iter().enumerate() {
        assert!(
            value.abs() < 1e-6 * expected_vm.max(1.0),
            "reaction_sum[{k}] = {value} should vanish"
        );
    }
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);
}

fn assert_plastic_uniform_result_3d(
    mesh: &Mesh,
    strain: [f64; 6],
    result: &rust_fem::analysis::NonlinearAnalysisResult,
) {
    assert_eq!(result.u_full.len(), mesh.nodes.len() * 3);
    assert_eq!(result.reaction_forces.len(), mesh.nodes.len() * 3);
    assert_eq!(result.nodal_von_mises.len(), mesh.nodes.len());
    let peeq = result
        .nodal_equivalent_plastic_strain
        .as_ref()
        .expect("J2 result must include PEEQ");
    assert_eq!(peeq.len(), mesh.nodes.len());
    assert_eq!(result.load_steps.len(), 4);
    assert_eq!(result.n_cutbacks, 0);

    for (node, p) in mesh.nodes.iter().enumerate() {
        let u = affine_displacement_3d(strain, p);
        for (comp, &value) in u.iter().enumerate() {
            assert_abs_diff_eq!(result.u_full[3 * node + comp], value, epsilon = 1e-10);
        }
    }

    let material =
        J2Plasticity::new(E, NU, ElasticityKind::ThreeDimensional, YIELD, HARDENING).unwrap();
    let expected_point = material.update(&strain, &J2State::default()).unwrap();
    let expected_peeq = expected_point.state.equivalent_plastic_strain;
    assert!(expected_peeq > 0.0, "benchmark strain must exceed yield");
    let expected_vm = von_mises_stress(
        expected_point.stress_3d[0],
        expected_point.stress_3d[1],
        expected_point.stress_3d[2],
        expected_point.stress_3d[3],
        expected_point.stress_3d[4],
        expected_point.stress_3d[5],
    );
    for (node, &vm) in result.nodal_von_mises.iter().enumerate() {
        assert!(
            (vm - expected_vm).abs() <= 1e-8 * expected_vm.abs().max(1.0),
            "node {node} nodal von Mises mismatch: {vm} vs {expected_vm}"
        );
        assert!(
            (peeq[node] - expected_peeq).abs() <= 1e-8 * expected_peeq.abs().max(1e-10),
            "node {node} PEEQ mismatch: {} vs {expected_peeq}",
            peeq[node]
        );
    }
    for (k, &value) in result.report.reaction_sum.iter().enumerate() {
        assert!(
            value.abs() < 1e-6 * expected_vm.max(1.0),
            "reaction_sum[{k}] = {value} should vanish"
        );
    }
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);
}

#[test]
fn j2_plane_strain_tri3_uniform_deformation_matches_material_point() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, true);
    let strain = [0.012, -0.002, 0.003];
    let cfg = uniform_benchmark_case_2d(&mesh, 2.0, 1.0, strain);
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("Tri3 uniform J2 solve failed");
    assert_plastic_uniform_result_2d(&mesh, strain, &result);
}
#[test]
fn j2_three_dimensional_tet4_uniform_deformation_matches_material_point() {
    let mesh = tetrahedral_mesh(2, 2, 2, 2.0, 1.0, 1.0);
    let strain = [0.010, -0.003, -0.002, 0.004, 0.002, -0.001];
    let cfg = uniform_benchmark_case_3d(&mesh, 2.0, 1.0, 1.0, strain);
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("Tet4 uniform J2 solve failed");
    assert_plastic_uniform_result_3d(&mesh, strain, &result);
}

#[test]
fn j2_three_dimensional_hex8_uniform_deformation_matches_material_point() {
    let mesh = structured_hex(2, 2, 2, 2.0, 1.0, 1.0, false);
    let strain = [0.010, -0.003, -0.002, 0.004, 0.002, -0.001];
    let cfg = uniform_benchmark_case_3d(&mesh, 2.0, 1.0, 1.0, strain);
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("Hex8 uniform J2 solve failed");
    assert_plastic_uniform_result_3d(&mesh, strain, &result);
}

fn tetrahedral_mesh(nx: usize, ny: usize, nz: usize, lx: f64, ly: f64, lz: f64) -> Mesh {
    let mut mesh = structured_hex(nx, ny, nz, lx, ly, lz, true);
    // A Tet4 surface is triangulated: split each Quad4 boundary face into two
    // Tri3 cells so traction integration matches the Tet4 trace space.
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

fn node_index_at(mesh: &Mesh, target: [f64; 3]) -> usize {
    mesh.nodes
        .iter()
        .position(|p| (0..3).all(|k| (p[k] - target[k]).abs() < 1e-12))
        .unwrap_or_else(|| panic!("no node at {target:?}"))
}

fn uniaxial_case_2d(mesh: &Mesh, traction: f64, nonlinear: NonlinearConfig) -> CaseConfig {
    let origin = node_index_at(mesh, [0.0, 0.0, 0.0]);
    let mut cfg = base_case(j2_material(ElasticityKind::PlaneStrain), Some(nonlinear));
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
        j2_material(ElasticityKind::ThreeDimensional),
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

fn material_point_uniaxial(
    kind: ElasticityKind,
    traction: f64,
    factors: &[f64],
) -> (Vec<f64>, J2State, J2PointResult) {
    let material = J2Plasticity::new(E, NU, kind, YIELD, HARDENING).unwrap();
    let dim = material.strain_dim();
    let k = if kind == ElasticityKind::PlaneStrain {
        2
    } else {
        3
    };
    let mut strain = vec![0.0_f64; dim];
    let mut state = J2State::default();
    let mut last = material.update(&strain, &state).unwrap();
    for &factor in factors {
        let target = traction * factor;
        let mut converged = false;
        for _ in 0..100 {
            let point = material.update(&strain, &state).unwrap();
            let residual = DVector::from_fn(k, |i, _| {
                point.stress[i] - if i == 0 { target } else { 0.0 }
            });
            if residual.norm() <= 1e-12 * target.abs().max(1.0) {
                converged = true;
                break;
            }
            let tang = DMatrix::from_fn(k, k, |i, j| point.tangent[(i, j)]);
            let delta = tang.lu().solve(&(-&residual)).expect("singular J2 tangent");
            for i in 0..k {
                strain[i] += delta[i];
            }
        }
        assert!(converged, "material point uniaxial solve did not converge");
        last = material.update(&strain, &state).unwrap();
        state = last.state;
    }
    let final_point = material.update(&strain, &state).unwrap();
    // The committed state equals the strain-consistent state at the final strain.
    assert_relative_eq!(
        final_point.state.equivalent_plastic_strain,
        state.equivalent_plastic_strain,
        max_relative = 1e-12,
        epsilon = 1e-15
    );
    (strain, state, last)
}

fn assert_uniaxial_field_2d(
    mesh: &Mesh,
    ly: f64,
    traction: f64,
    factors: &[f64],
    result: &NonlinearAnalysisResult,
) {
    let (strain, state, point) =
        material_point_uniaxial(ElasticityKind::PlaneStrain, traction, factors);
    assert!(state.equivalent_plastic_strain > 0.0);
    for (node, p) in mesh.nodes.iter().enumerate() {
        assert_relative_eq!(
            result.u_full[2 * node],
            strain[0] * p[0],
            max_relative = 1e-7,
            epsilon = 1e-10
        );
        assert_relative_eq!(
            result.u_full[2 * node + 1],
            strain[1] * p[1],
            max_relative = 1e-7,
            epsilon = 1e-10
        );
    }
    let expected_vm = von_mises_stress(
        point.stress_3d[0],
        point.stress_3d[1],
        point.stress_3d[2],
        point.stress_3d[3],
        point.stress_3d[4],
        point.stress_3d[5],
    );
    let peeq = result.nodal_equivalent_plastic_strain.as_ref().unwrap();
    for (&vm, &node_peeq) in result.nodal_von_mises.iter().zip(peeq) {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-6);
        assert_relative_eq!(
            node_peeq,
            state.equivalent_plastic_strain,
            max_relative = 1e-6,
            epsilon = 1e-10
        );
    }
    assert_relative_eq!(
        result.report.reaction_sum[0],
        -traction * ly,
        max_relative = 1e-6,
        epsilon = 1e-6
    );
    assert_abs_diff_eq!(result.report.reaction_sum[1], 0.0, epsilon = 1e-6);
    assert_abs_diff_eq!(result.report.reaction_sum[2], 0.0, epsilon = 1e-12);
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);
}

fn assert_uniaxial_field_3d(
    mesh: &Mesh,
    face_area: f64,
    traction: f64,
    factors: &[f64],
    result: &NonlinearAnalysisResult,
) {
    let (strain, state, point) =
        material_point_uniaxial(ElasticityKind::ThreeDimensional, traction, factors);
    assert!(state.equivalent_plastic_strain > 0.0);
    for (node, p) in mesh.nodes.iter().enumerate() {
        for comp in 0..3 {
            assert_relative_eq!(
                result.u_full[3 * node + comp],
                strain[comp] * p[comp],
                max_relative = 1e-7,
                epsilon = 1e-10
            );
        }
    }
    let expected_vm = von_mises_stress(
        point.stress_3d[0],
        point.stress_3d[1],
        point.stress_3d[2],
        point.stress_3d[3],
        point.stress_3d[4],
        point.stress_3d[5],
    );
    let peeq = result.nodal_equivalent_plastic_strain.as_ref().unwrap();
    for (&vm, &node_peeq) in result.nodal_von_mises.iter().zip(peeq) {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-6);
        assert_relative_eq!(
            node_peeq,
            state.equivalent_plastic_strain,
            max_relative = 1e-6,
            epsilon = 1e-10
        );
    }
    assert_relative_eq!(
        result.report.reaction_sum[0],
        -traction * face_area,
        max_relative = 1e-6,
        epsilon = 1e-6
    );
    assert_abs_diff_eq!(result.report.reaction_sum[1], 0.0, epsilon = 1e-6);
    assert_abs_diff_eq!(result.report.reaction_sum[2], 0.0, epsilon = 1e-6);
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);
}

#[test]
fn j2_plane_strain_tri3_uniaxial_analytic_benchmark() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, true);
    let traction = 300.0;
    let cfg = uniaxial_case_2d(
        &mesh,
        traction,
        NonlinearConfig {
            initial_increment: 0.25,
            ..Default::default()
        },
    );
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("Tri3 uniaxial solve failed");
    assert_eq!(result.load_steps.len(), 4);
    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    assert_uniaxial_field_2d(&mesh, 1.0, traction, &factors, &result);
}

#[test]
fn j2_three_dimensional_tet4_uniaxial_analytic_benchmark() {
    let mesh = tetrahedral_mesh(2, 2, 2, 2.0, 1.0, 1.0);
    let traction = 300.0;
    let cfg = uniaxial_case_3d(
        &mesh,
        1.0,
        traction,
        NonlinearConfig {
            initial_increment: 0.25,
            ..Default::default()
        },
    );
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("Tet4 uniaxial solve failed");
    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    assert_uniaxial_field_3d(&mesh, 1.0, traction, &factors, &result);
}

#[test]
fn j2_three_dimensional_hex8_uniaxial_analytic_benchmark() {
    let mesh = structured_hex(2, 2, 2, 2.0, 1.0, 1.0, false);
    let traction = 300.0;
    let cfg = uniaxial_case_3d(
        &mesh,
        1.0,
        traction,
        NonlinearConfig {
            initial_increment: 0.25,
            ..Default::default()
        },
    );
    let result = NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("Hex8 uniaxial solve failed");
    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    assert_uniaxial_field_3d(&mesh, 1.0, traction, &factors, &result);
}

fn three_dimensional_dead_load_meshes() -> Vec<Mesh> {
    vec![
        tetrahedral_mesh(2, 2, 1, 2.0, 1.0, 1.0),
        structured_hex(2, 2, 1, 2.0, 1.0, 1.0, false),
    ]
}

#[test]
fn j2_three_dimensional_reactions_and_equilibrium_match_linear_elastic_solution() {
    for mesh in three_dimensional_dead_load_meshes() {
        let dirichlet = vec![DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0, 1, 2],
            value: None,
        }];
        let tractions = vec![SurfaceTractionSpec {
            group: "right".into(),
            traction: [80.0, 10.0, -5.0],
        }];
        let nodal_forces = vec![NodalForceSpec {
            node: node_index_at(&mesh, [2.0, 1.0, 1.0]),
            force: [-30.0, 40.0, 20.0],
        }];
        let body_force = [0.0, -0.5, 0.25];

        let nonlinear_cfg = {
            let mut cfg = base_case(
                j2_material(ElasticityKind::ThreeDimensional),
                Some(NonlinearConfig {
                    initial_increment: 0.5,
                    max_increment: 0.5,
                    ..Default::default()
                }),
            );
            // Huge yield stress keeps the J2 path inside the elastic regime.
            cfg.material.yield_stress = Some(1.0e9);
            cfg.dirichlet = dirichlet.clone();
            cfg.surface_tractions = tractions.clone();
            cfg.nodal_forces = nodal_forces.clone();
            cfg.body_force = body_force;
            cfg
        };
        let linear_cfg = {
            let mut cfg = base_case(
                MaterialSpec {
                    model: MaterialModel::LinearElastic,
                    youngs_modulus: E,
                    poisson_ratio: NU,
                    kind: ElasticityKind::ThreeDimensional,
                    yield_stress: None,
                    hardening_modulus: None,
                },
                None,
            );
            cfg.dirichlet = dirichlet;
            cfg.surface_tractions = tractions;
            cfg.nodal_forces = nodal_forces;
            cfg.body_force = body_force;
            cfg
        };

        let linear = LinearStaticAnalysis::solve(&mesh, &linear_cfg).unwrap();
        let nonlinear = NonlinearStaticAnalysis::solve(&mesh, &nonlinear_cfg)
            .expect("elastic-regime 3D J2 solve failed");

        assert_eq!(nonlinear.u_full.len(), linear.u_full.len());
        for (got, want) in nonlinear.u_full.iter().zip(&linear.u_full) {
            assert_relative_eq!(*got, *want, max_relative = 1e-8, epsilon = 1e-11);
        }
        for (got, want) in nonlinear
            .reaction_forces
            .iter()
            .zip(&linear.reaction_forces)
        {
            assert_relative_eq!(*got, *want, max_relative = 1e-8, epsilon = 1e-6);
        }
        for (got, want) in nonlinear
            .nodal_von_mises
            .iter()
            .zip(&linear.nodal_von_mises)
        {
            assert_relative_eq!(*got, *want, max_relative = 1e-8, epsilon = 1e-6);
        }
        for (got, want) in nonlinear
            .report
            .reaction_sum
            .iter()
            .zip(&linear.report.reaction_sum)
        {
            assert_relative_eq!(*got, *want, max_relative = 1e-8, epsilon = 1e-6);
        }
        assert!(nonlinear.report.relative_residual <= 1e-8);
        assert!(nonlinear.report.equilibrium_rel_error <= 1e-8);
        // Constrained DOFs carry reactions; free DOFs report zero reaction.
        for (dof, &reaction) in nonlinear.reaction_forces.iter().enumerate() {
            let node = dof / 3;
            let fixed = mesh.nodes[node][0].abs() < 1e-12;
            if !fixed {
                assert!(
                    approx::abs_diff_eq!(reaction, 0.0, epsilon = 1e-12),
                    "free DOF {dof} must have zero reaction, got {reaction}"
                );
            }
        }
        let peeq = nonlinear.nodal_equivalent_plastic_strain.as_ref().unwrap();
        for &value in peeq {
            assert_abs_diff_eq!(value, 0.0, epsilon = 1e-15);
        }
        assert!(nonlinear.report.reaction_sum.iter().any(|v| v.abs() > 1.0));
    }
}

fn assert_cutback_rolls_back_state(
    mesh: &Mesh,
    kind: ElasticityKind,
    traction: f64,
    face_measure: f64,
    max_iterations: usize,
    make_case: impl Fn(&Mesh, NonlinearConfig) -> CaseConfig,
) {
    let cutback_cfg = make_case(
        mesh,
        NonlinearConfig {
            initial_increment: 0.25,
            min_increment: 1e-4,
            max_increment: 0.25,
            max_iterations: max_iterations as i64,
            max_steps: 1000,
            ..Default::default()
        },
    );
    let result =
        NonlinearStaticAnalysis::solve(mesh, &cutback_cfg).expect("cutback J2 solve failed");
    assert!(
        result.n_cutbacks >= 1,
        "expected at least one cutback, got {}",
        result.n_cutbacks
    );
    assert_relative_eq!(
        result.load_steps.last().unwrap().load_factor,
        1.0,
        epsilon = 1e-12
    );
    let converged_iterations: usize = result.load_steps.iter().map(|s| s.iterations).sum();
    assert!(result.n_newton_iterations > converged_iterations);
    assert!(result.report.equilibrium_rel_error <= 1e-8);

    // The committed state must match an independent material-point replay over
    // the converged load-factor path: failed attempts never polluted history.
    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    match kind {
        ElasticityKind::PlaneStrain => {
            // Tri3 mesh: right edge length = ly = 1.0.
            assert_uniaxial_field_2d(mesh, face_measure, traction, &factors, &result);
        }
        ElasticityKind::ThreeDimensional => {
            assert_uniaxial_field_3d(mesh, face_measure, traction, &factors, &result);
        }
        ElasticityKind::PlaneStress | ElasticityKind::Shell => unreachable!(),
    }
}

#[test]
fn j2_tri3_cutback_restores_state_and_matches_material_point() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, true);
    let traction = 300.0;
    assert_cutback_rolls_back_state(
        &mesh,
        ElasticityKind::PlaneStrain,
        traction,
        1.0,
        5,
        |mesh, nonlinear| uniaxial_case_2d(mesh, traction, nonlinear),
    );
}

#[test]
fn j2_tet4_cutback_restores_state_and_matches_material_point() {
    let mesh = tetrahedral_mesh(2, 2, 2, 2.0, 1.0, 1.0);
    let traction = 1000.0;
    assert_cutback_rolls_back_state(
        &mesh,
        ElasticityKind::ThreeDimensional,
        traction,
        1.0,
        5,
        |mesh, nonlinear| uniaxial_case_3d(mesh, 1.0, traction, nonlinear),
    );
}

#[test]
fn j2_hex8_cutback_restores_state_and_matches_material_point() {
    let mesh = structured_hex(2, 2, 2, 2.0, 1.0, 1.0, false);
    let traction = 1000.0;
    assert_cutback_rolls_back_state(
        &mesh,
        ElasticityKind::ThreeDimensional,
        traction,
        1.0,
        5,
        |mesh, nonlinear| uniaxial_case_3d(mesh, 1.0, traction, nonlinear),
    );
}
