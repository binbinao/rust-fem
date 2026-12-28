//! Phase 4C comprehensive contact verification suite:
//! - 2D/3D uniform compression contact patches for Tri3/Quad4/Tet4/Hex8
//!   (including mixed 2D master/slave element types) against the analytical
//!   penalty series-spring solution,
//! - open/closed/reopened active-set cycles with zero tensile contact force and
//!   stable reactions,
//! - multiple independent contact pairs,
//! - AABB near-miss exclusion,
//! - J2 plastic/contact coupling and load-state continuity,
//! - symmetric positive semidefinite active-set tangents,
//! - structured failure/cutback diagnostics with untouched output paths.

use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::DMatrix;

use rust_fem::analysis::{NonlinearAnalysisResult, NonlinearStaticAnalysis};
use rust_fem::contact::{ContactMaterial, PenaltyContactModel, evaluate_small_strain_with_contact};
use rust_fem::error::FemError;
use rust_fem::io::{
    CaseConfig, ContactConfig, ContactPairConfig, DirichletSpec, MaterialSpec, NonlinearConfig,
};
use rust_fem::material::{ElasticityKind, LinearElastic, MaterialModel};
use rust_fem::mesh::{Cell, CellType, Mesh, PhysicalGroup};

mod common;

const E: f64 = 1000.0;
const NU: f64 = 0.3;
const PENALTY: f64 = 2000.0;
const J2_YIELD: f64 = 0.5;
const J2_HARDENING: f64 = 10.0;

/// Relative tolerance used for analytical patch displacement/contact fields.
const PATCH_REL_TOL: f64 = 1.0e-6;
/// Absolute tolerance used for zero fields and roundoff equilibrium checks.
const PATCH_ABS_TOL: f64 = 1.0e-9;

struct PatchFixture {
    mesh: Mesh,
    dim: usize,
    vertical_component: usize,
    /// Nodes with vertical displacement prescribed to zero.
    bottom_vertical: Vec<usize>,
    /// Nodes with vertical displacement prescribed to `-compression`.
    top_vertical: Vec<usize>,
    /// Master interface nodes whose vertical displacement is free.
    master_interface: Vec<usize>,
    /// Slave interface nodes whose vertical displacement is free.
    slave_interface: Vec<usize>,
    /// Nodal tributary measure multiplying uniform stress to obtain the nodal
    /// internal force produced by a uniform vertical strain state.
    nodal_area: f64,
}

impl PatchFixture {
    fn n_contact_nodes(&self) -> usize {
        self.slave_interface.len()
    }
}

fn physical_group(dimension: usize, tag: i32, name: &str) -> PhysicalGroup {
    PhysicalGroup {
        dimension,
        tag,
        name: Some(name.into()),
    }
}

/// Two stacked 2D blocks, each one unit high and wide. Each block is either a
/// single Quad4 or two Tri3 cells split along the lower-left to upper-right
/// diagonal. Interface nodes are duplicated between the master lower block and
/// slave upper block.
fn stacked_2d_blocks(lower_tris: bool, upper_tris: bool) -> PatchFixture {
    let nodes = vec![
        [0.0, 0.0, 0.0], // 0
        [1.0, 0.0, 0.0], // 1
        [1.0, 1.0, 0.0], // 2 master top right
        [0.0, 1.0, 0.0], // 3 master top left
        [0.0, 1.0, 0.0], // 4 slave bottom left
        [1.0, 1.0, 0.0], // 5 slave bottom right
        [1.0, 2.0, 0.0], // 6
        [0.0, 2.0, 0.0], // 7
    ];
    let mut cells = Vec::new();
    let mut next_id = 1usize;
    let mut push_2d_block = |node_ids: [usize; 4], split: bool, tag: i32| {
        if split {
            for tri in [
                [node_ids[0], node_ids[1], node_ids[2]],
                [node_ids[0], node_ids[2], node_ids[3]],
            ] {
                cells.push(Cell {
                    id: next_id,
                    cell_type: CellType::Tri3,
                    nodes: tri.to_vec(),
                    physical_tag: Some(tag),
                });
                next_id += 1;
            }
        } else {
            cells.push(Cell {
                id: next_id,
                cell_type: CellType::Quad4,
                nodes: node_ids.to_vec(),
                physical_tag: Some(tag),
            });
            next_id += 1;
        }
    };
    push_2d_block([0, 1, 2, 3], lower_tris, 10);
    push_2d_block([4, 5, 6, 7], upper_tris, 20);
    cells.push(Cell {
        id: next_id,
        cell_type: CellType::Line2,
        nodes: vec![2, 3],
        physical_tag: Some(2),
    });
    next_id += 1;
    cells.push(Cell {
        id: next_id,
        cell_type: CellType::Line2,
        nodes: vec![4, 5],
        physical_tag: Some(1),
    });
    let mesh = Mesh {
        dim: 2,
        nodes,
        cells,
        physical_groups: vec![
            physical_group(1, 1, "slave-bottom"),
            physical_group(1, 2, "master-top"),
            physical_group(2, 10, "master-domain"),
            physical_group(2, 20, "slave-domain"),
        ],
    };
    PatchFixture {
        mesh,
        dim: 2,
        vertical_component: 1,
        bottom_vertical: vec![0, 1],
        top_vertical: vec![6, 7],
        master_interface: vec![2, 3],
        slave_interface: vec![4, 5],
        // 2D unit thickness, two nodes across the unit contact edge.
        nodal_area: 0.5,
    }
}

/// Two stacked 3D Hex8 blocks over `[0,1] x [0,1] x [0,2]` with duplicated
/// interface nodes at `z = 1`.
fn stacked_hex_blocks() -> PatchFixture {
    let mut nodes = Vec::with_capacity(16);
    for &(x, y, z) in &[
        (0.0, 0.0, 0.0),
        (1.0, 0.0, 0.0),
        (1.0, 1.0, 0.0),
        (0.0, 1.0, 0.0),
        (0.0, 0.0, 1.0),
        (1.0, 0.0, 1.0),
        (1.0, 1.0, 1.0),
        (0.0, 1.0, 1.0),
    ] {
        nodes.push([x, y, z]);
    }
    for &(x, y, z) in &[
        (0.0, 0.0, 1.0),
        (1.0, 0.0, 1.0),
        (1.0, 1.0, 1.0),
        (0.0, 1.0, 1.0),
        (0.0, 0.0, 2.0),
        (1.0, 0.0, 2.0),
        (1.0, 1.0, 2.0),
        (0.0, 1.0, 2.0),
    ] {
        nodes.push([x, y, z]);
    }
    let mesh = Mesh {
        dim: 3,
        nodes,
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Hex8,
                nodes: (0..8).collect(),
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Hex8,
                nodes: (8..16).collect(),
                physical_tag: Some(20),
            },
            Cell {
                id: 3,
                cell_type: CellType::Quad4,
                nodes: vec![4, 5, 6, 7],
                physical_tag: Some(2),
            },
            Cell {
                id: 4,
                cell_type: CellType::Quad4,
                nodes: vec![8, 9, 10, 11],
                physical_tag: Some(1),
            },
        ],
        physical_groups: vec![
            physical_group(2, 1, "slave-bottom"),
            physical_group(2, 2, "master-top"),
            physical_group(3, 10, "master-domain"),
            physical_group(3, 20, "slave-domain"),
        ],
    };
    PatchFixture {
        mesh,
        dim: 3,
        vertical_component: 2,
        bottom_vertical: vec![0, 1, 2, 3],
        top_vertical: vec![12, 13, 14, 15],
        master_interface: vec![4, 5, 6, 7],
        slave_interface: vec![8, 9, 10, 11],
        // Unit square face with four nodes.
        nodal_area: 0.25,
    }
}

