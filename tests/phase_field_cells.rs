use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::DVector;

use rust_fem::analysis::{
    LinearStaticAnalysis, PhaseFieldAnalysisResult, PhaseFieldStaticAnalysis,
};
use rust_fem::element::element_for_cell;
use rust_fem::error::FemError;
use rust_fem::io::{
    CaseConfig, DirichletSpec, FractureConfig, FractureModel, MaterialSpec, NodalForceSpec,
    NonlinearConfig, SurfaceTractionSpec,
};
use rust_fem::material::{
    ElasticityKind, LinearElastic, MaterialModel, PhaseFieldAT2, PhaseFieldState, von_mises_stress,
};
use rust_fem::mesh::{Cell, CellType, Mesh, structured_hex, structured_quad};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;
const GC: f64 = 2.7;
const LENGTH_SCALE: f64 = 0.015;
const RESIDUAL_STIFFNESS: f64 = 1.0e-8;

fn linear_material_spec(kind: ElasticityKind) -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::LinearElastic,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind,
        yield_stress: None,
        hardening_modulus: None,
    }
}

fn fracture_config(
    gc: f64,
    length_scale: f64,
    initial_crack_group: Option<&str>,
) -> FractureConfig {
    FractureConfig {
        model: FractureModel::PhaseFieldAT2,
        critical_energy_release_rate: gc,
        length_scale,
        residual_stiffness: RESIDUAL_STIFFNESS,
        initial_crack_group: initial_crack_group.map(str::to_string),
        damage_tolerance: 1.0e-6,
    }
}

fn phase_field_cfg(
    kind: ElasticityKind,
    fracture: FractureConfig,
    nonlinear: NonlinearConfig,
) -> CaseConfig {
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: linear_material_spec(kind),
        dirichlet: Vec::new(),
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear: Some(nonlinear),
        fracture: Some(fracture),
        shell: None,
        contact: None,
    }
}

fn phase_material(kind: ElasticityKind) -> PhaseFieldAT2 {
    PhaseFieldAT2::new(E, NU, kind, GC, LENGTH_SCALE, RESIDUAL_STIFFNESS).unwrap()
}

fn analytic_uniform_damage(material: &PhaseFieldAT2, strain: &[f64]) -> f64 {
    let psi_plus = material
        .update(strain, 0.0, &PhaseFieldState::default())
        .unwrap()
        .psi_plus;
    let gc_over_l = material.critical_energy_release_rate / material.length_scale;
    2.0 * psi_plus / (2.0 * psi_plus + gc_over_l)
}

fn on_boundary_2d(p: &[f64; 3], lx: f64, ly: f64) -> bool {
    p[0].abs() < 1e-12
        || (p[0] - lx).abs() < 1e-12
        || p[1].abs() < 1e-12
        || (p[1] - ly).abs() < 1e-12
}

fn affine_displacement_2d(strain: [f64; 3], p: &[f64; 3]) -> [f64; 2] {
    [
        strain[0] * p[0] + 0.5 * strain[2] * p[1],
        strain[1] * p[1] + 0.5 * strain[2] * p[0],
    ]
}

fn uniform_strain_dirichlet_2d(
    mesh: &Mesh,
    lx: f64,
    ly: f64,
    strain: [f64; 3],
) -> Vec<DirichletSpec> {
    let mut specs = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        if !on_boundary_2d(p, lx, ly) {
            continue;
        }
        let u = affine_displacement_2d(strain, p);
        for (comp, &value) in u.iter().enumerate() {
            specs.push(DirichletSpec {
                group: None,
                node: Some(node),
                components: vec![comp],
                value: Some(value),
            });
        }
    }
    specs
}

fn on_boundary_3d(p: &[f64; 3], lx: f64, ly: f64, lz: f64) -> bool {
    p[0].abs() < 1e-12
        || (p[0] - lx).abs() < 1e-12
        || p[1].abs() < 1e-12
        || (p[1] - ly).abs() < 1e-12
        || p[2].abs() < 1e-12
        || (p[2] - lz).abs() < 1e-12
}

fn affine_displacement_3d(strain: [f64; 6], p: &[f64; 3]) -> [f64; 3] {
    [
        strain[0] * p[0] + 0.5 * strain[3] * p[1] + 0.5 * strain[5] * p[2],
        strain[1] * p[1] + 0.5 * strain[3] * p[0] + 0.5 * strain[4] * p[2],
        strain[2] * p[2] + 0.5 * strain[4] * p[1] + 0.5 * strain[5] * p[0],
    ]
}

fn uniform_strain_dirichlet_3d(
    mesh: &Mesh,
    lx: f64,
    ly: f64,
    lz: f64,
    strain: [f64; 6],
) -> Vec<DirichletSpec> {
    let mut specs = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        if !on_boundary_3d(p, lx, ly, lz) {
            continue;
        }
        let u = affine_displacement_3d(strain, p);
        for (comp, &value) in u.iter().enumerate() {
            specs.push(DirichletSpec {
                group: None,
                node: Some(node),
                components: vec![comp],
                value: Some(value),
            });
        }
    }
    specs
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

fn assert_phase_field_matches_linear(mesh: &Mesh, phase_cfg: &CaseConfig, label: &str) {
    let mut linear_cfg = phase_cfg.clone();
    linear_cfg.fracture = None;
    linear_cfg.nonlinear = None;

    let phase_result = PhaseFieldStaticAnalysis::solve(mesh, phase_cfg)
        .unwrap_or_else(|err| panic!("{label} phase-field patch solve failed: {err}"));
    let linear_result = LinearStaticAnalysis::solve(mesh, &linear_cfg)
        .unwrap_or_else(|err| panic!("{label} linear patch solve failed: {err}"));
    assert_phase_field_result_shape(&phase_result, mesh);
    assert!(
        phase_result.nodal_damage.iter().all(|&d| d < 1e-9),
        "{label}: negligible damage expected, got {:?}",
        phase_result.nodal_damage
    );
    for (got, want) in phase_result.u_full.iter().zip(&linear_result.u_full) {
        assert_relative_eq!(*got, *want, max_relative = 1e-6, epsilon = 1e-12);
    }
    for (got, want) in phase_result
        .reaction_forces
        .iter()
        .zip(&linear_result.reaction_forces)
    {
        assert_relative_eq!(*got, *want, max_relative = 1e-7, epsilon = 1e-6);
    }
    for (got, want) in phase_result
        .nodal_von_mises
        .iter()
        .zip(&linear_result.nodal_von_mises)
    {
        assert_relative_eq!(*got, *want, max_relative = 1e-6, epsilon = 1e-5);
    }
    assert!(phase_result.report.equilibrium_rel_error <= 1e-8);
    assert!(phase_result.report.relative_residual <= 1e-8);
}

