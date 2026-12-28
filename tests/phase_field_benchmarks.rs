//! Phase 3 Phase-Field Fracture verification gates and fracture benchmarks.
//!
//! These tests correspond to ADR-0011 / ticket 06 Phase 3 verification:
//! - coupled phase-field/elastic manufactured-solution (MMS) convergence bands,
//! - deterministic 2D SENT crack-propagation benchmark,
//! - 3D notched-block damage and reaction sanity benchmark.

use approx::{assert_abs_diff_eq, assert_relative_eq};
use rust_fem::analysis::{PhaseFieldAnalysisResult, PhaseFieldStaticAnalysis};
use rust_fem::element::element_for_cell;
use rust_fem::io::{
    CaseConfig, DirichletSpec, FractureConfig, FractureModel, MaterialSpec, NonlinearConfig,
};
use rust_fem::material::{
    ElasticityKind, LinearElastic, MaterialModel, PhaseFieldAT2, PhaseFieldState,
};
use rust_fem::mesh::{Cell, CellType, Mesh, PhysicalGroup, structured_hex, structured_quad};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;
const GC: f64 = 2.7;
const LENGTH_SCALE: f64 = 0.2;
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

fn fracture_config(length_scale: f64, initial_crack_group: Option<&str>) -> FractureConfig {
    FractureConfig {
        model: FractureModel::PhaseFieldAT2,
        critical_energy_release_rate: GC,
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

// ---------------------------------------------------------------------------
// Coupled phase-field / elasticity manufactured solution (MMS)
// ---------------------------------------------------------------------------

/// Exact hydrostatic-compatible affine strain whose stress tensor has a zero
/// `x` row/column, so any damage field `g(d(x))` produced along `x` keeps the
/// affine displacement in equilibrium with zero body force.
fn exact_affine_strain_2d(material: &PhaseFieldAT2) -> [f64; 3] {
    let lambda = material.youngs_modulus * material.poisson_ratio
        / ((1.0 + material.poisson_ratio) * (1.0 - 2.0 * material.poisson_ratio));
    let shear = material.youngs_modulus / (2.0 * (1.0 + material.poisson_ratio));
    let eyy = 0.002_f64;
    let exx = -lambda * eyy / (lambda + 2.0 * shear);
    [exx, eyy, 0.0]
}

fn exact_affine_strain_3d(material: &PhaseFieldAT2) -> [f64; 6] {
    let lambda = material.youngs_modulus * material.poisson_ratio
        / ((1.0 + material.poisson_ratio) * (1.0 - 2.0 * material.poisson_ratio));
    let shear = material.youngs_modulus / (2.0 * (1.0 + material.poisson_ratio));
    let eyy = 0.002_f64;
    let ez = eyy;
    let exx = -lambda * (eyy + ez) / (lambda + 2.0 * shear);
    [exx, eyy, ez, 0.0, 0.0, 0.0]
}

fn affine_displacement(strain: &[f64], dim: usize, p: &[f64; 3]) -> [f64; 3] {
    if dim == 2 {
        [strain[0] * p[0], strain[1] * p[1], 0.0]
    } else {
        [strain[0] * p[0], strain[1] * p[1], strain[2] * p[2]]
    }
}

/// Analytic AT2 phase-field solution driven by constant history `H = psi+` of
/// the affine strain, with initial crack `d(0) = 1` and natural `d'(L) = 0`:
///
/// `d(x) = d_p + (1 - d_p) cosh(alpha (L - x)) / cosh(alpha L)`
/// where `d_p = 2 H / (2 H + Gc / l)` and
/// `alpha = sqrt(1 / l^2 + 2 H / (Gc l))`.
struct AnalyticDamage {
    d_p: f64,
    alpha: f64,
    domain_l: f64,
    amp: f64,
}

impl AnalyticDamage {
    fn new(material: &PhaseFieldAT2, strain: &[f64], domain_l: f64, length_scale: f64) -> Self {
        let psi_plus = material
            .update(strain, 0.0, &PhaseFieldState::default())
            .expect("phase-field material update")
            .psi_plus;
        assert!(
            psi_plus > 0.0,
            "MMS affine strain must drive positive tensile energy"
        );
        let gc_over_l = material.critical_energy_release_rate / length_scale;
        let d_p = 2.0 * psi_plus / (2.0 * psi_plus + gc_over_l);
        let alpha = (1.0 / (length_scale * length_scale)
            + 2.0 * psi_plus / (material.critical_energy_release_rate * length_scale))
            .sqrt();
        Self {
            d_p,
            alpha,
            domain_l,
            amp: (1.0 - d_p) / (alpha * domain_l).cosh(),
        }
    }

    fn value(&self, x: f64) -> f64 {
        self.d_p + self.amp * (self.alpha * (self.domain_l - x)).cosh()
    }

    fn gradient_x(&self, x: f64) -> f64 {
        -self.amp * self.alpha * (self.alpha * (self.domain_l - x)).sinh()
    }
}

struct MmsErrors {
    damage_l2: f64,
    damage_h1: f64,
    displacement_l2: f64,
    displacement_h1: f64,
}

fn mms_errors(
    mesh: &Mesh,
    result: &PhaseFieldAnalysisResult,
    kind: ElasticityKind,
    strain: &[f64],
    analytic: &AnalyticDamage,
) -> MmsErrors {
    let dim = mesh.dim;
    let dummy = LinearElastic::new(1.0, 0.0, kind).unwrap();
    let mut damage_l2_sq = 0.0_f64;
    let mut damage_h1_sq = 0.0_f64;
    let mut disp_l2_sq = 0.0_f64;
    let mut disp_h1_sq = 0.0_f64;

    for cell in mesh.domain_cells() {
        let elem = element_for_cell(cell.cell_type).unwrap();
        let coords: Vec<[f64; 3]> = cell.nodes.iter().map(|&n| mesh.nodes[n]).collect();
        let mut u_e = Vec::with_capacity(cell.nodes.len() * dim);
        let mut d_e = Vec::with_capacity(cell.nodes.len());
        for &node in &cell.nodes {
            for comp in 0..dim {
                u_e.push(result.u_full[node * dim + comp]);
            }
            d_e.push(result.nodal_damage[node]);
        }
        let resp = elem.compute(&coords, &dummy).unwrap();
        for gp in &resp.gauss {
            let nat = &gp.local_coords;
            let shape = elem.shape_at(nat);
            let mut x_gp = [0.0_f64; 3];
            for (a, &na) in shape.iter().enumerate() {
                for axis in 0..dim {
                    x_gp[axis] += na * coords[a][axis];
                }
            }
            let b = elem.strain_disp_at(nat, &coords).unwrap();

            // Damage field and gradient.
            let mut d_h = 0.0_f64;
            for (a, &na) in shape.iter().enumerate() {
                d_h += na * d_e[a];
            }
            let mut grad_d_h = [0.0_f64; 3];
            for (a, &d_value) in d_e.iter().enumerate() {
                for axis in 0..dim {
                    grad_d_h[axis] += d_value * b[(axis, dim * a + axis)];
                }
            }
            let d_exact = analytic.value(x_gp[0]);
            let grad_d_exact = [analytic.gradient_x(x_gp[0]), 0.0, 0.0];

            // Displacement field and gradient.
            let mut u_h = [0.0_f64; 3];
            for (a, &na) in shape.iter().enumerate() {
                for comp in 0..dim {
                    u_h[comp] += na * u_e[a * dim + comp];
                }
            }
            let u_exact = affine_displacement(strain, dim, &x_gp);
            let mut grad_u_h = [[0.0_f64; 3]; 3];
            for (a, _) in shape.iter().enumerate() {
                for comp in 0..dim {
                    let value = u_e[a * dim + comp];
                    if dim == 2 {
                        // 2D B rows: 0 = eps_xx (dN/dx), 1 = eps_yy (dN/dy),
                        // 2 = gamma_xy. du_x/dy uses row 2 col 2a, etc.
                        if comp == 0 {
                            grad_u_h[0][0] += value * b[(0, 2 * a)];
                            grad_u_h[0][1] += value * b[(2, 2 * a)];
                        } else {
                            grad_u_h[1][0] += value * b[(2, 2 * a + 1)];
                            grad_u_h[1][1] += value * b[(1, 2 * a + 1)];
                        }
                    } else if comp == 0 {
                        grad_u_h[0][0] += value * b[(0, 3 * a)];
                        grad_u_h[0][1] += value * b[(3, 3 * a)];
                        grad_u_h[0][2] += value * b[(5, 3 * a)];
                    } else if comp == 1 {
                        grad_u_h[1][0] += value * b[(3, 3 * a + 1)];
                        grad_u_h[1][1] += value * b[(1, 3 * a + 1)];
                        grad_u_h[1][2] += value * b[(4, 3 * a + 1)];
                    } else {
                        grad_u_h[2][0] += value * b[(5, 3 * a + 2)];
                        grad_u_h[2][1] += value * b[(4, 3 * a + 2)];
                        grad_u_h[2][2] += value * b[(2, 3 * a + 2)];
                    }
                }
            }
            // Exact displacement gradient for the affine field.
            let mut grad_u_exact = [[0.0_f64; 3]; 3];
            for comp in 0..dim {
                grad_u_exact[comp][comp] = strain[comp];
            }

            let dv = gp.weight * gp.det_j;
            let dd = d_h - d_exact;
            damage_l2_sq += dv * dd * dd;
            for axis in 0..dim {
                let dg = grad_d_h[axis] - grad_d_exact[axis];
                damage_h1_sq += dv * dg * dg;
            }
            for comp in 0..dim {
                let du = u_h[comp] - u_exact[comp];
                disp_l2_sq += dv * du * du;
            }
            for i in 0..dim {
                for j in 0..dim {
                    let dg = grad_u_h[i][j] - grad_u_exact[i][j];
                    disp_h1_sq += dv * dg * dg;
                }
            }
        }
    }
    MmsErrors {
        damage_l2: damage_l2_sq.sqrt(),
        damage_h1: damage_h1_sq.sqrt(),
        displacement_l2: disp_l2_sq.sqrt(),
        displacement_h1: disp_h1_sq.sqrt(),
    }
}

fn run_mms(mesh: &Mesh, kind: ElasticityKind) -> MmsErrors {
    let dim = mesh.dim;
    let domain_l = 1.0;
    let material = PhaseFieldAT2::new(E, NU, kind, GC, LENGTH_SCALE, RESIDUAL_STIFFNESS).unwrap();
    let strain_vec = if dim == 2 {
        exact_affine_strain_2d(&material).to_vec()
    } else {
        exact_affine_strain_3d(&material).to_vec()
    };
    let analytic = AnalyticDamage::new(&material, &strain_vec, domain_l, LENGTH_SCALE);

    // Verify the manufactured strain really produces a stress with zero x-row.
    let point = material
        .update(&strain_vec, 0.0, &PhaseFieldState::default())
        .unwrap();
    assert_abs_diff_eq!(point.stress_3d[0], 0.0, epsilon = 1.0e-8);
    assert_abs_diff_eq!(point.stress_3d[3], 0.0, epsilon = 1.0e-12);
    assert_abs_diff_eq!(point.stress_3d[5], 0.0, epsilon = 1.0e-12);

    let mut dirichlet = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        let boundary = if dim == 2 {
            on_boundary_2d(p, domain_l, domain_l)
        } else {
            on_boundary_3d(p, domain_l, domain_l, domain_l)
        };
        if !boundary {
            continue;
        }
        let u = affine_displacement(&strain_vec, dim, p);
        for (comp, &component) in u.iter().enumerate().take(dim) {
            dirichlet.push(DirichletSpec {
                group: None,
                node: Some(node),
                components: vec![comp],
                value: Some(component),
            });
        }
    }
    let mut cfg = phase_field_cfg(
        kind,
        fracture_config(LENGTH_SCALE, Some("left")),
        NonlinearConfig {
            initial_increment: 1.0,
            min_increment: 1.0e-4,
            max_increment: 1.0,
            max_iterations: 50,
            max_steps: 100,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = dirichlet;

    let result = PhaseFieldStaticAnalysis::solve(mesh, &cfg)
        .unwrap_or_else(|err| panic!("phase-field MMS solve failed: {err}"));
    assert_abs_diff_eq!(
        result.load_steps.last().unwrap().load_factor,
        1.0,
        epsilon = 1e-12
    );
    assert!(result.report.relative_residual <= 1.0e-8);
    assert!(result.report.equilibrium_rel_error <= 1.0e-8);
    for step in &result.load_steps {
        assert!(step.max_damage.is_finite());
        assert!(step.max_damage >= 0.0 && step.max_damage <= 1.0 + 1e-12);
    }
    for (node, p) in mesh.nodes.iter().enumerate() {
        if p[0].abs() < 1e-12 {
            assert_abs_diff_eq!(result.nodal_damage[node], 1.0, epsilon = 1e-12);
        }
        assert!(
            result.nodal_damage[node].is_finite()
                && (0.0..=1.0).contains(&result.nodal_damage[node])
        );
    }
    mms_errors(mesh, &result, kind, &strain_vec, &analytic)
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

/// Phase 3 verification gate: coupled phase-field/elastic manufactured solution
/// convergence for 2D Tri3/Quad4 and 3D Tet4/Hex8.
///
/// The exact displacement is affine and the exact AT2 damage profile is the
/// closed-form hyperbolic solution of the coupled phase-field equation with
/// exponential boundary layer at the fixed initial-crack face. Both the
/// damage L2/H1 errors and the displacement error must converge at the
/// expected P1 rates within explicit bands as the mesh is refined.
#[test]
fn phase_field_coupled_mms_convergence_rates_all_elements() {
    let domain_l = 1.0;

    let levels_2d = [6_usize, 12, 24];
    let cases_2d = [("Tri3", true), ("Quad4", false)];
    for (name, split) in cases_2d {
        let mut damage_l2 = Vec::new();
        let mut damage_h1 = Vec::new();
        let mut disp_l2 = Vec::new();
        let mut disp_h1 = Vec::new();
        for &n in &levels_2d {
            let mesh = structured_quad(n, n, domain_l, domain_l, split);
            let errors = run_mms(&mesh, ElasticityKind::PlaneStrain);
            damage_l2.push(errors.damage_l2);
            damage_h1.push(errors.damage_h1);
            disp_l2.push(errors.displacement_l2);
            disp_h1.push(errors.displacement_h1);
        }
        let r_damage_l2 = convergence_rates(&levels_2d, domain_l, &damage_l2);
        let r_damage_h1 = convergence_rates(&levels_2d, domain_l, &damage_h1);
        let r_disp_l2 = convergence_rates(&levels_2d, domain_l, &disp_l2);
        let r_disp_h1 = convergence_rates(&levels_2d, domain_l, &disp_h1);
        println!(
            "{name} phase-field MMS 2D damage L2={damage_l2:?} rates={r_damage_l2:?} H1={damage_h1:?} rates={r_damage_h1:?}"
        );
        println!(
            "{name} phase-field MMS 2D displacement L2={disp_l2:?} rates={r_disp_l2:?} H1={disp_h1:?} rates={r_disp_h1:?}"
        );
        for &rate in &r_damage_l2 {
            assert!(
                (1.5..=2.35).contains(&rate),
                "{name}: damage L2 convergence rate {rate} outside [1.5, 2.35]"
            );
        }
        for &rate in &r_damage_h1 {
            assert!(
                (0.7..=1.35).contains(&rate),
                "{name}: damage H1 convergence rate {rate} outside [0.7, 1.35]"
            );
        }
        if name == "Tri3" {
            // Non-symmetric triangulation of the varying-degradation state
            // produces a converged non-affine P1 displacement field.
            for &rate in &r_disp_l2 {
                assert!(
                    (1.4..=2.15).contains(&rate),
                    "{name}: displacement L2 convergence rate {rate} outside [1.4, 2.15]"
                );
            }
            for &rate in &r_disp_h1 {
                assert!(
                    (1.2..=1.85).contains(&rate),
                    "{name}: displacement H1 convergence rate {rate} outside [1.2, 1.85]"
                );
            }
        } else {
            // Structured Q4 mesh preserves the affine solution exactly.
            assert!(disp_l2.iter().all(|&error| error < 1.0e-12));
            assert!(disp_h1.iter().all(|&error| error < 1.0e-12));
        }
    }

    let levels_3d = [3_usize, 6];
    let cases_3d = [("Tet4", true), ("Hex8", false)];
    for (name, split) in cases_3d {
        let mut damage_l2 = Vec::new();
        let mut damage_h1 = Vec::new();
        let mut disp_l2 = Vec::new();
        let mut disp_h1 = Vec::new();
        for &n in &levels_3d {
            let mesh = structured_hex(n, n, n, domain_l, domain_l, domain_l, split);
            let errors = run_mms(&mesh, ElasticityKind::ThreeDimensional);
            damage_l2.push(errors.damage_l2);
            damage_h1.push(errors.damage_h1);
            disp_l2.push(errors.displacement_l2);
            disp_h1.push(errors.displacement_h1);
        }
        let r_damage_l2 = convergence_rates(&levels_3d, domain_l, &damage_l2);
        let r_damage_h1 = convergence_rates(&levels_3d, domain_l, &damage_h1);
        println!(
            "{name} phase-field MMS 3D damage L2={damage_l2:?} rates={r_damage_l2:?} H1={damage_h1:?} rates={r_damage_h1:?}"
        );
        println!("{name} phase-field MMS 3D displacement L2={disp_l2:?} H1={disp_h1:?}");
        for &rate in &r_damage_l2 {
            assert!(
                (1.35..=2.45).contains(&rate),
                "{name}: damage L2 convergence rate {rate} outside [1.35, 2.45]"
            );
        }
        for &rate in &r_damage_h1 {
            assert!(
                (0.6..=1.45).contains(&rate),
                "{name}: damage H1 convergence rate {rate} outside [0.6, 1.45]"
            );
        }
        if name == "Hex8" {
            assert!(disp_l2.iter().all(|&error| error < 1.0e-12));
            assert!(disp_h1.iter().all(|&error| error < 1.0e-12));
        } else {
            let last_disp_l2 = *disp_l2.last().unwrap();
            let last_disp_h1 = *disp_h1.last().unwrap();
            assert!(
                last_disp_l2 < 1.0e-3 && last_disp_h1 < 1.0e-2,
                "{name}: displacement error did not converge: L2={disp_l2:?} H1={disp_h1:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Fracture benchmark helpers
// ---------------------------------------------------------------------------

fn add_point_group(mesh: &mut Mesh, name: &str, tag: i32, predicate: impl Fn(&[f64; 3]) -> bool) {
    assert!(
        !mesh
            .physical_groups
            .iter()
            .any(|group| group.dimension == 0 && group.tag == tag),
        "duplicate point group tag {tag}"
    );
    let mut next_id = mesh.cells.iter().map(|cell| cell.id).max().unwrap_or(0) + 1;
    for (node, p) in mesh.nodes.iter().enumerate() {
        if predicate(p) {
            mesh.cells.push(Cell {
                id: next_id,
                cell_type: CellType::Point,
                nodes: vec![node],
                physical_tag: Some(tag),
            });
            next_id += 1;
        }
    }
    mesh.physical_groups.push(PhysicalGroup {
        dimension: 0,
        tag,
        name: Some(name.to_string()),
    });
}

fn sent_2d_mesh(nx: usize, ny: usize, lx: f64, ly: f64, crack_length: f64) -> Mesh {
    assert!(
        ny.is_multiple_of(2),
        "SENT mesh needs an even ny for the mid-plane"
    );
    assert!(nx > 0 && ny > 0);
    let mut mesh = structured_quad(nx, ny, lx, ly, false);
    add_point_group(&mut mesh, "crack", 20, |p| {
        (p[1] - 0.5 * ly).abs() < 1e-12 && p[0] <= crack_length + 1e-12
    });
    mesh
}

fn sent_cfg(delta: f64) -> CaseConfig {
    let mut cfg = phase_field_cfg(
        ElasticityKind::PlaneStrain,
        FractureConfig {
            model: FractureModel::PhaseFieldAT2,
            critical_energy_release_rate: 0.5,
            length_scale: 0.05,
            residual_stiffness: RESIDUAL_STIFFNESS,
            initial_crack_group: Some("crack".into()),
            damage_tolerance: 1.0e-6,
        },
        NonlinearConfig {
            initial_increment: 0.25,
            min_increment: 1.0e-4,
            max_increment: 0.25,
            max_iterations: 100,
            max_steps: 1000,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("bottom".into()),
            node: None,
            components: vec![1],
            value: Some(0.0),
        },
        DirichletSpec {
            group: Some("top".into()),
            node: None,
            components: vec![1],
            value: Some(delta),
        },
        DirichletSpec {
            group: None,
            node: Some(0),
            components: vec![0],
            value: Some(0.0),
        },
    ];
    cfg
}

fn boundary_reaction_component(
    mesh: &Mesh,
    result: &PhaseFieldAnalysisResult,
    axis: usize,
    coord_axis: usize,
    coord_value: f64,
) -> f64 {
    let dim = mesh.dim;
    let mut sum = 0.0_f64;
    for (node, p) in mesh.nodes.iter().enumerate() {
        if (p[coord_axis] - coord_value).abs() < 1e-12 {
            sum += result.reaction_forces[node * dim + axis];
        }
    }
    sum
}

fn midplane_tip_and_far_damage(
    mesh: &Mesh,
    result: &PhaseFieldAnalysisResult,
    crack_length: f64,
    mid_y: f64,
    far_x: f64,
    tip_window: f64,
) -> (f64, f64) {
    let mut tip_max = 0.0_f64;
    let mut far_max = 0.0_f64;
    for (node, p) in mesh.nodes.iter().enumerate() {
        if (p[1] - mid_y).abs() > 1e-9 {
            continue;
        }
        let damage = result.nodal_damage[node];
        if p[0] > crack_length + 1e-9 {
            if p[0] < crack_length + tip_window {
                tip_max = tip_max.max(damage);
            }
            if p[0] > far_x {
                far_max = far_max.max(damage);
            }
        }
    }
    (tip_max, far_max)
}

/// Phase 3 verification gate: deterministic 2D PlaneStrain Quad4 SENT
/// (single-edge notched tension) benchmark.
///
/// A mid-plane initial crack is fixed at `d = 1` on the left edge. A
/// displacement-controlled top edge produces a boundary-layer damage
/// localization ahead of the crack tip, grows the tip damage with load, and
/// softens the top reaction relative to linear scaling. Reaction equilibrium
/// and solver residuals must stay within explicit deterministic tolerances.
#[test]
fn phase_field_sent_2d_crack_localization_and_softening_benchmark() {
    let lx = 1.0;
    let ly = 0.5;
    let crack_length = 0.25;
    let mesh = sent_2d_mesh(20, 10, lx, ly, crack_length);

    let low = PhaseFieldStaticAnalysis::solve(&mesh, &sent_cfg(0.001))
        .expect("SENT low-load phase-field solve failed");
    let high = PhaseFieldStaticAnalysis::solve(&mesh, &sent_cfg(0.002))
        .expect("SENT high-load phase-field solve failed");

    let cases = [
        (
            "low",
            &low,
            0.248_579_f64,
            0.084_417_f64,
            326.214_f64,
            2.0_f64,
        ),
        (
            "high",
            &high,
            0.543_358_f64,
            0.270_248_f64,
            396.427_f64,
            1.8_f64,
        ),
    ];

    let mut low_reaction = 0.0_f64;
    let mut high_reaction = 0.0_f64;
    let mut low_tip = 0.0_f64;
    let mut high_tip = 0.0_f64;

    for (label, result, expected_tip, expected_far, expected_reaction, min_tip_far_ratio) in cases {
        assert_eq!(result.u_full.len(), mesh.nodes.len() * 2);
        assert_eq!(result.reaction_forces.len(), mesh.nodes.len() * 2);
        assert_eq!(result.nodal_von_mises.len(), mesh.nodes.len());
        assert_eq!(result.nodal_damage.len(), mesh.nodes.len());
        assert_eq!(result.report.n_nodes, mesh.nodes.len());
        assert_eq!(result.report.n_elements, mesh.domain_cells().len());

        let factors: Vec<f64> = result
            .load_steps
            .iter()
            .map(|step| step.load_factor)
            .collect();
        for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
            assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
        }
        assert_eq!(result.load_steps.len(), 4, "{label}");
        assert_eq!(result.n_cutbacks, 0, "{label}");
        let total_staggers: usize = result.load_steps.iter().map(|step| step.staggers).sum();
        assert_eq!(result.n_staggers, total_staggers, "{label}");
        for step in &result.load_steps {
            assert!(step.staggers >= 1);
            assert!(step.max_damage.is_finite());
            assert!(step.max_damage >= 0.0 && step.max_damage <= 1.0 + 1e-12);
            assert!(step.relative_residual <= 1.0e-8 + 1e-12);
        }
        assert!(result.report.relative_residual <= 1e-8);
        assert!(result.report.equilibrium_rel_error <= 1e-8);

        let mut crack_nodes = 0usize;
        let mut max_damage = 0.0_f64;
        for (node, p) in mesh.nodes.iter().enumerate() {
            let damage = result.nodal_damage[node];
            assert!(damage.is_finite() && (0.0..=1.0).contains(&damage));
            max_damage = max_damage.max(damage);
            if (p[1] - 0.5 * ly).abs() < 1e-12 && p[0] <= crack_length + 1e-12 {
                crack_nodes += 1;
                assert_abs_diff_eq!(damage, 1.0, epsilon = 1e-12);
            }
        }
        assert!(crack_nodes >= 4);
        assert_relative_eq!(
            result.load_steps.last().unwrap().max_damage,
            max_damage,
            max_relative = 1e-12,
            epsilon = 1e-12
        );
        assert_relative_eq!(max_damage, 1.0, epsilon = 1e-12);

        let (tip_max, far_max) = midplane_tip_and_far_damage(
            &mesh,
            result,
            crack_length,
            0.5 * ly,
            0.75 * lx,
            2.0 * lx / 20.0,
        );
        assert!(
            tip_max > min_tip_far_ratio * far_max,
            "{label}: tip damage {tip_max} must localize above far-field damage {far_max}"
        );
        assert_relative_eq!(tip_max, expected_tip, max_relative = 2e-2, epsilon = 2e-2);
        assert_relative_eq!(far_max, expected_far, max_relative = 2e-2, epsilon = 2e-2);

        let top_reaction = boundary_reaction_component(&mesh, result, 1, 1, ly);
        let bottom_reaction = boundary_reaction_component(&mesh, result, 1, 1, 0.0);
        assert!(
            top_reaction > 0.0,
            "{label}: top tension reaction must be positive"
        );
        assert!(
            bottom_reaction < 0.0,
            "{label}: bottom reaction must oppose tension"
        );
        assert_relative_eq!(
            bottom_reaction,
            -top_reaction,
            max_relative = 1e-8,
            epsilon = 1e-6
        );
        assert_relative_eq!(
            result.report.reaction_sum[1],
            0.0,
            max_relative = 0.0,
            epsilon = 1e-6 * top_reaction.abs()
        );
        assert_relative_eq!(
            result.report.reaction_sum[0],
            0.0,
            max_relative = 0.0,
            epsilon = 1e-6 * top_reaction.abs()
        );
        assert_relative_eq!(
            top_reaction,
            expected_reaction,
            max_relative = 2e-3,
            epsilon = 0.5
        );
        for &vm in &result.nodal_von_mises {
            assert!(vm.is_finite() && vm >= -1e-8);
        }
        if label == "low" {
            low_reaction = top_reaction;
            low_tip = tip_max;
        } else {
            high_reaction = top_reaction;
            high_tip = tip_max;
        }
    }

    // Damage grows from the tip as load increases, while the reaction grows
    // sub-linearly (softening) instead of doubling like a linear elastic plate.
    assert!(high_tip > low_tip + 0.15);
    assert!(high_reaction > low_reaction);
    assert!(
        high_reaction < 1.5 * low_reaction,
        "SENT reaction must soften relative to linear scaling: low={low_reaction}, high={high_reaction}"
    );
}

fn notched_block_3d_mesh(
    nx: usize,
    ny: usize,
    nz: usize,
    dims: [f64; 3],
    crack_length: f64,
) -> Mesh {
    assert!(
        nz.is_multiple_of(2),
        "3D notched block needs an even nz for the mid-plane"
    );
    let [lx, ly, lz] = dims;
    let mut mesh = structured_hex(nx, ny, nz, lx, ly, lz, false);
    add_point_group(&mut mesh, "crack", 30, |p| {
        (p[2] - 0.5 * lz).abs() < 1e-12 && p[0] <= crack_length + 1e-12
    });
    mesh
}

fn notched_block_cfg(delta: f64, gc: f64, length_scale: f64) -> CaseConfig {
    let mut cfg = phase_field_cfg(
        ElasticityKind::ThreeDimensional,
        FractureConfig {
            model: FractureModel::PhaseFieldAT2,
            critical_energy_release_rate: gc,
            length_scale,
            residual_stiffness: RESIDUAL_STIFFNESS,
            initial_crack_group: Some("crack".into()),
            damage_tolerance: 1.0e-6,
        },
        NonlinearConfig {
            initial_increment: 0.25,
            min_increment: 1.0e-4,
            max_increment: 0.25,
            max_iterations: 100,
            max_steps: 1000,
            ..NonlinearConfig::default()
        },
    );
    cfg.dirichlet = vec![
        DirichletSpec {
            group: Some("bottom".into()),
            node: None,
            components: vec![0, 1, 2],
            value: Some(0.0),
        },
        DirichletSpec {
            group: Some("top".into()),
            node: None,
            components: vec![2],
            value: Some(delta),
        },
    ];
    cfg
}

/// Phase 3 verification gate: 3D ThreeDimensional Hex8 notched-block benchmark.
///
/// A planar edge notch on the mid-height plane is fixed at `d = 1`, the block
/// is clamped at `z = 0` and pulled in `z` at `z = Lz`. The benchmark must show
/// 3D damage localization at the notch tip, bounded damage, balanced 3D
/// reactions and converged equilibrium residuals within deterministic bands.
#[test]
fn phase_field_notched_block_3d_damage_and_reaction_benchmark() {
    let lx = 1.0;
    let ly = 0.5;
    let lz = 0.5;
    let crack_length = 0.25;
    let mesh = notched_block_3d_mesh(8, 4, 4, [lx, ly, lz], crack_length);
    let result = PhaseFieldStaticAnalysis::solve(&mesh, &notched_block_cfg(0.0015, 2.7, 0.15))
        .expect("3D notched-block phase-field solve failed");

    assert_eq!(result.u_full.len(), mesh.nodes.len() * 3);
    assert_eq!(result.reaction_forces.len(), mesh.nodes.len() * 3);
    assert_eq!(result.nodal_von_mises.len(), mesh.nodes.len());
    assert_eq!(result.nodal_damage.len(), mesh.nodes.len());
    assert_eq!(result.report.n_nodes, mesh.nodes.len());
    assert_eq!(result.report.n_elements, mesh.domain_cells().len());

    let factors: Vec<f64> = result
        .load_steps
        .iter()
        .map(|step| step.load_factor)
        .collect();
    for (got, want) in factors.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_abs_diff_eq!(*got, want, epsilon = 1e-12);
    }
    assert_eq!(result.load_steps.len(), 4);
    assert_eq!(result.n_cutbacks, 0);
    let total_staggers: usize = result.load_steps.iter().map(|step| step.staggers).sum();
    assert_eq!(result.n_staggers, total_staggers);
    for step in &result.load_steps {
        assert!(step.staggers >= 1);
        assert!(step.max_damage.is_finite());
        assert!(step.max_damage >= 0.0 && step.max_damage <= 1.0 + 1e-12);
        assert!(step.relative_residual <= 1.0e-8 + 1e-12);
    }
    assert!(result.report.relative_residual <= 1e-8);
    assert!(result.report.equilibrium_rel_error <= 1e-8);

    let mut crack_nodes = 0usize;
    let mut max_damage = 0.0_f64;
    let mut tip_max = 0.0_f64;
    let mut far_max = 0.0_f64;
    let mut free_max = 0.0_f64;
    for (node, p) in mesh.nodes.iter().enumerate() {
        let damage = result.nodal_damage[node];
        assert!(damage.is_finite() && (0.0..=1.0).contains(&damage));
        max_damage = max_damage.max(damage);
        let z_mid = (p[2] - 0.5 * lz).abs() < 1e-12;
        if z_mid && p[0] <= crack_length + 1e-12 {
            crack_nodes += 1;
            assert_abs_diff_eq!(damage, 1.0, epsilon = 1e-12);
        } else if z_mid && p[0] > crack_length + 1e-9 {
            if p[0] < crack_length + 0.13 {
                tip_max = tip_max.max(damage);
            }
            if p[0] > 0.75 * lx {
                far_max = far_max.max(damage);
            }
            free_max = free_max.max(damage);
        } else if !z_mid {
            free_max = free_max.max(damage);
        }
    }
    assert!(crack_nodes >= 6);
    assert!(free_max <= 1.0 + 1e-12);
    assert_relative_eq!(max_damage, 1.0, epsilon = 1e-12);
    assert_relative_eq!(
        result.load_steps.last().unwrap().max_damage,
        max_damage,
        max_relative = 1e-12,
        epsilon = 1e-12
    );
    assert!(
        tip_max > 2.0 * far_max,
        "3D notch tip damage {tip_max} must localize above far-field damage {far_max}"
    );
    assert_relative_eq!(tip_max, 0.286_941_f64, max_relative = 3e-2, epsilon = 3e-2);
    assert_relative_eq!(far_max, 0.107_439_f64, max_relative = 3e-2, epsilon = 3e-2);

    let top_rz = boundary_reaction_component(&mesh, &result, 2, 2, lz);
    let bottom_rz = boundary_reaction_component(&mesh, &result, 2, 2, 0.0);
    assert!(top_rz > 0.0);
    assert!(bottom_rz < 0.0);
    assert_relative_eq!(bottom_rz, -top_rz, max_relative = 1e-8, epsilon = 1e-6);
    assert_relative_eq!(top_rz, 183.392_928_f64, max_relative = 2e-3, epsilon = 0.5);
    for component in 0..3 {
        assert_relative_eq!(
            result.report.reaction_sum[component],
            0.0,
            max_relative = 0.0,
            epsilon = 1e-6 * top_rz.abs()
        );
    }
    for &vm in &result.nodal_von_mises {
        assert!(vm.is_finite() && vm >= -1e-8);
    }
}