/// Two mirrored equilateral-base Tet4 blocks sharing the triangular interface
/// plane `z = 1`: the master apex is at the centroid below the interface and
/// the slave apex is the centroid above it. The 3-fold symmetry makes the
/// uniform vertical strain state produce equal nodal internal forces at the
/// three interface vertices.
fn stacked_tet4_bipyramid() -> PatchFixture {
    let h = 3.0_f64.sqrt() / 2.0;
    let centroid_y = 3.0_f64.sqrt() / 6.0;
    let nodes = vec![
        [0.5, centroid_y, 0.0], // 0 master apex below
        [0.0, 0.0, 1.0],        // 1 master A
        [1.0, 0.0, 1.0],        // 2 master B
        [0.5, h, 1.0],          // 3 master C
        [0.5, centroid_y, 2.0], // 4 slave apex above
        [0.0, 0.0, 1.0],        // 5 slave A'
        [0.5, h, 1.0],          // 6 slave C'
        [1.0, 0.0, 1.0],        // 7 slave B'
    ];
    let mesh = Mesh {
        dim: 3,
        nodes,
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Tet4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Tet4,
                nodes: vec![4, 5, 6, 7],
                physical_tag: Some(20),
            },
            // Owner face [1,2,3] has outward normal +z.
            Cell {
                id: 3,
                cell_type: CellType::Tri3,
                nodes: vec![1, 2, 3],
                physical_tag: Some(2),
            },
            // Owner face [5,6,7] has outward normal -z.
            Cell {
                id: 4,
                cell_type: CellType::Tri3,
                nodes: vec![5, 6, 7],
                physical_tag: Some(1),
            },
        ],
        physical_groups: vec![
            physical_group(2, 1, "slave-bottom"),
            physical_group(2, 2, "master-top"),
            physical_group(3, 10, "master-domain"),
            physical_group(3, 20, "slave-domain"),
        ],
    };
    let triangle_area = 3.0_f64.sqrt() / 4.0;
    PatchFixture {
        mesh,
        dim: 3,
        vertical_component: 2,
        bottom_vertical: vec![0],
        top_vertical: vec![4],
        master_interface: vec![1, 2, 3],
        slave_interface: vec![5, 6, 7],
        // For a symmetric apex tet of height 1, f_node = sigma * V / 3
        // = sigma * (A_tri / 3) / 3 = sigma * A_tri / 9.
        nodal_area: triangle_area / 9.0,
    }
}

fn linear_material(kind: ElasticityKind) -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::LinearElastic,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind,
        yield_stress: None,
        hardening_modulus: None,
    }
}

fn j2_material(kind: ElasticityKind) -> MaterialSpec {
    MaterialSpec {
        model: MaterialModel::J2Plasticity,
        youngs_modulus: E,
        poisson_ratio: NU,
        kind,
        yield_stress: Some(J2_YIELD),
        hardening_modulus: Some(J2_HARDENING),
    }
}

fn contact_config(penalty: Option<f64>) -> ContactConfig {
    ContactConfig {
        pairs: vec![ContactPairConfig {
            master: "master-top".into(),
            slave: "slave-bottom".into(),
            penalty_stiffness: penalty,
        }],
    }
}

fn lateral_components(dim: usize, vertical_component: usize) -> Vec<usize> {
    (0..dim)
        .filter(|&component| component != vertical_component)
        .collect()
}

/// Build a proportional prescribed-displacement compression case for `fixture`
/// with all lateral DOFs fixed to zero and vertical displacement `-compression`
/// on the top nodes.
fn patch_config(
    fixture: &PatchFixture,
    material: MaterialSpec,
    compression: f64,
    penalty: Option<f64>,
    nonlinear: Option<NonlinearConfig>,
) -> CaseConfig {
    let mut dirichlet = Vec::new();
    let vertical = fixture.vertical_component;
    for node in 0..fixture.mesh.nodes.len() {
        for component in lateral_components(fixture.dim, vertical) {
            dirichlet.push(DirichletSpec {
                group: None,
                node: Some(node),
                components: vec![component],
                value: Some(0.0),
            });
        }
    }
    for &node in &fixture.bottom_vertical {
        dirichlet.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![vertical],
            value: Some(0.0),
        });
    }
    for &node in &fixture.top_vertical {
        dirichlet.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![vertical],
            value: Some(-compression),
        });
    }
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material,
        dirichlet,
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0; 3],
        output_vtu: None,
        output_json: None,
        nonlinear,
        fracture: None,
        shell: None,
        contact: Some(contact_config(penalty)),
    }
}

fn default_nonlinear() -> Option<NonlinearConfig> {
    Some(NonlinearConfig {
        initial_increment: 0.25,
        ..NonlinearConfig::default()
    })
}

fn linear_modulus(kind: ElasticityKind) -> f64 {
    match kind {
        ElasticityKind::PlaneStress => E / (1.0 - NU * NU),
        ElasticityKind::PlaneStrain | ElasticityKind::ThreeDimensional => {
            E * (1.0 - NU) / ((1.0 + NU) * (1.0 - 2.0 * NU))
        }
        ElasticityKind::Shell => panic!("shell is not a contact material"),
    }
}

struct LinearPatchExpectation {
    pressure: f64,
    penetration: f64,
    master_interface: f64,
    slave_interface: f64,
    top_reaction: f64,
    bottom_reaction: f64,
}

fn linear_patch_expectation(
    fixture: &PatchFixture,
    kind: ElasticityKind,
    compression: f64,
    penalty: f64,
) -> LinearPatchExpectation {
    let modulus = linear_modulus(kind);
    let k_block = modulus * fixture.nodal_area;
    let pressure = penalty * compression / (1.0 + 2.0 * penalty / k_block);
    let penetration = pressure / penalty;
    let block_shortening = pressure / k_block;
    let n_contact = fixture.n_contact_nodes() as f64;
    LinearPatchExpectation {
        pressure,
        penetration,
        master_interface: -block_shortening,
        slave_interface: -compression + block_shortening,
        top_reaction: -n_contact * pressure,
        bottom_reaction: n_contact * pressure,
    }
}

fn sum_vertical_reaction(
    result: &NonlinearAnalysisResult,
    nodes: &[usize],
    dim: usize,
    vertical: usize,
) -> f64 {
    nodes
        .iter()
        .map(|&node| result.reaction_forces[node * dim + vertical])
        .sum()
}

fn assert_close(actual: f64, expected: f64, label: &str) {
    let scale = actual.abs().max(expected.abs());
    let tolerance = PATCH_ABS_TOL.max(PATCH_REL_TOL * scale);
    let difference = (actual - expected).abs();
    assert!(
        difference <= tolerance,
        "{label}: actual {actual:e}, expected {expected:e}, difference {difference:e} > tolerance {tolerance:e}"
    );
}

fn assert_reaction_sum_equilibrium(result: &NonlinearAnalysisResult, dim: usize, scale: f64) {
    for component in 0..dim {
        assert!(
            result.report.reaction_sum[component].abs() <= PATCH_ABS_TOL * scale.max(1.0),
            "reaction sum component {component} = {:e}",
            result.report.reaction_sum[component]
        );
    }
    assert!(
        result.report.equilibrium_rel_error <= 1.0e-7,
        "global equilibrium relative error = {:e}",
        result.report.equilibrium_rel_error
    );
}

fn assert_symmetric_psd(matrix: &DMatrix<f64>, tolerance: f64) {
    let n = matrix.nrows();
    assert_eq!(n, matrix.ncols());
    for i in 0..n {
        for j in 0..n {
            assert_abs_diff_eq!(matrix[(i, j)], matrix[(j, i)], epsilon = tolerance);
        }
    }
    let eigenvalues = matrix.clone().symmetric_eigen().eigenvalues;
    let scale = eigenvalues
        .iter()
        .map(|value| value.abs())
        .fold(0.0_f64, f64::max)
        .max(1.0);
    assert!(
        eigenvalues.iter().all(|&value| value >= -tolerance * scale),
        "expected positive semidefinite tangent, got eigenvalues {eigenvalues:?}"
    );
}