fn assert_phase_field_result_shape(result: &PhaseFieldAnalysisResult, mesh: &Mesh) {
    assert_eq!(result.u_full.len(), mesh.nodes.len() * mesh.dim);
    assert_eq!(result.reaction_forces.len(), mesh.nodes.len() * mesh.dim);
    assert_eq!(result.nodal_von_mises.len(), mesh.nodes.len());
    assert_eq!(result.nodal_damage.len(), mesh.nodes.len());
    assert_eq!(result.report.n_nodes, mesh.nodes.len());
    assert_eq!(result.report.n_elements, mesh.domain_cells().len());
    assert_eq!(result.report.n_total_dof, mesh.nodes.len() * mesh.dim);
    let total_staggers: usize = result.load_steps.iter().map(|step| step.staggers).sum();
    assert!(result.n_staggers >= total_staggers);
    for step in &result.load_steps {
        assert!(step.staggers >= 1);
        assert!(step.load_factor > 0.0 && step.load_factor <= 1.0 + 1e-12);
        assert!(step.max_damage.is_finite());
        assert!(step.max_damage >= 0.0 && step.max_damage <= 1.0 + 1e-12);
        assert!(step.relative_residual.is_finite());
        assert!(step.relative_residual <= 1.0e-8 + 1e-12);
        assert!(step.displacement_increment_norm.is_finite());
        assert!(step.displacement_increment_norm >= 0.0);
        assert!(step.max_displacement_norm.is_finite());
        assert!(step.max_displacement_norm >= 0.0);
    }
    for &damage in &result.nodal_damage {
        assert!(
            damage.is_finite() && (0.0..=1.0).contains(&damage),
            "damage out of bounds: {damage}"
        );
    }
}

#[test]
fn hex8_uniform_tension_matches_at2_analytic_damage_and_degenerated_von_mises() {
    let mesh = structured_hex(2, 2, 2, 2.0, 1.0, 1.0, false);
    let strain = [0.002, -0.0005, -0.0003, 0.0008, -0.0004, 0.0003];
    let material = phase_material(ElasticityKind::ThreeDimensional);
    let expected_damage = analytic_uniform_damage(&material, &strain);
    assert!(expected_damage > 1.0e-4 && expected_damage < 1.0);

    let mut cfg = phase_field_cfg(
        ElasticityKind::ThreeDimensional,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = uniform_strain_dirichlet_3d(&mesh, 2.0, 1.0, 1.0, strain);

    let result =
        PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("Hex8 phase-field solve failed");
    assert_phase_field_result_shape(&result, &mesh);

    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }

    for (node, p) in mesh.nodes.iter().enumerate() {
        let u = affine_displacement_3d(strain, p);
        for (comp, &value) in u.iter().enumerate() {
            assert_relative_eq!(
                result.u_full[3 * node + comp],
                value,
                max_relative = 1e-8,
                epsilon = 1e-12
            );
        }
        assert_relative_eq!(
            result.nodal_damage[node],
            expected_damage,
            max_relative = 1e-6,
            epsilon = 1e-8
        );
    }

    let point = material
        .update(&strain, expected_damage, &PhaseFieldState::default())
        .unwrap();
    let expected_vm = von_mises_stress(
        point.stress_3d[0],
        point.stress_3d[1],
        point.stress_3d[2],
        point.stress_3d[3],
        point.stress_3d[4],
        point.stress_3d[5],
    );
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-8);
    }
    assert!(result.report.equilibrium_rel_error <= 1e-8);
    assert!(result.report.relative_residual <= 1e-8);
}

#[test]
fn tet4_uniform_tension_matches_at2_analytic_damage_and_degenerated_von_mises() {
    let mesh = tetrahedral_mesh(2, 2, 2, 2.0, 1.0, 1.0);
    let strain = [0.002, -0.0005, -0.0003, 0.0008, -0.0004, 0.0003];
    let material = phase_material(ElasticityKind::ThreeDimensional);
    let expected_damage = analytic_uniform_damage(&material, &strain);
    assert!(expected_damage > 1.0e-4 && expected_damage < 1.0);

    let mut cfg = phase_field_cfg(
        ElasticityKind::ThreeDimensional,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = uniform_strain_dirichlet_3d(&mesh, 2.0, 1.0, 1.0, strain);

    let result =
        PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("Tet4 phase-field solve failed");
    assert_phase_field_result_shape(&result, &mesh);

    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }

    for (node, p) in mesh.nodes.iter().enumerate() {
        let u = affine_displacement_3d(strain, p);
        for (comp, &value) in u.iter().enumerate() {
            assert_relative_eq!(
                result.u_full[3 * node + comp],
                value,
                max_relative = 1e-8,
                epsilon = 1e-12
            );
        }
        assert_relative_eq!(
            result.nodal_damage[node],
            expected_damage,
            max_relative = 1e-6,
            epsilon = 1e-8
        );
    }

    let point = material
        .update(&strain, expected_damage, &PhaseFieldState::default())
        .unwrap();
    let expected_vm = von_mises_stress(
        point.stress_3d[0],
        point.stress_3d[1],
        point.stress_3d[2],
        point.stress_3d[3],
        point.stress_3d[4],
        point.stress_3d[5],
    );
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-8);
    }
    assert!(result.report.equilibrium_rel_error <= 1e-8);
    assert!(result.report.relative_residual <= 1e-8);
}