fn assert_symmetric_psd_scaled(matrix: &DMatrix<f64>, relative_tolerance: f64) {
    let scale = matrix
        .iter()
        .map(|value| value.abs())
        .fold(0.0_f64, f64::max)
        .max(1.0);
    assert_symmetric_psd(matrix, relative_tolerance * scale);
}
fn assert_linear_patch_result(
    fixture: &PatchFixture,
    kind: ElasticityKind,
    result: &NonlinearAnalysisResult,
    compression: f64,
    penalty: f64,
) {
    let expected = linear_patch_expectation(fixture, kind, compression, penalty);
    let dim = fixture.dim;
    let vertical = fixture.vertical_component;
    let n_nodes = fixture.mesh.nodes.len();
    let n_contact = fixture.n_contact_nodes();

    let summary = result
        .contact
        .as_ref()
        .expect("contact patch result must include a contact summary");
    assert_eq!(summary.n_contact_pairs, 1);
    assert_eq!(summary.n_active_contacts, n_contact);
    assert_close(
        summary.max_penetration,
        expected.penetration,
        "max_penetration",
    );
    assert_eq!(summary.load_steps.len(), result.load_steps.len());
    assert!(!summary.load_steps.is_empty());
    for step in &summary.load_steps {
        assert_eq!(step.n_active_contacts, n_contact);
        assert!(step.max_penetration > 0.0);
    }
    assert_eq!(result.n_cutbacks, 0);

    // Nodal contact pressure is kn * penetration on every active slave
    // interface node and exactly zero everywhere else.
    let pressure = result
        .nodal_contact_pressure
        .as_ref()
        .expect("contact patch result must include nodal contact pressure");
    assert_eq!(pressure.len(), n_nodes);
    for (node, &value) in pressure.iter().enumerate() {
        if fixture.slave_interface.contains(&node) {
            assert_close(
                value,
                expected.pressure,
                &format!("nodal contact pressure node {node}"),
            );
        } else {
            assert_abs_diff_eq!(value, 0.0, epsilon = 0.0);
        }
    }

    // Full displacement field matches the analytical uniform-strain state.
    for (node, point) in fixture.mesh.nodes.iter().enumerate() {
        let _ = point;
        for component in lateral_components(dim, vertical) {
            assert_abs_diff_eq!(
                result.u_full[node * dim + component],
                0.0,
                epsilon = PATCH_ABS_TOL
            );
        }
        let vertical_disp = result.u_full[node * dim + vertical];
        if fixture.bottom_vertical.contains(&node) {
            assert_abs_diff_eq!(vertical_disp, 0.0, epsilon = PATCH_ABS_TOL);
        } else if fixture.top_vertical.contains(&node) {
            assert_close(
                vertical_disp,
                -compression,
                &format!("top node {node} displacement"),
            );
        } else if fixture.master_interface.contains(&node) {
            assert_close(
                vertical_disp,
                expected.master_interface,
                &format!("master interface node {node} displacement"),
            );
        } else if fixture.slave_interface.contains(&node) {
            assert_close(
                vertical_disp,
                expected.slave_interface,
                &format!("slave interface node {node} displacement"),
            );
        }
    }

    // Penalty relation, fitted block shortening, and global reaction balance.
    assert_close(
        expected.slave_interface - expected.master_interface,
        -expected.penetration,
        "interface gap from displacements",
    );
    let top_reaction = sum_vertical_reaction(result, &fixture.top_vertical, dim, vertical);
    let bottom_reaction = sum_vertical_reaction(result, &fixture.bottom_vertical, dim, vertical);
    assert_close(top_reaction, expected.top_reaction, "top reaction sum");
    assert_close(
        bottom_reaction,
        expected.bottom_reaction,
        "bottom reaction sum",
    );
    assert_relative_eq!(
        top_reaction,
        -bottom_reaction,
        max_relative = PATCH_REL_TOL,
        epsilon = PATCH_ABS_TOL
    );
    let scale = expected.top_reaction.abs().max(1.0);
    for component in 0..dim {
        assert!(
            result.report.reaction_sum[component].abs() <= PATCH_ABS_TOL * scale,
            "reaction sum component {component} = {:e}",
            result.report.reaction_sum[component]
        );
    }
    assert!(
        result.report.equilibrium_rel_error <= 1.0e-7,
        "global equilibrium relative error = {:e}",
        result.report.equilibrium_rel_error
    );
    assert!(result.nodal_equivalent_plastic_strain.is_none());
    assert_eq!(result.nodal_von_mises.len(), n_nodes);
    assert!(result.u_full.iter().all(|value| value.is_finite()));
    assert!(result.reaction_forces.iter().all(|value| value.is_finite()));
}

#[test]
fn uniform_contact_patches_match_analytical_across_elements_and_dimensions() {
    let compression = 0.01_f64;
    let cases: Vec<(&str, PatchFixture, ElasticityKind, Option<f64>)> = vec![
        (
            "2d-Tri3-PlaneStrain",
            stacked_2d_blocks(true, true),
            ElasticityKind::PlaneStrain,
            Some(PENALTY),
        ),
        (
            "2d-Quad4-PlaneStrain",
            stacked_2d_blocks(false, false),
            ElasticityKind::PlaneStrain,
            Some(PENALTY),
        ),
        (
            "2d-Quad4-PlaneStress",
            stacked_2d_blocks(false, false),
            ElasticityKind::PlaneStress,
            Some(PENALTY),
        ),
        (
            "2d-Tri3-master-Quad4-slave",
            stacked_2d_blocks(true, false),
            ElasticityKind::PlaneStrain,
            Some(PENALTY),
        ),
        (
            "2d-Quad4-master-Tri3-slave",
            stacked_2d_blocks(false, true),
            ElasticityKind::PlaneStrain,
            Some(PENALTY),
        ),
        (
            "2d-Quad4-automatic-penalty",
            stacked_2d_blocks(false, false),
            ElasticityKind::PlaneStrain,
            None,
        ),
        (
            "3d-Tet4",
            stacked_tet4_bipyramid(),
            ElasticityKind::ThreeDimensional,
            Some(PENALTY),
        ),
        (
            "3d-Hex8",
            stacked_hex_blocks(),
            ElasticityKind::ThreeDimensional,
            Some(PENALTY),
        ),
    ];

    for (name, fixture, kind, penalty_config) in cases {
        let penalty = penalty_config.unwrap_or_else(|| 10.0 * E / 1.0);
        let cfg = patch_config(
            &fixture,
            linear_material(kind),
            compression,
            penalty_config,
            default_nonlinear(),
        );
        let result = NonlinearStaticAnalysis::solve(&fixture.mesh, &cfg)
            .unwrap_or_else(|err| panic!("{name} contact patch solve failed: {err}"));
        assert_linear_patch_result(&fixture, kind, &result, compression, penalty);
    }
}

#[test]
fn open_closed_reopened_cycle_has_zero_tension_and_stable_reactions() {
    let fixture = stacked_2d_blocks(false, false);
    let compression = 0.01_f64;
    let material = linear_material(ElasticityKind::PlaneStrain);
    let closed_cfg = patch_config(
        &fixture,
        material.clone(),
        compression,
        Some(PENALTY),
        default_nonlinear(),
    );
    let closed = NonlinearStaticAnalysis::solve(&fixture.mesh, &closed_cfg)
        .expect("compressed contact solve failed");
    let expected =
        linear_patch_expectation(&fixture, ElasticityKind::PlaneStrain, compression, PENALTY);
    let closed_summary = closed.contact.as_ref().expect("contact summary");
    assert_eq!(closed_summary.n_active_contacts, 2);
    assert_close(
        closed_summary.max_penetration,
        expected.penetration,
        "closed max penetration",
    );
    let closed_pressures = closed.nodal_contact_pressure.as_ref().unwrap();
    for node in &fixture.slave_interface {
        assert_close(
            closed_pressures[*node],
            expected.pressure,
            &format!("closed pressure node {node}"),
        );
    }

    // Opening with an upward prescribed displacement must deactivate all
    // contact constraints, produce zero pressure/reactions, and leave no
    // residual or tangent contact force.
    let open_cfg = patch_config(
        &fixture,
        material.clone(),
        -compression,
        Some(PENALTY),
        default_nonlinear(),
    );
    let opened = NonlinearStaticAnalysis::solve(&fixture.mesh, &open_cfg)
        .expect("opened contact solve failed");
    let opened_summary = opened.contact.as_ref().expect("open contact summary");
    assert_eq!(opened_summary.n_active_contacts, 0);
    assert_abs_diff_eq!(opened_summary.max_penetration, 0.0, epsilon = 0.0);
    assert_eq!(opened_summary.load_steps.len(), opened.load_steps.len());
    for step in &opened_summary.load_steps {
        assert_eq!(step.n_active_contacts, 0);
        assert_abs_diff_eq!(step.max_penetration, 0.0, epsilon = 0.0);
    }
    let opened_pressures = opened.nodal_contact_pressure.as_ref().unwrap();
    assert!(
        opened_pressures.iter().all(|&value| value == 0.0),
        "opened contact must have zero nodal pressure"
    );
    let reaction_scale = E * compression;
    assert!(
        opened
            .reaction_forces
            .iter()
            .all(|&value| value.abs() <= PATCH_ABS_TOL * reaction_scale),
        "opened contact must produce no reaction force"
    );
    let open_material = ContactMaterial::LinearElastic(
        LinearElastic::new(E, NU, ElasticityKind::PlaneStrain).unwrap(),
    );
    let model = PenaltyContactModel::from_config(
        &fixture.mesh,
        &contact_config(Some(PENALTY)),
        &open_material,
    )
    .unwrap();
    let opened_state = model.evaluate(&opened.u_full).unwrap();
    assert_eq!(opened_state.diagnostics.n_active_contacts, 0);
    assert_eq!(opened_state.diagnostics.n_contact_points, 2);
    assert!(opened_state.residual.iter().all(|&value| value == 0.0));
    assert!(opened_state.tangent.iter().all(|&value| value == 0.0));
    for contact in &opened_state.diagnostics.contacts {
        assert!(!contact.active);
        assert_abs_diff_eq!(contact.pressure, 0.0, epsilon = 0.0);
        assert_eq!(contact.slave_contact_force(), [0.0; 3]);
        assert!(contact.gap > 0.0);
    }

    // Re-closing re-engages the identical deterministic active state with
    // stable reactions and pressures.
    let reclosed = NonlinearStaticAnalysis::solve(&fixture.mesh, &closed_cfg)
        .expect("re-closed contact solve failed");
    assert_eq!(reclosed.contact, closed.contact);
    assert_eq!(reclosed.load_steps, closed.load_steps);
    assert_eq!(reclosed.report.reaction_sum, closed.report.reaction_sum);
    for (a, b) in reclosed.u_full.iter().zip(&closed.u_full) {
        assert_abs_diff_eq!(*a, *b, epsilon = 1.0e-14);
    }
    for (a, b) in reclosed.reaction_forces.iter().zip(&closed.reaction_forces) {
        assert_abs_diff_eq!(*a, *b, epsilon = 1.0e-12);
    }
    let reclosed_pressures = reclosed.nodal_contact_pressure.as_ref().unwrap();
    for (a, b) in reclosed_pressures.iter().zip(closed_pressures) {
        assert_abs_diff_eq!(*a, *b, epsilon = 1.0e-12);
    }
}

fn two_column_mesh() -> Mesh {
    Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0], // 0
            [1.0, 0.0, 0.0], // 1
            [1.0, 1.0, 0.0], // 2 master-left top right
            [0.0, 1.0, 0.0], // 3 master-left top left
            [0.0, 1.0, 0.0], // 4 slave-left bottom left
            [1.0, 1.0, 0.0], // 5 slave-left bottom right
            [1.0, 2.0, 0.0], // 6
            [0.0, 2.0, 0.0], // 7
            [2.0, 0.0, 0.0], // 8
            [3.0, 0.0, 0.0], // 9
            [3.0, 1.0, 0.0], // 10 master-right top right
            [2.0, 1.0, 0.0], // 11 master-right top left
            [2.0, 1.0, 0.0], // 12 slave-right bottom left
            [3.0, 1.0, 0.0], // 13 slave-right bottom right
            [3.0, 2.0, 0.0], // 14
            [2.0, 2.0, 0.0], // 15
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Quad4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Quad4,
                nodes: vec![4, 5, 6, 7],
                physical_tag: Some(20),
            },
            Cell {
                id: 3,
                cell_type: CellType::Quad4,
                nodes: vec![8, 9, 10, 11],
                physical_tag: Some(10),
            },
            Cell {
                id: 4,
                cell_type: CellType::Quad4,
                nodes: vec![12, 13, 14, 15],
                physical_tag: Some(20),
            },
            Cell {
                id: 5,
                cell_type: CellType::Line2,
                nodes: vec![2, 3],
                physical_tag: Some(2),
            },
            Cell {
                id: 6,
                cell_type: CellType::Line2,
                nodes: vec![4, 5],
                physical_tag: Some(1),
            },
            Cell {
                id: 7,
                cell_type: CellType::Line2,
                nodes: vec![10, 11],
                physical_tag: Some(12),
            },
            Cell {
                id: 8,
                cell_type: CellType::Line2,
                nodes: vec![12, 13],
                physical_tag: Some(11),
            },
        ],
        physical_groups: vec![
            physical_group(1, 1, "slave-left"),
            physical_group(1, 2, "master-left"),
            physical_group(1, 11, "slave-right"),
            physical_group(1, 12, "master-right"),
            physical_group(2, 10, "master-domain"),
            physical_group(2, 20, "slave-domain"),
        ],
    }
}

fn two_column_config(
    mesh: &Mesh,
    delta_left: f64,
    delta_right: f64,
    penalty_left: f64,
    penalty_right: f64,
    nonlinear: Option<NonlinearConfig>,
) -> CaseConfig {
    let mut dirichlet = Vec::new();
    for node in 0..mesh.nodes.len() {
        dirichlet.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![0],
            value: Some(0.0),
        });
    }
    for (node, value) in [
        (0usize, 0.0),
        (1, 0.0),
        (6, -delta_left),
        (7, -delta_left),
        (8, 0.0),
        (9, 0.0),
        (14, -delta_right),
        (15, -delta_right),
    ] {
        dirichlet.push(DirichletSpec {
            group: None,
            node: Some(node),
            components: vec![1],
            value: Some(value),
        });
    }
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: linear_material(ElasticityKind::PlaneStrain),
        dirichlet,
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0; 3],
        output_vtu: None,
        output_json: None,
        nonlinear,
        fracture: None,
        shell: None,
        contact: Some(ContactConfig {
            pairs: vec![
                ContactPairConfig {
                    master: "master-left".into(),
                    slave: "slave-left".into(),
                    penalty_stiffness: Some(penalty_left),
                },
                ContactPairConfig {
                    master: "master-right".into(),
                    slave: "slave-right".into(),
                    penalty_stiffness: Some(penalty_right),
                },
            ],
        }),
    }
}

fn two_column_pressure(k_block: f64, penalty: f64, compression: f64) -> (f64, f64) {
    let pressure = penalty * compression / (1.0 + 2.0 * penalty / k_block);
    (pressure, pressure / penalty)
}