#[test]
fn tri3_uniform_compression_drives_only_deviatoric_energy_and_respects_bounds() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, true);
    let strain = [-0.001, -0.0005, 0.0];
    let material = phase_material(ElasticityKind::PlaneStrain);
    let mu = E / (2.0 * (1.0 + NU));
    let trace = strain[0] + strain[1];
    let mean = trace / 3.0;
    let dev = [strain[0] - mean, strain[1] - mean, -mean, 0.5 * strain[2]];
    let dev_norm_sq = dev[0] * dev[0] + dev[1] * dev[1] + dev[2] * dev[2] + 2.0 * dev[3] * dev[3];
    let expected_psi_plus = mu * dev_norm_sq;
    let expected_damage = 2.0 * expected_psi_plus / (2.0 * expected_psi_plus + GC / LENGTH_SCALE);
    let point = material
        .update(&strain, 0.0, &PhaseFieldState::default())
        .unwrap();
    assert_relative_eq!(point.psi_plus, expected_psi_plus, max_relative = 1e-12);
    assert!(point.psi_minus > 0.0);

    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.5,
            max_increment: 0.5,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = uniform_strain_dirichlet_2d(&mesh, 2.0, 1.0, strain);
    let result =
        PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("Tri3 compression solve failed");
    assert_phase_field_result_shape(&result, &mesh);
    for &damage in &result.nodal_damage {
        assert_relative_eq!(damage, expected_damage, max_relative = 1e-6, epsilon = 1e-8);
    }
    let point_damaged = material
        .update(&strain, expected_damage, &PhaseFieldState::default())
        .unwrap();
    let expected_vm = von_mises_stress(
        point_damaged.stress_3d[0],
        point_damaged.stress_3d[1],
        point_damaged.stress_3d[2],
        point_damaged.stress_3d[3],
        point_damaged.stress_3d[4],
        point_damaged.stress_3d[5],
    );
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-8);
    }
}

#[test]
fn three_dimensional_uniform_compression_respects_volumetric_deviatoric_split() {
    let cases = [
        ("Tet4", tetrahedral_mesh(2, 2, 2, 2.0, 1.0, 1.0)),
        ("Hex8", structured_hex(2, 2, 2, 2.0, 1.0, 1.0, false)),
    ];
    let strain = [-0.001, -0.0005, -0.0003, 0.0, 0.0, 0.0];
    let material = phase_material(ElasticityKind::ThreeDimensional);
    let mu = E / (2.0 * (1.0 + NU));
    let kappa = E / (3.0 * (1.0 - 2.0 * NU));
    let trace = strain[0] + strain[1] + strain[2];
    let mean = trace / 3.0;
    let dev = [strain[0] - mean, strain[1] - mean, strain[2] - mean];
    let dev_norm_sq = dev[0] * dev[0] + dev[1] * dev[1] + dev[2] * dev[2];
    let expected_psi_plus = mu * dev_norm_sq;
    let expected_psi_minus = 0.5 * kappa * trace * trace;
    let expected_damage = 2.0 * expected_psi_plus / (2.0 * expected_psi_plus + GC / LENGTH_SCALE);

    let point = material
        .update(&strain, 0.0, &PhaseFieldState::default())
        .unwrap();
    assert_relative_eq!(point.psi_plus, expected_psi_plus, max_relative = 1e-12);
    assert_relative_eq!(point.psi_minus, expected_psi_minus, max_relative = 1e-12);
    assert!(point.psi_minus > 0.0);

    for (name, mesh) in cases {
        let mut cfg = phase_field_cfg(
            ElasticityKind::ThreeDimensional,
            fracture_config(GC, LENGTH_SCALE, None),
            NonlinearConfig {
                initial_increment: 0.5,
                max_increment: 0.5,
                ..NonlinearConfig::default()
            },
        );
        cfg.dirichlet = uniform_strain_dirichlet_3d(&mesh, 2.0, 1.0, 1.0, strain);
        let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg)
            .unwrap_or_else(|err| panic!("{name} compression solve failed: {err}"));
        assert_phase_field_result_shape(&result, &mesh);
        for &damage in &result.nodal_damage {
            assert_relative_eq!(damage, expected_damage, max_relative = 1e-6, epsilon = 1e-8);
        }
        let point_damaged = material
            .update(&strain, expected_damage, &PhaseFieldState::default())
            .unwrap();
        let expected_vm = von_mises_stress(
            point_damaged.stress_3d[0],
            point_damaged.stress_3d[1],
            point_damaged.stress_3d[2],
            point_damaged.stress_3d[3],
            point_damaged.stress_3d[4],
            point_damaged.stress_3d[5],
        );
        for &vm in &result.nodal_von_mises {
            assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-12);
        }
    }
}

#[test]
fn rigid_body_translation_produces_zero_strain_damage_and_reactions_for_all_elements() {
    let translation = [0.013, -0.021, 0.017];
    let cases = [
        (
            "Tri3",
            structured_quad(2, 2, 1.0, 1.0, true),
            ElasticityKind::PlaneStrain,
            [0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        ),
        (
            "Tet4",
            tetrahedral_mesh(2, 2, 2, 1.0, 1.0, 1.0),
            ElasticityKind::ThreeDimensional,
            [0.0, 1.0, 0.0, 1.0, 0.0, 1.0],
        ),
        (
            "Hex8",
            structured_hex(2, 2, 2, 1.0, 1.0, 1.0, false),
            ElasticityKind::ThreeDimensional,
            [0.0, 1.0, 0.0, 1.0, 0.0, 1.0],
        ),
    ];

    for (name, mesh, kind, bounds) in cases {
        let dim = mesh.dim;
        let lx = bounds[1];
        let ly = bounds[3];
        let lz = if dim == 3 { bounds[5] } else { 0.0 };
        let mut cfg = phase_field_cfg(
            kind,
            fracture_config(GC, LENGTH_SCALE, None),
            NonlinearConfig {
                initial_increment: 0.5,
                max_increment: 0.5,
                ..NonlinearConfig::default()
            },
        );
        for (node, p) in mesh.nodes.iter().enumerate() {
            let on_boundary = if dim == 2 {
                on_boundary_2d(p, lx, ly)
            } else {
                on_boundary_3d(p, lx, ly, lz)
            };
            if !on_boundary {
                continue;
            }
            for (comp, &value) in translation.iter().enumerate().take(dim) {
                cfg.dirichlet.push(DirichletSpec {
                    group: None,
                    node: Some(node),
                    components: vec![comp],
                    value: Some(value),
                });
            }
        }

        let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg)
            .unwrap_or_else(|err| panic!("{name} rigid translation solve failed: {err}"));
        assert_phase_field_result_shape(&result, &mesh);
        for node in 0..mesh.nodes.len() {
            for (comp, &value) in translation.iter().enumerate().take(dim) {
                assert_abs_diff_eq!(result.u_full[dim * node + comp], value, epsilon = 1e-12);
            }
            assert_abs_diff_eq!(result.nodal_damage[node], 0.0, epsilon = 1e-14);
            assert_abs_diff_eq!(result.nodal_von_mises[node], 0.0, epsilon = 1e-6);
        }
        for &reaction in &result.reaction_forces {
            assert_abs_diff_eq!(reaction, 0.0, epsilon = 1e-6);
        }
        for &value in &result.report.reaction_sum {
            assert_abs_diff_eq!(value, 0.0, epsilon = 1e-6);
        }
        assert!(result.report.equilibrium_rel_error <= 1e-8);
    }
}