#[test]
fn multiple_independent_contact_pairs_accumulate_and_isolate_open_states() {
    let mesh = two_column_mesh();
    let modulus = linear_modulus(ElasticityKind::PlaneStrain);
    let k_block = modulus * 0.5;
    let left_penalty = 1500.0_f64;
    let right_penalty = 4000.0_f64;
    let left_compression = 0.01_f64;
    let right_compression = 0.015_f64;
    let (left_pressure, left_penetration) =
        two_column_pressure(k_block, left_penalty, left_compression);
    let (right_pressure, right_penetration) =
        two_column_pressure(k_block, right_penalty, right_compression);

    let cfg = two_column_config(
        &mesh,
        left_compression,
        right_compression,
        left_penalty,
        right_penalty,
        default_nonlinear(),
    );
    let result =
        NonlinearStaticAnalysis::solve(&mesh, &cfg).expect("two-pair contact solve failed");
    let summary = result.contact.as_ref().expect("contact summary");
    assert_eq!(summary.n_contact_pairs, 2);
    assert_eq!(summary.n_active_contacts, 4);
    assert_close(
        summary.max_penetration,
        left_penetration.max(right_penetration),
        "two-pair max penetration",
    );
    assert_eq!(summary.load_steps.len(), result.load_steps.len());
    for step in &summary.load_steps {
        assert_eq!(step.n_active_contacts, 4);
        assert!(step.max_penetration > 0.0);
    }

    let pressures = result.nodal_contact_pressure.as_ref().unwrap();
    for (node, expected) in [(4usize, left_pressure), (5, left_pressure)] {
        assert_close(
            pressures[node],
            expected,
            &format!("left pair pressure node {node}"),
        );
    }
    for (node, expected) in [(12usize, right_pressure), (13, right_pressure)] {
        assert_close(
            pressures[node],
            expected,
            &format!("right pair pressure node {node}"),
        );
    }
    for node in [0usize, 1, 2, 3, 6, 7, 8, 9, 10, 11, 14, 15] {
        assert_abs_diff_eq!(pressures[node], 0.0, epsilon = 0.0);
    }

    // Each pair's interface displacement is independent and follows the
    // identical series-spring solution for its own penalty and compression.
    for (node, expected) in [
        (2usize, -left_pressure / k_block),
        (3, -left_pressure / k_block),
    ] {
        assert_close(
            result.u_full[2 * node + 1],
            expected,
            &format!("left master node {node}"),
        );
    }
    for (node, expected) in [
        (4usize, -left_compression + left_pressure / k_block),
        (5, -left_compression + left_pressure / k_block),
    ] {
        assert_close(
            result.u_full[2 * node + 1],
            expected,
            &format!("left slave node {node}"),
        );
    }
    for (node, expected) in [
        (10usize, -right_pressure / k_block),
        (11, -right_pressure / k_block),
    ] {
        assert_close(
            result.u_full[2 * node + 1],
            expected,
            &format!("right master node {node}"),
        );
    }
    for (node, expected) in [
        (12usize, -right_compression + right_pressure / k_block),
        (13, -right_compression + right_pressure / k_block),
    ] {
        assert_close(
            result.u_full[2 * node + 1],
            expected,
            &format!("right slave node {node}"),
        );
    }

    let top_reaction = sum_vertical_reaction(&result, &[6, 7, 14, 15], 2, 1);
    let bottom_reaction = sum_vertical_reaction(&result, &[0, 1, 8, 9], 2, 1);
    let expected_total = 2.0 * (left_pressure + right_pressure);
    assert_close(top_reaction, -expected_total, "two-pair top reaction");
    assert_close(bottom_reaction, expected_total, "two-pair bottom reaction");
    assert_reaction_sum_equilibrium(&result, 2, expected_total);

    let contact_material = ContactMaterial::LinearElastic(
        LinearElastic::new(E, NU, ElasticityKind::PlaneStrain).unwrap(),
    );
    let model =
        PenaltyContactModel::from_config(&mesh, cfg.contact.as_ref().unwrap(), &contact_material)
            .unwrap();
    let diagnostics = model.evaluate(&result.u_full).unwrap().diagnostics;
    assert_eq!(diagnostics.n_contact_points, 4);
    assert_eq!(diagnostics.n_active_contacts, 4);
    for contact in &diagnostics.contacts {
        let expected = if contact.pair_index == 0 {
            left_pressure
        } else {
            right_pressure
        };
        assert!(contact.active);
        assert_close(contact.pressure, expected, "per-pair contact pressure");
    }

    // Keeping the left pair compressed while unloading/opening the right pair
    // leaves the right contact completely tensile-free and does not disturb
    // the left pair's analytical state.
    let mixed_cfg = two_column_config(
        &mesh,
        left_compression,
        -left_compression,
        left_penalty,
        right_penalty,
        default_nonlinear(),
    );
    let mixed = NonlinearStaticAnalysis::solve(&mesh, &mixed_cfg)
        .expect("mixed open/closed two-pair solve failed");
    let mixed_summary = mixed.contact.as_ref().expect("mixed contact summary");
    assert_eq!(mixed_summary.n_contact_pairs, 2);
    assert_eq!(mixed_summary.n_active_contacts, 2);
    assert_close(
        mixed_summary.max_penetration,
        left_penetration,
        "mixed max penetration",
    );
    let mixed_pressures = mixed.nodal_contact_pressure.as_ref().unwrap();
    for node in [4usize, 5] {
        assert_close(
            mixed_pressures[node],
            left_pressure,
            &format!("mixed left pressure node {node}"),
        );
    }
    for (node, &value) in mixed_pressures.iter().enumerate() {
        if node != 4 && node != 5 {
            assert_abs_diff_eq!(value, 0.0, epsilon = 0.0);
        }
    }
    for (node, expected) in [
        (4usize, -left_compression + left_pressure / k_block),
        (5, -left_compression + left_pressure / k_block),
    ] {
        assert_close(
            mixed.u_full[2 * node + 1],
            expected,
            &format!("mixed left node {node}"),
        );
    }
    let mixed_diagnostics = model.evaluate(&mixed.u_full).unwrap().diagnostics;
    assert_eq!(mixed_diagnostics.n_active_contacts, 2);
    for contact in &mixed_diagnostics.contacts {
        if contact.pair_index == 0 {
            assert!(contact.active);
            assert_close(
                contact.pressure,
                left_pressure,
                "mixed active left pressure",
            );
        } else {
            assert!(!contact.active);
            assert_abs_diff_eq!(contact.pressure, 0.0, epsilon = 0.0);
            assert_eq!(contact.slave_contact_force(), [0.0; 3]);
        }
    }
    let mixed_top = sum_vertical_reaction(&mixed, &[6, 7, 14, 15], 2, 1);
    let mixed_bottom = sum_vertical_reaction(&mixed, &[0, 1, 8, 9], 2, 1);
    assert_relative_eq!(
        mixed_top,
        -mixed_bottom,
        max_relative = PATCH_REL_TOL,
        epsilon = PATCH_ABS_TOL
    );
    assert_reaction_sum_equilibrium(&mixed, 2, left_pressure * 2.0);
}

fn j2_uniaxial_strain_response(
    strain_compression: f64,
    e: f64,
    nu: f64,
    yield_stress: f64,
    hardening_modulus: f64,
) -> (f64, f64) {
    let mu = e / (2.0 * (1.0 + nu));
    let lambda = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
    let bulk = lambda + 2.0 * mu / 3.0;
    let q_trial = 2.0 * mu * strain_compression;
    if q_trial <= yield_stress {
        ((lambda + 2.0 * mu) * strain_compression, 0.0)
    } else {
        let delta_lambda = (q_trial - yield_stress) / (3.0 * mu + hardening_modulus);
        let ratio = 1.0 - 3.0 * mu * delta_lambda / q_trial;
        let stress = bulk * strain_compression + (4.0 * mu / 3.0) * ratio * strain_compression;
        (stress, delta_lambda)
    }
}

struct J2PatchExpectation {
    pressure: f64,
    penetration: f64,
    master_interface: f64,
    slave_interface: f64,
    equivalent_plastic_strain: f64,
    top_reaction: f64,
    bottom_reaction: f64,
}

fn j2_patch_expectation(
    fixture: &PatchFixture,
    compression: f64,
    reference_gap: f64,
    penalty: f64,
) -> J2PatchExpectation {
    let effective_compression = compression - reference_gap;
    assert!(
        effective_compression > 0.0,
        "fixture must close the reference gap"
    );
    let mut low = 0.0_f64;
    let mut high = effective_compression / 2.0;
    for _ in 0..200 {
        let mid = 0.5 * (low + high);
        let (stress, _) = j2_uniaxial_strain_response(mid, E, NU, J2_YIELD, J2_HARDENING);
        let residual = penalty * (effective_compression - 2.0 * mid) - fixture.nodal_area * stress;
        if residual > 0.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    let shortening = 0.5 * (low + high);
    let (stress, peeq) = j2_uniaxial_strain_response(shortening, E, NU, J2_YIELD, J2_HARDENING);
    let pressure = fixture.nodal_area * stress;
    let penetration = effective_compression - 2.0 * shortening;
    assert_close(
        penalty * penetration,
        pressure,
        "J2 penalty pressure consistency",
    );
    let n_contact = fixture.n_contact_nodes() as f64;
    J2PatchExpectation {
        pressure,
        penetration,
        master_interface: -shortening,
        slave_interface: -compression + shortening,
        equivalent_plastic_strain: peeq,
        top_reaction: -n_contact * pressure,
        bottom_reaction: n_contact * pressure,
    }
}

fn assert_j2_patch_result(
    fixture: &PatchFixture,
    result: &NonlinearAnalysisResult,
    compression: f64,
    expected: &J2PatchExpectation,
) {
    let dim = fixture.dim;
    let vertical = fixture.vertical_component;
    let summary = result.contact.as_ref().expect("J2 contact summary");
    assert_eq!(summary.n_contact_pairs, 1);
    assert_eq!(summary.n_active_contacts, fixture.n_contact_nodes());
    assert_close(
        summary.max_penetration,
        expected.penetration,
        "J2 max penetration",
    );
    assert_eq!(summary.load_steps.len(), result.load_steps.len());
    assert!(!summary.load_steps.is_empty());
    assert_eq!(
        summary.load_steps.last().unwrap().n_active_contacts,
        fixture.n_contact_nodes()
    );
    for step in &summary.load_steps {
        assert!(step.n_active_contacts <= fixture.n_contact_nodes());
        assert!(step.max_penetration >= 0.0 && step.max_penetration.is_finite());
    }
    assert!(expected.equivalent_plastic_strain > 0.0);

    let pressures = result
        .nodal_contact_pressure
        .as_ref()
        .expect("J2 nodal contact pressure");
    for (node, &value) in pressures.iter().enumerate() {
        if fixture.slave_interface.contains(&node) {
            assert_close(
                value,
                expected.pressure,
                &format!("J2 pressure node {node}"),
            );
        } else {
            assert_abs_diff_eq!(value, 0.0, epsilon = 0.0);
        }
    }

    for (node, _) in fixture.mesh.nodes.iter().enumerate() {
        for component in lateral_components(dim, vertical) {
            assert_abs_diff_eq!(
                result.u_full[node * dim + component],
                0.0,
                epsilon = PATCH_ABS_TOL
            );
        }
        let vertical_disp = result.u_full[node * dim + vertical];
        if fixture.bottom_vertical.contains(&node) {
            assert_abs_diff_eq!(vertical_disp, 0.0, epsilon = PATCH_ABS_TOL);
        } else if fixture.top_vertical.contains(&node) {
            assert_close(
                vertical_disp,
                -compression,
                &format!("J2 top node {node} displacement"),
            );
        } else if fixture.master_interface.contains(&node) {
            assert_close(
                vertical_disp,
                expected.master_interface,
                &format!("J2 master interface node {node} displacement"),
            );
        } else if fixture.slave_interface.contains(&node) {
            assert_close(
                vertical_disp,
                expected.slave_interface,
                &format!("J2 slave interface node {node} displacement"),
            );
        }
    }

    let peeq = result
        .nodal_equivalent_plastic_strain
        .as_ref()
        .expect("J2 result must report nodal PEEQ");
    assert_eq!(peeq.len(), fixture.mesh.nodes.len());
    for (node, &value) in peeq.iter().enumerate() {
        assert_close(
            value,
            expected.equivalent_plastic_strain,
            &format!("J2 PEEQ node {node}"),
        );
    }

    let top_reaction = sum_vertical_reaction(result, &fixture.top_vertical, dim, vertical);
    let bottom_reaction = sum_vertical_reaction(result, &fixture.bottom_vertical, dim, vertical);
    assert_close(top_reaction, expected.top_reaction, "J2 top reaction");
    assert_close(
        bottom_reaction,
        expected.bottom_reaction,
        "J2 bottom reaction",
    );
    assert_relative_eq!(
        top_reaction,
        -bottom_reaction,
        max_relative = PATCH_REL_TOL,
        epsilon = PATCH_ABS_TOL
    );
    assert_reaction_sum_equilibrium(result, dim, expected.top_reaction.abs());
}

#[test]
fn j2_contact_patches_match_analytical_coupled_solution_and_state_continuity() {
    let compression = 0.02_f64;
    let cases: Vec<(&str, PatchFixture, ElasticityKind)> = vec![
        (
            "2d-Tri3",
            stacked_2d_blocks(true, true),
            ElasticityKind::PlaneStrain,
        ),
        (
            "2d-Quad4",
            stacked_2d_blocks(false, false),
            ElasticityKind::PlaneStrain,
        ),
        (
            "3d-Tet4",
            stacked_tet4_bipyramid(),
            ElasticityKind::ThreeDimensional,
        ),
        (
            "3d-Hex8",
            stacked_hex_blocks(),
            ElasticityKind::ThreeDimensional,
        ),
    ];
    for (name, fixture, kind) in &cases {
        let cfg = patch_config(
            fixture,
            j2_material(*kind),
            compression,
            Some(PENALTY),
            default_nonlinear(),
        );
        let result = NonlinearStaticAnalysis::solve(&fixture.mesh, &cfg)
            .unwrap_or_else(|err| panic!("{name} J2 contact patch failed: {err}"));
        let expected = j2_patch_expectation(fixture, compression, 0.0, PENALTY);
        assert_j2_patch_result(fixture, &result, compression, &expected);
    }

    // Different load-step discretizations must reach the same committed
    // plastic state and contact equilibrium.
    let fixture = stacked_2d_blocks(false, false);
    let reference_cfg = patch_config(
        &fixture,
        j2_material(ElasticityKind::PlaneStrain),
        compression,
        Some(PENALTY),
        Some(NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        }),
    );
    let fine_cfg = patch_config(
        &fixture,
        j2_material(ElasticityKind::PlaneStrain),
        compression,
        Some(PENALTY),
        Some(NonlinearConfig {
            initial_increment: 0.05,
            ..NonlinearConfig::default()
        }),
    );
    let reference = NonlinearStaticAnalysis::solve(&fixture.mesh, &reference_cfg).unwrap();
    let fine = NonlinearStaticAnalysis::solve(&fixture.mesh, &fine_cfg).unwrap();
    assert!(
        fine.load_steps.len() > reference.load_steps.len(),
        "finer load path should use more accepted load steps"
    );
    let expected = j2_patch_expectation(&fixture, compression, 0.0, PENALTY);
    assert_j2_patch_result(&fixture, &reference, compression, &expected);
    assert_j2_patch_result(&fixture, &fine, compression, &expected);
    for (a, b) in reference.u_full.iter().zip(&fine.u_full) {
        assert_relative_eq!(
            *a,
            *b,
            max_relative = PATCH_REL_TOL,
            epsilon = PATCH_ABS_TOL
        );
    }
    for (a, b) in reference
        .nodal_equivalent_plastic_strain
        .as_ref()
        .unwrap()
        .iter()
        .zip(fine.nodal_equivalent_plastic_strain.as_ref().unwrap())
    {
        assert_relative_eq!(
            *a,
            *b,
            max_relative = PATCH_REL_TOL,
            epsilon = PATCH_ABS_TOL
        );
    }
    for (a, b) in reference
        .nodal_contact_pressure
        .as_ref()
        .unwrap()
        .iter()
        .zip(fine.nodal_contact_pressure.as_ref().unwrap())
    {
        assert_relative_eq!(
            *a,
            *b,
            max_relative = PATCH_REL_TOL,
            epsilon = PATCH_ABS_TOL
        );
    }

    // A reference gap within the broad-phase margin stays open at the start of
    // the path and closes into the same committed analytical state; the extra
    // closure transition must not leak or lose plastic state across steps.
    let reference_gap = 0.0005_f64;
    let mut gapped_fixture = stacked_2d_blocks(false, false);
    for node in 4..8 {
        gapped_fixture.mesh.nodes[node][1] += reference_gap;
    }
    let gapped_cfg = patch_config(
        &gapped_fixture,
        j2_material(ElasticityKind::PlaneStrain),
        compression,
        Some(PENALTY),
        Some(NonlinearConfig {
            initial_increment: 0.01,
            ..NonlinearConfig::default()
        }),
    );
    let gapped = NonlinearStaticAnalysis::solve(&gapped_fixture.mesh, &gapped_cfg)
        .expect("gapped J2 contact solve failed");
    let gapped_steps = &gapped.contact.as_ref().unwrap().load_steps;
    assert!(
        gapped_steps.iter().any(|step| step.n_active_contacts == 0),
        "gapped path must include an open-contact load step before closing"
    );
    assert_eq!(
        gapped_steps.last().unwrap().n_active_contacts,
        2,
        "gapped path must end fully closed"
    );
    let gapped_expected =
        j2_patch_expectation(&gapped_fixture, compression, reference_gap, PENALTY);
    assert_j2_patch_result(&gapped_fixture, &gapped, compression, &gapped_expected);
}