#[test]
fn uniaxial_traction_equilibrium_and_reactions_for_tri3_tet4_hex8() {
    let traction = 10.0;
    let expected_y = 1.0;
    let expected_z = 1.0;
    let cases = [
        (
            "Tri3",
            structured_quad(2, 1, 2.0, 1.0, true),
            ElasticityKind::PlaneStrain,
        ),
        (
            "Tet4",
            tetrahedral_mesh(2, 1, 1, 2.0, 1.0, 1.0),
            ElasticityKind::ThreeDimensional,
        ),
        (
            "Hex8",
            structured_hex(2, 1, 1, 2.0, 1.0, 1.0, false),
            ElasticityKind::ThreeDimensional,
        ),
    ];

    for (name, mesh, kind) in cases {
        let dim = mesh.dim;
        let mut cfg = phase_field_cfg(
            kind,
            fracture_config(GC, LENGTH_SCALE, None),
            NonlinearConfig {
                initial_increment: 0.5,
                max_increment: 0.5,
                max_iterations: 100,
                ..NonlinearConfig::default()
            },
        );
        let _origin = node_index_at(&mesh, [0.0, 0.0, 0.0]);
        cfg.dirichlet = vec![DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: (0..dim).collect(),
            value: None,
        }];
        cfg.surface_tractions = vec![SurfaceTractionSpec {
            group: "right".into(),
            traction: [traction, 0.0, 0.0],
        }];

        let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg)
            .unwrap_or_else(|err| panic!("{name} uniaxial solve failed: {err}"));
        assert_phase_field_result_shape(&result, &mesh);
        let applied = traction * expected_y * if dim == 3 { expected_z } else { 1.0 };
        let scale = applied.max(1.0);
        assert_relative_eq!(
            result.report.reaction_sum[0],
            -applied,
            max_relative = 1e-6,
            epsilon = 1e-6 * scale
        );
        for &value in &result.report.reaction_sum[1..] {
            assert_abs_diff_eq!(value, 0.0, epsilon = 1e-6 * scale);
        }
        assert!(result.report.equilibrium_rel_error <= 1e-8);
        assert!(result.report.relative_residual <= 1e-8);

        let mut fixed_reaction_sum = [0.0_f64; 3];
        for (node, p) in mesh.nodes.iter().enumerate() {
            let is_left = p[0].abs() < 1e-12;
            for (comp, slot) in fixed_reaction_sum.iter_mut().enumerate().take(dim) {
                let reaction = result.reaction_forces[node * dim + comp];
                if is_left {
                    *slot += reaction;
                } else {
                    assert_abs_diff_eq!(reaction, 0.0, epsilon = 1e-6 * scale);
                }
            }
        }
        assert_relative_eq!(
            fixed_reaction_sum[0],
            -applied,
            max_relative = 1e-6,
            epsilon = 1e-6 * scale
        );
        for &value in &fixed_reaction_sum[1..] {
            assert_abs_diff_eq!(value, 0.0, epsilon = 1e-6 * scale);
        }
    }
}

#[test]
fn tri3_patch_solution_matches_linear_elasticity_for_negligible_damage() {
    let mesh = structured_quad(3, 2, 2.0, 1.0, true);
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(1.0e12, 1.0, None),
        NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![0],
            value: Some(0.0),
        },
        DirichletSpec {
            group: Some("right".into()),
            node: None,
            components: vec![0],
            value: Some(0.002),
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![1],
            value: Some(0.0),
        },
    ];
    cfg.surface_tractions = vec![SurfaceTractionSpec {
        group: "right".into(),
        traction: [0.0, 100.0, 0.0],
    }];
    cfg.nodal_forces = vec![NodalForceSpec {
        node: mesh.nodes.len() - 1,
        force: [0.0, -5.0, 0.0],
    }];
    cfg.body_force = [0.0, -2.0, 0.0];

    assert_phase_field_matches_linear(&mesh, &cfg, "Tri3");
}

#[test]
fn three_dimensional_patch_solution_matches_linear_elasticity_for_negligible_damage() {
    let cases = [
        ("Tet4", tetrahedral_mesh(2, 1, 1, 2.0, 1.0, 1.0)),
        ("Hex8", structured_hex(2, 1, 1, 2.0, 1.0, 1.0, false)),
    ];
    for (label, mesh) in cases {
        let mut cfg = phase_field_cfg(
            ElasticityKind::ThreeDimensional,
            fracture_config(1.0e12, 1.0, None),
            NonlinearConfig {
                initial_increment: 0.25,
                ..NonlinearConfig::default()
            },
        );
        cfg.dirichlet = vec![
            DirichletSpec {
                group: Some("left".into()),
                node: None,
                components: vec![0, 1, 2],
                value: Some(0.0),
            },
            DirichletSpec {
                group: Some("right".into()),
                node: None,
                components: vec![0],
                value: Some(0.002),
            },
        ];
        cfg.surface_tractions = vec![SurfaceTractionSpec {
            group: "right".into(),
            traction: [0.0, 100.0, 0.0],
        }];
        cfg.nodal_forces = vec![NodalForceSpec {
            node: mesh.nodes.len() - 1,
            force: [0.0, -5.0, 0.0],
        }];
        cfg.body_force = [0.0, -2.0, 0.0];

        assert_phase_field_matches_linear(&mesh, &cfg, label);
    }
}

#[test]
fn initial_crack_group_fixes_damage_and_is_excluded_from_phase_free_dofs_for_all_elements() {
    let cases = [
        (
            "Tri3",
            structured_quad(2, 2, 1.0, 1.0, true),
            ElasticityKind::PlaneStrain,
            vec![
                DirichletSpec {
                    group: Some("left".into()),
                    node: None,
                    components: vec![0],
                    value: Some(0.0),
                },
                DirichletSpec {
                    group: None,
                    node: Some(0),
                    components: vec![1],
                    value: Some(0.0),
                },
            ],
            4usize,
        ),
        (
            "Tet4",
            tetrahedral_mesh(2, 1, 1, 1.0, 1.0, 1.0),
            ElasticityKind::ThreeDimensional,
            vec![DirichletSpec {
                group: Some("left".into()),
                node: None,
                components: vec![0, 1, 2],
                value: Some(0.0),
            }],
            12usize,
        ),
        (
            "Hex8",
            structured_hex(2, 1, 1, 1.0, 1.0, 1.0, false),
            ElasticityKind::ThreeDimensional,
            vec![DirichletSpec {
                group: Some("left".into()),
                node: None,
                components: vec![0, 1, 2],
                value: Some(0.0),
            }],
            12usize,
        ),
    ];

    for (label, mesh, kind, dirichlet, n_dirichlet) in cases {
        let mut cfg = phase_field_cfg(
            kind,
            fracture_config(GC, LENGTH_SCALE, Some("left")),
            NonlinearConfig {
                initial_increment: 0.5,
                max_increment: 0.5,
                max_iterations: 100,
                ..NonlinearConfig::default()
            },
        );
        cfg.dirichlet = dirichlet;

        let result = PhaseFieldStaticAnalysis::solve(&mesh, &cfg)
            .unwrap_or_else(|err| panic!("{label} initial crack solve failed: {err}"));
        assert_phase_field_result_shape(&result, &mesh);
        assert_eq!(
            result.report.n_free_dof,
            mesh.nodes.len() * mesh.dim - n_dirichlet
        );
        let mut free_damage = Vec::new();
        for (node, p) in mesh.nodes.iter().enumerate() {
            if p[0].abs() < 1e-12 {
                assert_abs_diff_eq!(result.nodal_damage[node], 1.0, epsilon = 1e-15);
            } else {
                assert!(
                    result.nodal_damage[node] < 1.0,
                    "{label}: free node {node} damage {} must stay below 1",
                    result.nodal_damage[node]
                );
                free_damage.push(result.nodal_damage[node]);
            }
        }
        assert!(
            free_damage.iter().any(|&d| d > 0.0),
            "{label}: fixed crack damage must diffuse into neighbouring free phase-field DOFs"
        );

        let mut loaded = cfg.clone();
        loaded.surface_tractions = vec![SurfaceTractionSpec {
            group: "right".into(),
            traction: [10.0, 0.0, 0.0],
        }];
        let loaded_result = PhaseFieldStaticAnalysis::solve(&mesh, &loaded)
            .unwrap_or_else(|err| panic!("{label} loaded crack solve failed: {err}"));
        assert_phase_field_result_shape(&loaded_result, &mesh);
        assert_abs_diff_eq!(
            loaded_result.load_steps.last().unwrap().load_factor,
            1.0,
            epsilon = 1e-12
        );
        for (node, p) in mesh.nodes.iter().enumerate() {
            if p[0].abs() < 1e-12 {
                assert_abs_diff_eq!(loaded_result.nodal_damage[node], 1.0, epsilon = 1e-15);
            }
        }
    }
}