#[test]
fn combined_active_contact_tangent_is_symmetric_psd_across_elements() {
    let compression = 0.01_f64;
    let cases: Vec<(&str, PatchFixture, ElasticityKind)> = vec![
        (
            "2d-Tri3",
            stacked_2d_blocks(true, true),
            ElasticityKind::PlaneStrain,
        ),
        (
            "2d-Quad4",
            stacked_2d_blocks(false, false),
            ElasticityKind::PlaneStrain,
        ),
        (
            "3d-Tet4",
            stacked_tet4_bipyramid(),
            ElasticityKind::ThreeDimensional,
        ),
        (
            "3d-Hex8",
            stacked_hex_blocks(),
            ElasticityKind::ThreeDimensional,
        ),
    ];
    for (name, fixture, kind) in cases {
        let cfg = patch_config(
            &fixture,
            linear_material(kind),
            compression,
            Some(PENALTY),
            default_nonlinear(),
        );
        let result = NonlinearStaticAnalysis::solve(&fixture.mesh, &cfg)
            .unwrap_or_else(|err| panic!("{name} tangent fixture solve failed: {err}"));
        let contact_material =
            ContactMaterial::LinearElastic(LinearElastic::new(E, NU, kind).unwrap());
        let model = PenaltyContactModel::from_config(
            &fixture.mesh,
            &contact_config(Some(PENALTY)),
            &contact_material,
        )
        .unwrap();
        let evaluation = evaluate_small_strain_with_contact(
            &fixture.mesh,
            &contact_material,
            &model,
            &result.u_full,
            &[],
        )
        .unwrap();
        assert_eq!(
            evaluation.contact.diagnostics.n_active_contacts,
            fixture.n_contact_nodes(),
            "{name}: active contact count"
        );
        // Total internal force is self-equilibrated in every component.
        let dim = fixture.dim;
        let n_nodes = fixture.mesh.nodes.len();
        let force_scale = evaluation
            .contact
            .residual
            .iter()
            .map(|value| value.abs())
            .fold(0.0_f64, f64::max)
            .max(1.0);
        for component in 0..dim {
            let sum: f64 = (0..n_nodes)
                .map(|node| evaluation.residual[node * dim + component])
                .sum();
            assert!(
                sum.abs() <= 1.0e-8 * force_scale,
                "{name}: residual component {component} sum {sum:e}"
            );
        }
        assert!(
            evaluation
                .contact
                .tangent
                .iter()
                .any(|value| value.abs() > 1.0e-12),
            "{name}: active contact tangent must be nonzero"
        );
        assert_symmetric_psd_scaled(&evaluation.contact.tangent, 1.0e-9);
        assert_symmetric_psd_scaled(&evaluation.tangent, 1.0e-8);

        // Moving the slave interface away from the master opens every contact
        // and produces an exactly zero contact residual and tangent.
        let mut open_u = result.u_full.clone();
        let vertical = fixture.vertical_component;
        for &node in &fixture.slave_interface {
            open_u[node * dim + vertical] += 0.02;
        }
        let opened = model.evaluate(&open_u).unwrap();
        assert_eq!(opened.diagnostics.n_active_contacts, 0);
        assert!(opened.residual.iter().all(|&value| value == 0.0));
        assert!(opened.tangent.iter().all(|&value| value == 0.0));
    }
}

#[test]
fn aabb_near_miss_excludes_out_of_margin_contact_constraints() {
    let period_2d = 0.01_f64;
    let period_3d = 0.01_f64;
    // Default margin = 1e-3 * characteristic master facet size; all fixture
    // master facets have characteristic size 1.
    let inside_gap = 0.0005_f64;
    let outside_gap = 0.002_f64;

    let material_2d = ContactMaterial::LinearElastic(
        LinearElastic::new(E, NU, ElasticityKind::PlaneStrain).unwrap(),
    );
    for (gap, expected_constraints) in [(inside_gap, 2usize), (outside_gap, 0usize)] {
        let mut fixture = stacked_2d_blocks(false, false);
        for node in 4..8 {
            fixture.mesh.nodes[node][1] += gap;
        }
        let model = PenaltyContactModel::from_config(
            &fixture.mesh,
            &contact_config(Some(PENALTY)),
            &material_2d,
        )
        .unwrap();
        assert_eq!(
            model.constraints().len(),
            expected_constraints,
            "2D gap {gap}"
        );
        let mut u = vec![0.0_f64; fixture.mesh.nodes.len() * 2];
        for node in [4usize, 5] {
            u[node * 2 + 1] = -period_2d;
        }
        let contribution = model.evaluate(&u).unwrap();
        if expected_constraints > 0 {
            let penetration = period_2d - gap;
            assert_eq!(contribution.diagnostics.n_contact_points, 2);
            assert_eq!(contribution.diagnostics.n_active_contacts, 2);
            assert_close(
                contribution.diagnostics.max_penetration,
                penetration,
                "2D near-miss penetration",
            );
            for contact in &contribution.diagnostics.contacts {
                assert!(contact.active);
                assert_close(contact.reference_gap, gap, "2D reference gap");
                assert_close(contact.penetration, penetration, "2D penetration");
                assert_close(contact.pressure, PENALTY * penetration, "2D pressure");
            }
            assert!(contribution.residual.iter().any(|&value| value != 0.0));
            assert!(contribution.tangent.iter().any(|&value| value != 0.0));
        } else {
            assert_eq!(contribution.diagnostics.n_contact_points, 0);
            assert_eq!(contribution.diagnostics.n_active_contacts, 0);
            assert_abs_diff_eq!(contribution.diagnostics.max_penetration, 0.0, epsilon = 0.0);
            assert!(contribution.residual.iter().all(|&value| value == 0.0));
            assert!(contribution.tangent.iter().all(|&value| value == 0.0));
        }
    }

    let material_3d = ContactMaterial::LinearElastic(
        LinearElastic::new(E, NU, ElasticityKind::ThreeDimensional).unwrap(),
    );
    for (gap, expected_constraints) in [(inside_gap, 4usize), (outside_gap, 0usize)] {
        let mut fixture = stacked_hex_blocks();
        for node in 8..16 {
            fixture.mesh.nodes[node][2] += gap;
        }
        let model = PenaltyContactModel::from_config(
            &fixture.mesh,
            &contact_config(Some(PENALTY)),
            &material_3d,
        )
        .unwrap();
        assert_eq!(
            model.constraints().len(),
            expected_constraints,
            "3D gap {gap}"
        );
        let mut u = vec![0.0_f64; fixture.mesh.nodes.len() * 3];
        for node in [8usize, 9, 10, 11] {
            u[node * 3 + 2] = -period_3d;
        }
        let contribution = model.evaluate(&u).unwrap();
        if expected_constraints > 0 {
            let penetration = period_3d - gap;
            assert_eq!(contribution.diagnostics.n_contact_points, 4);
            assert_eq!(contribution.diagnostics.n_active_contacts, 4);
            assert_close(
                contribution.diagnostics.max_penetration,
                penetration,
                "3D near-miss penetration",
            );
            for contact in &contribution.diagnostics.contacts {
                assert!(contact.active);
                assert_close(contact.reference_gap, gap, "3D reference gap");
                assert_close(contact.penetration, penetration, "3D penetration");
                assert_close(contact.pressure, PENALTY * penetration, "3D pressure");
            }
            assert!(contribution.residual.iter().any(|&value| value != 0.0));
            assert!(contribution.tangent.iter().any(|&value| value != 0.0));
        } else {
            assert_eq!(contribution.diagnostics.n_contact_points, 0);
            assert_eq!(contribution.diagnostics.n_active_contacts, 0);
            assert_abs_diff_eq!(contribution.diagnostics.max_penetration, 0.0, epsilon = 0.0);
            assert!(contribution.residual.iter().all(|&value| value == 0.0));
            assert!(contribution.tangent.iter().all(|&value| value == 0.0));
        }
    }
}