#[test]
fn integration_point_phase_field_terms_cover_all_elements() {
    let cases = [
        (
            "Tri3",
            CellType::Tri3,
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            ElasticityKind::PlaneStrain,
        ),
        (
            "Quad4",
            CellType::Quad4,
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            ElasticityKind::PlaneStrain,
        ),
        (
            "Tet4",
            CellType::Tet4,
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            ElasticityKind::ThreeDimensional,
        ),
        (
            "Hex8",
            CellType::Hex8,
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
                [0.0, 1.0, 1.0],
            ],
            ElasticityKind::ThreeDimensional,
        ),
    ];
    let mu = E / (2.0 * (1.0 + NU));
    let kappa = E / (3.0 * (1.0 - 2.0 * NU));
    let damage_field = |p: &[f64; 3]| 0.2 + 0.1 * p[0] + 0.05 * p[1] + 0.025 * p[2];

    for (label, cell_type, coords, kind) in cases {
        let dim = if kind == ElasticityKind::PlaneStrain {
            2
        } else {
            3
        };
        let elem = element_for_cell(cell_type).unwrap();
        let linear = LinearElastic::new(E, NU, kind).unwrap();
        let resp = elem.compute(&coords, &linear).unwrap();
        assert_eq!(elem.dim(), dim);
        assert_eq!(elem.n_nodes(), coords.len());
        let material = phase_material(kind);
        let strain_dim = material.strain_dim();
        assert_eq!(strain_dim, if dim == 2 { 3 } else { 6 });

        let expected_measure = match cell_type {
            CellType::Tri3 => 0.5,
            CellType::Quad4 | CellType::Hex8 => 1.0,
            CellType::Tet4 => 1.0 / 6.0,
            _ => unreachable!(),
        };
        let measure: f64 = resp.gauss.iter().map(|gp| gp.weight * gp.det_j).sum();
        assert_relative_eq!(measure, expected_measure, epsilon = 1e-13);

        let strain_full = [0.002, -0.0005, -0.0003, 0.0008, -0.0004, 0.0003];
        let strain_2d = [strain_full[0], strain_full[1], strain_full[3]];
        let strain_target: Vec<f64> = if dim == 2 {
            strain_2d.to_vec()
        } else {
            strain_full.to_vec()
        };
        let mut u_e = Vec::with_capacity(coords.len() * dim);
        for p in &coords {
            if dim == 2 {
                let u = affine_displacement_2d(strain_2d, p);
                u_e.extend_from_slice(&u);
            } else {
                let u = affine_displacement_3d(strain_full, p);
                u_e.extend_from_slice(&u);
            }
        }
        let u_vec = DVector::from_column_slice(&u_e);
        let d_nodes: Vec<f64> = coords.iter().map(damage_field).collect();

        let damage_at = |natural: &[f64]| -> (f64, [f64; 3]) {
            let shape = elem.shape_at(natural);
            let d: f64 = shape.iter().zip(&d_nodes).map(|(n, d)| n * d).sum();
            let b = elem.strain_disp_at(natural, &coords).unwrap();
            let mut grad = [0.0_f64; 3];
            for a in 0..coords.len() {
                for axis in 0..dim {
                    grad[axis] += d_nodes[a] * b[(axis, dim * a + axis)];
                }
            }
            (d, grad)
        };

        let mut actual_gamma_integral = 0.0_f64;
        for gp in &resp.gauss {
            let (d_other, grad_other) = damage_at(&gp.local_coords);
            let grad_sq = grad_other.iter().map(|g| g * g).sum::<f64>();
            let gamma = 0.5 * d_other * d_other / LENGTH_SCALE + 0.5 * LENGTH_SCALE * grad_sq;
            actual_gamma_integral += gamma * gp.weight * gp.det_j;
        }
        let expected_d2_integral = match cell_type {
            CellType::Tri3 | CellType::Tet4 => {
                let n = dim as f64;
                let sum_d: f64 = d_nodes.iter().sum();
                let sum_d2: f64 = d_nodes.iter().map(|d| d * d).sum();
                measure / ((n + 1.0) * (n + 2.0)) * (sum_d2 + sum_d * sum_d)
            }
            CellType::Quad4 | CellType::Hex8 => {
                let centroid_d =
                    0.2 + 0.1 * 0.5 + 0.05 * 0.5 + if dim == 3 { 0.025 * 0.5 } else { 0.0 };
                let variance = (0.1_f64.powi(2)
                    + 0.05_f64.powi(2)
                    + if dim == 3 { 0.025_f64.powi(2) } else { 0.0 })
                    / 12.0;
                measure * (centroid_d * centroid_d + variance)
            }
            _ => unreachable!(),
        };
        let expected_grad = if dim == 2 {
            [0.1, 0.05, 0.0]
        } else {
            [0.1, 0.05, 0.025]
        };
        let grad_norm_sq = expected_grad.iter().map(|g| g * g).sum::<f64>();
        let expected_gamma_integral =
            0.5 / LENGTH_SCALE * expected_d2_integral + 0.5 * LENGTH_SCALE * grad_norm_sq * measure;
        assert_relative_eq!(
            actual_gamma_integral,
            expected_gamma_integral,
            max_relative = 1e-12,
            epsilon = 1e-15
        );

        for gp in &resp.gauss {
            assert!(gp.det_j > 0.0, "{label}: non-positive det_j {}", gp.det_j);
            let b = elem.strain_disp_at(&gp.local_coords, &coords).unwrap();
            assert_eq!(b.nrows(), strain_dim);
            assert_eq!(b.ncols(), dim * coords.len());
            let strain_vec = b * &u_vec;
            for i in 0..strain_dim {
                assert_relative_eq!(
                    strain_vec[i],
                    strain_target[i],
                    max_relative = 1e-12,
                    epsilon = 1e-14
                );
            }

            let (_d_gp, grad_d) = damage_at(&gp.local_coords);
            for axis in 0..3 {
                assert_abs_diff_eq!(grad_d[axis], expected_grad[axis], epsilon = 1e-12);
            }
            let shape = elem.shape_at(&gp.local_coords);
            let x_gp: [f64; 3] = [
                shape.iter().zip(&coords).map(|(n, p)| n * p[0]).sum(),
                shape.iter().zip(&coords).map(|(n, p)| n * p[1]).sum(),
                shape.iter().zip(&coords).map(|(n, p)| n * p[2]).sum(),
            ];
            let d_gp: f64 = shape.iter().zip(&d_nodes).map(|(n, d)| n * d).sum();
            assert_relative_eq!(
                d_gp,
                damage_field(&x_gp),
                max_relative = 1e-12,
                epsilon = 1e-14
            );

            let state = PhaseFieldState::default();
            let point = material.update(&strain_target, d_gp, &state).unwrap();
            let mut total = [0.0_f64; 6];
            if dim == 2 {
                total[0] = strain_target[0];
                total[1] = strain_target[1];
                total[3] = strain_target[2];
            } else {
                total.copy_from_slice(&strain_target);
            }
            let trace = total[0] + total[1] + total[2];
            let mean = trace / 3.0;
            let dev_normal = [total[0] - mean, total[1] - mean, total[2] - mean];
            let shear_tensor = [0.5 * total[3], 0.5 * total[4], 0.5 * total[5]];
            let dev_norm_sq = dev_normal[0] * dev_normal[0]
                + dev_normal[1] * dev_normal[1]
                + dev_normal[2] * dev_normal[2]
                + 2.0
                    * (shear_tensor[0] * shear_tensor[0]
                        + shear_tensor[1] * shear_tensor[1]
                        + shear_tensor[2] * shear_tensor[2]);
            let expected_psi_plus = 0.5 * kappa * trace.max(0.0).powi(2) + mu * dev_norm_sq;
            let expected_psi_minus = 0.5 * kappa * trace.min(0.0).powi(2);
            assert_relative_eq!(
                point.psi_plus,
                expected_psi_plus,
                max_relative = 1e-11,
                epsilon = 1e-12
            );
            assert_relative_eq!(
                point.psi_minus,
                expected_psi_minus,
                max_relative = 1e-11,
                epsilon = 1e-12
            );
            let g = material.degradation(d_gp);
            assert_relative_eq!(point.degradation, g, max_relative = 1e-12);
            let expected_sigma_vol = kappa * (g * trace.max(0.0) + trace.min(0.0));
            let expected_sigma_dev_factor = 2.0 * g * mu;
            let mut expected_stress_3d = [0.0_f64; 6];
            for i in 0..3 {
                expected_stress_3d[i] =
                    expected_sigma_vol + expected_sigma_dev_factor * dev_normal[i];
            }
            for i in 3..6 {
                expected_stress_3d[i] = g * mu * total[i];
            }
            for (i, &expected) in expected_stress_3d.iter().enumerate() {
                assert_relative_eq!(
                    point.stress_3d[i],
                    expected,
                    max_relative = 1e-11,
                    epsilon = 1e-12
                );
            }

            let tangent = material.tangent(&strain_target, d_gp).unwrap();
            assert_eq!(tangent.nrows(), strain_dim);
            assert_eq!(tangent.ncols(), strain_dim);
            for i in 0..strain_dim {
                for j in 0..strain_dim {
                    assert_abs_diff_eq!(tangent[(i, j)], tangent[(j, i)], epsilon = 1e-10);
                }
            }
            let eig = tangent.clone().symmetric_eigen();
            assert!(
                eig.eigenvalues.iter().all(|&value| value > 0.0),
                "{label}: degraded tangent not SPD at Gauss point: {:?}",
                eig.eigenvalues
            );
            let tangent_strain = tangent.clone() * DVector::from_column_slice(&strain_target);
            for i in 0..strain_dim {
                assert_relative_eq!(
                    tangent_strain[i],
                    point.stress[i],
                    max_relative = 1e-10,
                    epsilon = 1e-12
                );
            }
            let delta = 1.0e-6;
            for j in 0..strain_dim {
                let mut plus = strain_target.clone();
                let mut minus = strain_target.clone();
                plus[j] += delta;
                minus[j] -= delta;
                let s_plus = material.update(&plus, d_gp, &state).unwrap().stress;
                let s_minus = material.update(&minus, d_gp, &state).unwrap().stress;
                for i in 0..strain_dim {
                    let fd = (s_plus[i] - s_minus[i]) / (2.0 * delta);
                    assert_relative_eq!(fd, tangent[(i, j)], max_relative = 1e-5, epsilon = 1e-3);
                }
            }

            let unloaded = material
                .update(&vec![0.0_f64; strain_dim], d_gp, &point.state)
                .unwrap();
            assert_relative_eq!(
                unloaded.state.history,
                point.state.history,
                max_relative = 1e-12,
                epsilon = 1e-14
            );
        }
    }
}

#[test]
fn tri3_uniform_tension_matches_at2_analytic_damage_and_degenerated_von_mises() {
    let mesh = structured_quad(2, 2, 2.0, 1.0, true);
    let strain = [0.002, -0.0005, 0.001];
    let material = phase_material(ElasticityKind::PlaneStrain);
    let expected_damage = analytic_uniform_damage(&material, &strain);
    assert!(expected_damage > 1.0e-4 && expected_damage < 1.0);

    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        fracture_config(GC, LENGTH_SCALE, None),
        NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = uniform_strain_dirichlet_2d(&mesh, 2.0, 1.0, strain);

    let result =
        PhaseFieldStaticAnalysis::solve(&mesh, &cfg).expect("Tri3 phase-field solve failed");
    assert_phase_field_result_shape(&result, &mesh);

    let factors: Vec<f64> = result.load_steps.iter().map(|s| s.load_factor).collect();
    for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }

    for (node, p) in mesh.nodes.iter().enumerate() {
        let u = affine_displacement_2d(strain, p);
        assert_relative_eq!(
            result.u_full[2 * node],
            u[0],
            max_relative = 1e-8,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            result.u_full[2 * node + 1],
            u[1],
            max_relative = 1e-8,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            result.nodal_damage[node],
            expected_damage,
            max_relative = 1e-6,
            epsilon = 1e-8
        );
    }

    let point = material
        .update(&strain, expected_damage, &PhaseFieldState::default())
        .unwrap();
    let expected_vm = von_mises_stress(
        point.stress_3d[0],
        point.stress_3d[1],
        point.stress_3d[2],
        point.stress_3d[3],
        point.stress_3d[4],
        point.stress_3d[5],
    );
    for &vm in &result.nodal_von_mises {
        assert_relative_eq!(vm, expected_vm, max_relative = 1e-6, epsilon = 1e-8);
    }
    assert!(result.report.equilibrium_rel_error <= 1e-8);
    assert!(result.report.relative_residual <= 1e-8);
}

#[test]
fn adaptive_cutback_restores_state_and_matches_reference_for_all_elements() {
    let cases = [
        (
            "Tri3",
            structured_quad(4, 4, 1.0, 1.0, true),
            ElasticityKind::PlaneStrain,
            vec![0.25, 0.5, 0.75, 1.0],
            0.25,
            2usize,
        ),
        (
            "Tet4",
            tetrahedral_mesh(2, 2, 2, 1.0, 1.0, 1.0),
            ElasticityKind::ThreeDimensional,
            vec![0.5, 1.0],
            0.5,
            1usize,
        ),
        (
            "Hex8",
            structured_hex(2, 2, 2, 1.0, 1.0, 1.0, false),
            ElasticityKind::ThreeDimensional,
            vec![0.25, 0.5, 0.75, 1.0],
            0.25,
            2usize,
        ),
    ];
    let strain_2d = [0.002, -0.0005, 0.0];
    let strain_3d = [0.002, -0.0005, -0.0005, 0.0, 0.0, 0.0];

    for (label, mesh, kind, expected_factors, reference_increment, expected_cutbacks) in cases {
        let dirichlet = if mesh.dim == 2 {
            uniform_strain_dirichlet_2d(&mesh, 1.0, 1.0, strain_2d)
        } else {
            uniform_strain_dirichlet_3d(&mesh, 1.0, 1.0, 1.0, strain_3d)
        };
        let mut adaptive_cfg = phase_field_cfg(
            kind,
            fracture_config(GC, LENGTH_SCALE, Some("left")),
            NonlinearConfig {
                initial_increment: 1.0,
                min_increment: 1.0e-4,
                max_increment: 1.0,
                max_iterations: 3,
                max_steps: 1000,
                ..NonlinearConfig::default()
            },
        );
        adaptive_cfg.dirichlet = dirichlet.clone();
        let mut reference_cfg = phase_field_cfg(
            kind,
            fracture_config(GC, LENGTH_SCALE, Some("left")),
            NonlinearConfig {
                initial_increment: reference_increment,
                min_increment: 1.0e-4,
                max_increment: reference_increment,
                max_iterations: 3,
                max_steps: 1000,
                ..NonlinearConfig::default()
            },
        );
        reference_cfg.dirichlet = dirichlet;

        let adaptive = PhaseFieldStaticAnalysis::solve(&mesh, &adaptive_cfg)
            .unwrap_or_else(|err| panic!("{label} adaptive cutback solve failed: {err}"));
        let reference = PhaseFieldStaticAnalysis::solve(&mesh, &reference_cfg)
            .unwrap_or_else(|err| panic!("{label} reference solve failed: {err}"));
        assert_phase_field_result_shape(&adaptive, &mesh);
        assert_phase_field_result_shape(&reference, &mesh);

        let factors: Vec<f64> = adaptive
            .load_steps
            .iter()
            .map(|step| step.load_factor)
            .collect();
        assert_eq!(
            factors.len(),
            expected_factors.len(),
            "{label}: factors = {factors:?}"
        );
        for (got, want) in factors.iter().zip(&expected_factors) {
            assert_abs_diff_eq!(*got, *want, epsilon = 1e-12);
        }
        assert_eq!(adaptive.n_cutbacks, expected_cutbacks, "{label}");
        assert_eq!(reference.n_cutbacks, 0, "{label}");
        let reference_factors: Vec<f64> = reference
            .load_steps
            .iter()
            .map(|step| step.load_factor)
            .collect();
        for (got, want) in factors.iter().zip(&reference_factors) {
            assert_abs_diff_eq!(*got, *want, epsilon = 1e-12);
        }

        let successful_staggers: usize = adaptive.load_steps.iter().map(|s| s.staggers).sum();
        assert_eq!(
            adaptive.n_staggers,
            successful_staggers + 3 * adaptive.n_cutbacks,
            "{label}"
        );
        let reference_staggers: usize = reference.load_steps.iter().map(|s| s.staggers).sum();
        assert_eq!(reference.n_staggers, reference_staggers, "{label}");

        for (got, want) in adaptive.u_full.iter().zip(&reference.u_full) {
            assert_relative_eq!(got, want, max_relative = 1e-10, epsilon = 1e-12);
        }
        for (got, want) in adaptive.nodal_damage.iter().zip(&reference.nodal_damage) {
            assert_relative_eq!(got, want, max_relative = 1e-10, epsilon = 1e-12);
        }
        for (got, want) in adaptive
            .nodal_von_mises
            .iter()
            .zip(&reference.nodal_von_mises)
        {
            assert_relative_eq!(got, want, max_relative = 1e-8, epsilon = 1e-8);
        }
        for (got, want) in adaptive
            .reaction_forces
            .iter()
            .zip(&reference.reaction_forces)
        {
            assert_relative_eq!(got, want, max_relative = 1e-8, epsilon = 1e-8);
        }

        let max_damage = adaptive
            .nodal_damage
            .iter()
            .copied()
            .fold(0.0_f64, f64::max);
        assert_relative_eq!(
            adaptive.load_steps.last().unwrap().max_damage,
            max_damage,
            max_relative = 1e-10,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            adaptive.cli_report().max_damage,
            max_damage,
            max_relative = 1e-10,
            epsilon = 1e-12
        );
    }
}