#[test]
fn contact_cutback_failure_reports_diagnostics_and_leaves_outputs_untouched() {
    let dir = common::temp_dir("contact-verification-cutback-failure");
    let mut fixture = stacked_2d_blocks(false, false);
    for node in 4..8 {
        fixture.mesh.nodes[node][1] += 0.0005;
    }
    let failing_cfg = patch_config(
        &fixture,
        linear_material(ElasticityKind::PlaneStrain),
        0.02,
        Some(PENALTY),
        Some(NonlinearConfig {
            initial_increment: 0.01,
            min_increment: 0.002,
            max_increment: 0.01,
            max_iterations: 1,
            displacement_tolerance: 1.0,
            ..NonlinearConfig::default()
        }),
    );
    let mut failing_cfg = failing_cfg;
    failing_cfg.output_vtu = Some(dir.join("fail/result.vtu"));
    failing_cfg.output_json = Some(dir.join("fail/result.json"));

    let error = NonlinearStaticAnalysis::run(&fixture.mesh, &failing_cfg)
        .expect_err("one-iteration active-set failure must fail below min increment");
    match error {
        FemError::NonlinearSolveFailed {
            load_factor,
            iterations,
            cutbacks,
            relative_residual,
            reason,
        } => {
            assert!(load_factor.is_finite());
            assert!(load_factor > 0.0 && load_factor <= 1.0);
            assert!(iterations > 0);
            assert!(cutbacks > 0);
            assert!(relative_residual.is_finite());
            assert!(
                reason.contains("contact active set"),
                "expected contact active-set failure reason, got: {reason}"
            );
        }
        other => panic!("expected NonlinearSolveFailed, got {other:?}"),
    }
    assert!(!dir.join("fail/result.vtu").exists());
    assert!(!dir.join("fail/result.json").exists());
    assert!(!dir.join("fail").exists());

    // Existing output files must also remain byte-for-byte untouched on a
    // failed contact solve.
    let vtu_path = dir.join("sentinel.vtu");
    let json_path = dir.join("sentinel.json");
    std::fs::write(&vtu_path, "sentinel-vtu-content").unwrap();
    std::fs::write(&json_path, "sentinel-json-content").unwrap();
    failing_cfg.output_vtu = Some(vtu_path.clone());
    failing_cfg.output_json = Some(json_path.clone());
    let error = NonlinearStaticAnalysis::run(&fixture.mesh, &failing_cfg)
        .expect_err("repeated failing solve must fail identically");
    assert!(matches!(error, FemError::NonlinearSolveFailed { .. }));
    assert_eq!(
        std::fs::read_to_string(&vtu_path).unwrap(),
        "sentinel-vtu-content"
    );
    assert_eq!(
        std::fs::read_to_string(&json_path).unwrap(),
        "sentinel-json-content"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Master block with a single unit Quad4 top edge and a slave block split into
/// two half-width Quad4 cells. The middle slave interface node projects onto
/// the interior of the master edge with weights `[0.5, 0.5]`, while the two
/// outer slave nodes project onto the master vertices.
fn stacked_2d_split_slave_mesh() -> PatchFixture {
    let mesh = Mesh {
        dim: 2,
        nodes: vec![
            [0.0, 0.0, 0.0], // 0
            [1.0, 0.0, 0.0], // 1
            [1.0, 1.0, 0.0], // 2 master top right
            [0.0, 1.0, 0.0], // 3 master top left
            [0.0, 1.0, 0.0], // 4 slave bottom left
            [0.5, 1.0, 0.0], // 5 slave bottom center
            [1.0, 1.0, 0.0], // 6 slave bottom right
            [0.0, 2.0, 0.0], // 7
            [0.5, 2.0, 0.0], // 8
            [1.0, 2.0, 0.0], // 9
        ],
        cells: vec![
            Cell {
                id: 1,
                cell_type: CellType::Quad4,
                nodes: vec![0, 1, 2, 3],
                physical_tag: Some(10),
            },
            Cell {
                id: 2,
                cell_type: CellType::Quad4,
                nodes: vec![4, 5, 8, 7],
                physical_tag: Some(20),
            },
            Cell {
                id: 3,
                cell_type: CellType::Quad4,
                nodes: vec![5, 6, 9, 8],
                physical_tag: Some(20),
            },
            Cell {
                id: 4,
                cell_type: CellType::Line2,
                nodes: vec![2, 3],
                physical_tag: Some(2),
            },
            Cell {
                id: 5,
                cell_type: CellType::Line2,
                nodes: vec![4, 5],
                physical_tag: Some(1),
            },
            Cell {
                id: 6,
                cell_type: CellType::Line2,
                nodes: vec![5, 6],
                physical_tag: Some(1),
            },
        ],
        physical_groups: vec![
            physical_group(1, 1, "slave-bottom"),
            physical_group(1, 2, "master-top"),
            physical_group(2, 10, "master-domain"),
            physical_group(2, 20, "slave-domain"),
        ],
    };
    PatchFixture {
        mesh,
        dim: 2,
        vertical_component: 1,
        bottom_vertical: vec![0, 1],
        top_vertical: vec![7, 8, 9],
        master_interface: vec![2, 3],
        slave_interface: vec![4, 5, 6],
        nodal_area: 0.5,
    }
}

#[test]
fn interior_projection_weights_assemble_shared_master_tangent() {
    let fixture = stacked_2d_split_slave_mesh();
    let material = ContactMaterial::LinearElastic(
        LinearElastic::new(E, NU, ElasticityKind::PlaneStrain).unwrap(),
    );
    let model =
        PenaltyContactModel::from_config(&fixture.mesh, &contact_config(Some(PENALTY)), &material)
            .unwrap();
    assert_eq!(model.constraints().len(), 3);
    let midpoint = model
        .constraints()
        .iter()
        .find(|constraint| constraint.slave_node == 5)
        .expect("middle slave node constraint");
    assert_eq!(midpoint.master_nodes, vec![2, 3]);
    assert_eq!(midpoint.master_weights.len(), 2);
    assert_close(midpoint.master_weights[0], 0.5, "midpoint left weight");
    assert_close(midpoint.master_weights[1], 0.5, "midpoint right weight");

    let penetration = 0.01_f64;
    let pressure = PENALTY * penetration;
    let mut u = vec![0.0_f64; fixture.mesh.nodes.len() * 2];
    for node in [4usize, 5, 6] {
        u[node * 2 + 1] = -penetration;
    }
    let contribution = model.evaluate(&u).unwrap();
    assert_eq!(contribution.diagnostics.n_contact_points, 3);
    assert_eq!(contribution.diagnostics.n_active_contacts, 3);
    assert_close(
        contribution.diagnostics.max_penetration,
        penetration,
        "interior-projection max penetration",
    );
    for (slave, node) in [4usize, 5, 6].into_iter().enumerate() {
        let _ = slave;
        assert_close(
            contribution.diagnostics.nodal_contact_pressure[node],
            pressure,
            &format!("interior-projection nodal pressure node {node}"),
        );
        assert_close(
            contribution.residual[node * 2 + 1],
            -pressure,
            &format!("interior-projection slave residual node {node}"),
        );
    }
    // Master node 2 receives full force from slave node 6 and half from node 5;
    // master node 3 receives full force from node 4 and half from node 5.
    let master_force = 1.5 * pressure;
    for node in [2usize, 3] {
        assert_close(
            contribution.residual[node * 2 + 1],
            master_force,
            &format!("interior-projection master residual node {node}"),
        );
    }
    let total_y: f64 = (0..fixture.mesh.nodes.len())
        .map(|node| contribution.residual[node * 2 + 1])
        .sum();
    assert_abs_diff_eq!(total_y, 0.0, epsilon = 1.0e-9 * master_force);
    assert_symmetric_psd_scaled(&contribution.tangent, 1.0e-9);

    let evaluation =
        evaluate_small_strain_with_contact(&fixture.mesh, &material, &model, &u, &[]).unwrap();
    let combined_force_scale = evaluation
        .residual
        .iter()
        .map(|value| value.abs())
        .fold(0.0_f64, f64::max)
        .max(1.0);
    for component in 0..2 {
        let sum: f64 = (0..fixture.mesh.nodes.len())
            .map(|node| evaluation.residual[node * 2 + component])
            .sum();
        assert!(
            sum.abs() <= 1.0e-8 * combined_force_scale,
            "interior-projection combined residual component {component} sum {sum:e}"
        );
    }
    assert_symmetric_psd_scaled(&evaluation.tangent, 1.0e-8);

    // The full active-set solver must converge with shared master facet DOFs
    // and report the same active contact state/pressure field as the model.
    let cfg = patch_config(
        &fixture,
        linear_material(ElasticityKind::PlaneStrain),
        0.02,
        Some(PENALTY),
        default_nonlinear(),
    );
    let result = NonlinearStaticAnalysis::solve(&fixture.mesh, &cfg)
        .expect("interior-projection contact solve failed");
    let summary = result.contact.as_ref().expect("contact summary");
    assert_eq!(summary.n_contact_pairs, 1);
    assert_eq!(summary.n_active_contacts, 3);
    assert!(summary.max_penetration > 0.0);
    let result_pressures = result.nodal_contact_pressure.as_ref().unwrap();
    for node in [4usize, 5, 6] {
        assert!(result_pressures[node] > 0.0);
    }
    let diagnostics = model.evaluate(&result.u_full).unwrap().diagnostics;
    assert_eq!(diagnostics.n_active_contacts, summary.n_active_contacts);
    assert_close(
        diagnostics.max_penetration,
        summary.max_penetration,
        "solver/model interior-projection penetration",
    );
    for (expected, actual) in diagnostics
        .nodal_contact_pressure
        .iter()
        .zip(result_pressures)
    {
        assert_abs_diff_eq!(*expected, *actual, epsilon = 1.0e-10);
    }
    assert_reaction_sum_equilibrium(&result, 2, result_pressures[5] * 3.0);
}