#[test]
fn phase_field_rejects_inverted_domain_cells_with_negative_jacobian() {
    let mut tri_mesh = structured_quad(1, 1, 1.0, 1.0, true);
    if let Some(cell) = tri_mesh
        .cells
        .iter_mut()
        .find(|cell| cell.cell_type == CellType::Tri3)
    {
        cell.nodes.swap(1, 2);
    }
    let mut tet_mesh = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, true);
    if let Some(cell) = tet_mesh
        .cells
        .iter_mut()
        .find(|cell| cell.cell_type == CellType::Tet4)
    {
        cell.nodes.swap(1, 2);
    }
    let mut hex_mesh = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
    if let Some(cell) = hex_mesh
        .cells
        .iter_mut()
        .find(|cell| cell.cell_type == CellType::Hex8)
    {
        let old = cell.nodes.clone();
        let order = [0usize, 3, 2, 1, 4, 7, 6, 5];
        cell.nodes = order.iter().map(|&index| old[index]).collect();
    }

    let cases = [
        (
            "Tri3",
            tri_mesh,
            ElasticityKind::PlaneStrain,
            vec![
                DirichletSpec {
                    group: Some("left".into()),
                    node: None,
                    components: vec![0],
                    value: Some(0.0),
                },
                DirichletSpec {
                    group: None,
                    node: Some(0),
                    components: vec![1],
                    value: Some(0.0),
                },
            ],
        ),
        (
            "Tet4",
            tet_mesh,
            ElasticityKind::ThreeDimensional,
            vec![DirichletSpec {
                group: Some("left".into()),
                node: None,
                components: vec![0, 1, 2],
                value: Some(0.0),
            }],
        ),
        (
            "Hex8",
            hex_mesh,
            ElasticityKind::ThreeDimensional,
            vec![DirichletSpec {
                group: Some("left".into()),
                node: None,
                components: vec![0, 1, 2],
                value: Some(0.0),
            }],
        ),
    ];
    for (label, mesh, kind, dirichlet) in cases {
        let mut cfg = phase_field_cfg(
            kind,
            fracture_config(GC, LENGTH_SCALE, None),
            NonlinearConfig::default(),
        );
        cfg.dirichlet = dirichlet;
        assert!(
            matches!(
                PhaseFieldStaticAnalysis::solve(&mesh, &cfg),
                Err(FemError::NegativeJacobian { .. })
            ),
            "{label}: inverted element must fail with NegativeJacobian"
        );
    }
}

#[test]
fn phase_field_cutback_failure_reports_structured_error_for_all_elements() {
    let cases = [
        (
            "Tri3",
            structured_quad(2, 1, 2.0, 1.0, true),
            ElasticityKind::PlaneStrain,
            vec![
                DirichletSpec {
                    group: Some("left".into()),
                    node: None,
                    components: vec![0],
                    value: Some(0.0),
                },
                DirichletSpec {
                    group: None,
                    node: Some(0),
                    components: vec![1],
                    value: Some(0.0),
                },
            ],
        ),
        (
            "Tet4",
            tetrahedral_mesh(2, 1, 1, 2.0, 1.0, 1.0),
            ElasticityKind::ThreeDimensional,
            vec![DirichletSpec {
                group: Some("left".into()),
                node: None,
                components: vec![0, 1, 2],
                value: Some(0.0),
            }],
        ),
        (
            "Hex8",
            structured_hex(2, 1, 1, 2.0, 1.0, 1.0, false),
            ElasticityKind::ThreeDimensional,
            vec![DirichletSpec {
                group: Some("left".into()),
                node: None,
                components: vec![0, 1, 2],
                value: Some(0.0),
            }],
        ),
    ];
    for (label, mesh, kind, dirichlet) in cases {
        let mut cfg = phase_field_cfg(
            kind,
            fracture_config(GC, LENGTH_SCALE, Some("left")),
            NonlinearConfig {
                initial_increment: 0.25,
                min_increment: 0.125,
                max_increment: 0.25,
                max_iterations: 1,
                max_steps: 1000,
                ..NonlinearConfig::default()
            },
        );
        cfg.dirichlet = dirichlet;
        cfg.surface_tractions = vec![SurfaceTractionSpec {
            group: "right".into(),
            traction: [10.0, 0.0, 0.0],
        }];
        match PhaseFieldStaticAnalysis::solve(&mesh, &cfg).unwrap_err() {
            FemError::NonlinearSolveFailed {
                load_factor,
                iterations,
                cutbacks,
                relative_residual,
                reason,
            } => {
                assert_relative_eq!(load_factor, 0.125, epsilon = 1e-12);
                assert_eq!(iterations, 2, "{label}");
                assert_eq!(cutbacks, 2, "{label}");
                assert!(relative_residual.is_finite() && relative_residual >= 0.0);
                assert!(
                    reason.contains("max_iterations") || reason.contains("staggered"),
                    "{label}: {reason}"
                );
                assert!(reason.contains("min_increment"), "{label}: {reason}");
            }
            other => panic!("{label}: expected NonlinearSolveFailed, got {other:?}"),
        }
    }
}
