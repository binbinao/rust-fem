//! Opt-in Phase 4A core performance benchmark.
//!
//! Run in release mode (never part of the default test gate):
//!
//! ```text
//! cargo test --release --lib benchmark -- --ignored --nocapture
//! ```
//!
//! Environment configuration:
//! - `RUST_FEM_BENCH_TIERS`: comma-separated tiers, default `10k,100k`.
//!   Tokens are DOF targets such as `10k`, `100k`, `300k`, `500k` (or plain
//!   integers), or explicit element grids `2d:<nx>x<ny>` / `3d:<nx>x<ny>x<nz>`.
//! - `RUST_FEM_BENCH_MODES`: comma-separated `serial`, `parallel`,
//!   `symbolic-reuse`, or `all`; default `serial`.
//! - `RUST_FEM_BENCH_NONLINEAR_TIERS`: tiers for nonlinear J2 cases; default is
//!   the lowest selected tier.
//! - `RUST_FEM_BENCH_PHASE_FIELD_TIERS`: tiers for phase-field cases; default is
//!   the lowest selected tier.
//! - `RUST_FEM_BENCH_SKIP_NONLINEAR=1` and `RUST_FEM_BENCH_SKIP_PHASE_FIELD=1`
//!   skip the corresponding optional benchmarks.

use std::time::{Duration, Instant};

use crate::analysis::{NonlinearStaticAnalysis, PhaseFieldStaticAnalysis};
use crate::assembly::{SurfaceTraction, assemble_free_system_with_parallelism};
use crate::io::config::{
    CaseConfig, DirichletSpec, FractureConfig, FractureModel, MaterialSpec, NonlinearConfig,
};
use crate::material::{ElasticityKind, LinearElastic, MaterialModel};
use crate::mesh::{Mesh, structured_hex, structured_quad};
use crate::parallel::Parallelism;
use crate::solver::SpdSolver;

const LINEAR_E: f64 = 210.0e9;
const LINEAR_NU: f64 = 0.3;
const LINEAR_TRACTION: f64 = 1.0e6;

const NONLINEAR_E: f64 = 210_000.0;
const NONLINEAR_NU: f64 = 0.3;
const NONLINEAR_YIELD: f64 = 250.0;
const NONLINEAR_HARDENING: f64 = 10_000.0;

const PHASE_FIELD_E: f64 = 210_000.0;
const PHASE_FIELD_NU: f64 = 0.3;
const PHASE_FIELD_GC: f64 = 2.7;
const PHASE_FIELD_LENGTH_SCALE: f64 = 0.1;
const PHASE_FIELD_RESIDUAL_STIFFNESS: f64 = 1.0e-8;
const PHASE_FIELD_DAMAGE_TOLERANCE: f64 = 1.0e-6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Serial,
    Parallel,
    SymbolicReuse,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Serial => "serial",
            Self::Parallel => "parallel",
            Self::SymbolicReuse => "symbolic-reuse",
        }
    }

    fn parallelism(self) -> Parallelism {
        match self {
            Self::Serial => Parallelism::Serial,
            Self::Parallel | Self::SymbolicReuse => Parallelism::Parallel,
        }
    }
}

#[derive(Debug, Clone)]
struct GridCase {
    tier: String,
    dim: usize,
    nx: usize,
    ny: usize,
    nz: usize,
}

impl GridCase {
    fn element_name(&self) -> &'static str {
        if self.dim == 2 { "Quad4" } else { "Hex8" }
    }

    fn grid_label(&self) -> String {
        if self.dim == 2 {
            format!("{}x{}", self.nx, self.ny)
        } else {
            format!("{}x{}x{}", self.nx, self.ny, self.nz)
        }
    }

    fn estimated_total_dof(&self) -> usize {
        if self.dim == 2 {
            2 * (self.nx + 1) * (self.ny + 1)
        } else {
            3 * (self.nx + 1) * (self.ny + 1) * (self.nz + 1)
        }
    }

    fn mesh(&self) -> Mesh {
        if self.dim == 2 {
            structured_quad(self.nx, self.ny, 1.0, 1.0, false)
        } else {
            structured_hex(self.nx, self.ny, self.nz, 1.0, 1.0, 1.0, false)
        }
    }
}

fn parse_target_dof(token: &str) -> usize {
    let suffix_stripped = token.strip_suffix('k').or_else(|| token.strip_suffix('K'));
    let (digits, multiplier) = match suffix_stripped {
        Some(prefix) => (prefix, 1_000usize),
        None => (token, 1usize),
    };
    let value: usize = digits
        .parse()
        .unwrap_or_else(|_| panic!("invalid benchmark tier token '{token}'"));
    assert!(
        value > 0,
        "benchmark tier token must be positive: '{token}'"
    );
    value * multiplier
}

fn grid_for_target_2d(target_dof: usize) -> (usize, usize) {
    let target_cells = (target_dof as f64 / 2.0).max(1.0);
    let estimate = (target_cells.sqrt().round() as usize)
        .saturating_sub(1)
        .max(1);
    let mut best = estimate;
    let mut best_diff = usize::MAX;
    for n in estimate.saturating_sub(1)..=estimate + 1 {
        if n == 0 {
            continue;
        }
        let cells = n * n;
        let dof = 2 * (cells + 2 * n + 1);
        let diff = dof.abs_diff(target_dof);
        if diff < best_diff {
            best = n;
            best_diff = diff;
        }
    }
    (best, best)
}

fn grid_for_target_3d(target_dof: usize) -> (usize, usize, usize) {
    let target_cells = (target_dof as f64 / 3.0).max(1.0);
    let estimate = (target_cells.cbrt().round() as usize)
        .saturating_sub(1)
        .max(1);
    let mut best = estimate;
    let mut best_diff = usize::MAX;
    for n in estimate.saturating_sub(1)..=estimate + 1 {
        if n == 0 {
            continue;
        }
        let nodes = n + 1;
        let dof = 3 * nodes * nodes * nodes;
        let diff = dof.abs_diff(target_dof);
        if diff < best_diff {
            best = n;
            best_diff = diff;
        }
    }
    (best, best, best)
}

fn parse_2d_grid(rest: &str) -> Option<(usize, usize)> {
    let (nx, ny) = rest.split_once('x')?;
    let nx: usize = nx.parse().ok()?;
    let ny: usize = ny.parse().ok()?;
    (nx > 0 && ny > 0).then_some((nx, ny))
}

fn parse_3d_grid(rest: &str) -> Option<(usize, usize, usize)> {
    let mut parts = rest.split('x');
    let nx: usize = parts.next()?.parse().ok()?;
    let ny: usize = parts.next()?.parse().ok()?;
    let nz: usize = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    (nx > 0 && ny > 0 && nz > 0).then_some((nx, ny, nz))
}

fn parse_tiers(raw: &str) -> Vec<GridCase> {
    let mut cases = Vec::new();
    for token in raw.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if let Some(rest) = token.strip_prefix("2d:") {
            let (nx, ny) = parse_2d_grid(rest).unwrap_or_else(|| {
                panic!("invalid 2D grid token '{token}', expected 2d:<nx>x<ny>")
            });
            cases.push(GridCase {
                tier: token.to_string(),
                dim: 2,
                nx,
                ny,
                nz: 0,
            });
        } else if let Some(rest) = token.strip_prefix("3d:") {
            let (nx, ny, nz) = parse_3d_grid(rest).unwrap_or_else(|| {
                panic!("invalid 3D grid token '{token}', expected 3d:<nx>x<ny>x<nz>")
            });
            cases.push(GridCase {
                tier: token.to_string(),
                dim: 3,
                nx,
                ny,
                nz,
            });
        } else {
            let target = parse_target_dof(token);
            let (nx2, ny2) = grid_for_target_2d(target);
            cases.push(GridCase {
                tier: token.to_string(),
                dim: 2,
                nx: nx2,
                ny: ny2,
                nz: 0,
            });
            let (nx3, ny3, nz3) = grid_for_target_3d(target);
            cases.push(GridCase {
                tier: token.to_string(),
                dim: 3,
                nx: nx3,
                ny: ny3,
                nz: nz3,
            });
        }
    }
    assert!(!cases.is_empty(), "no benchmark tiers were selected");
    cases
}

fn parse_modes(raw: &str) -> Vec<Mode> {
    let mut modes = Vec::new();
    for token in raw.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let parsed = match token {
            "serial" => vec![Mode::Serial],
            "parallel" => vec![Mode::Parallel],
            "symbolic-reuse" => vec![Mode::SymbolicReuse],
            "all" => vec![Mode::Serial, Mode::Parallel, Mode::SymbolicReuse],
            other => panic!("invalid benchmark mode '{other}'"),
        };
        for mode in parsed {
            if !modes.contains(&mode) {
                modes.push(mode);
            }
        }
    }
    assert!(!modes.is_empty(), "no benchmark modes were selected");
    modes
}

fn env_string(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_skip(name: &str) -> bool {
    std::env::var(name)
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes"
            )
        })
        .unwrap_or(false)
}

fn lowest_tier_label(cases: &[GridCase]) -> String {
    cases
        .iter()
        .min_by_key(|case| case.estimated_total_dof())
        .map(|case| case.tier.clone())
        .unwrap_or_else(|| "10k".to_string())
}

fn unique_tier_labels(cases: &[GridCase]) -> String {
    let mut labels: Vec<&str> = Vec::new();
    for case in cases {
        if !labels.contains(&case.tier.as_str()) {
            labels.push(case.tier.as_str());
        }
    }
    labels.join(",")
}

fn select_subset(cases: &[GridCase], env_name: &str, default_label: &str) -> Vec<GridCase> {
    let raw = env_string(env_name).unwrap_or_else(|| default_label.to_string());
    let allowed: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect();
    let selected: Vec<GridCase> = cases
        .iter()
        .filter(|case| allowed.contains(&case.tier.as_str()))
        .cloned()
        .collect();
    assert!(
        !selected.is_empty(),
        "environment {env_name}='{raw}' did not match any selected tier labels"
    );
    selected
}

fn elapsed_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1.0e3
}

fn linear_setup(
    mesh: &Mesh,
) -> (
    LinearElastic,
    Vec<(usize, usize, f64)>,
    Vec<SurfaceTraction>,
) {
    let kind = if mesh.dim == 2 {
        ElasticityKind::PlaneStress
    } else {
        ElasticityKind::ThreeDimensional
    };
    let material = LinearElastic::new(LINEAR_E, LINEAR_NU, kind).expect("valid linear material");

    let mut dirichlet = Vec::new();
    if mesh.dim == 2 {
        for (node, p) in mesh.nodes.iter().enumerate() {
            if p[0].abs() < 1e-12 {
                dirichlet.push((node, 0, 0.0));
                if p[1].abs() < 1e-12 {
                    dirichlet.push((node, 1, 0.0));
                }
            }
        }
    } else {
        for (node, p) in mesh.nodes.iter().enumerate() {
            if p[0].abs() < 1e-12 {
                dirichlet.push((node, 0, 0.0));
                if p[1].abs() < 1e-12 {
                    dirichlet.push((node, 1, 0.0));
                    if p[2].abs() < 1e-12 {
                        dirichlet.push((node, 2, 0.0));
                    }
                }
            }
        }
    }

    let tractions = vec![SurfaceTraction {
        physical_name_or_tag: "right".to_string(),
        traction: [LINEAR_TRACTION, 0.0, 0.0],
    }];
    (material, dirichlet, tractions)
}

fn affine_dirichlet(mesh: &Mesh, strain_2d: [f64; 3], strain_3d: [f64; 6]) -> Vec<DirichletSpec> {
    let mut specs = Vec::new();
    for (node, p) in mesh.nodes.iter().enumerate() {
        let on_boundary = if mesh.dim == 2 {
            p[0].abs() < 1e-12
                || (p[0] - 1.0).abs() < 1e-12
                || p[1].abs() < 1e-12
                || (p[1] - 1.0).abs() < 1e-12
        } else {
            p[0].abs() < 1e-12
                || (p[0] - 1.0).abs() < 1e-12
                || p[1].abs() < 1e-12
                || (p[1] - 1.0).abs() < 1e-12
                || p[2].abs() < 1e-12
                || (p[2] - 1.0).abs() < 1e-12
        };
        if !on_boundary {
            continue;
        }
        let displacement = if mesh.dim == 2 {
            [
                strain_2d[0] * p[0] + 0.5 * strain_2d[2] * p[1],
                strain_2d[1] * p[1] + 0.5 * strain_2d[2] * p[0],
                0.0,
            ]
        } else {
            [
                strain_3d[0] * p[0] + 0.5 * strain_3d[3] * p[1] + 0.5 * strain_3d[5] * p[2],
                strain_3d[1] * p[1] + 0.5 * strain_3d[3] * p[0] + 0.5 * strain_3d[4] * p[2],
                strain_3d[2] * p[2] + 0.5 * strain_3d[4] * p[1] + 0.5 * strain_3d[5] * p[0],
            ]
        };
        for (comp, &value) in displacement.iter().enumerate().take(mesh.dim) {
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

fn nonlinear_config(mesh: &Mesh) -> CaseConfig {
    let kind = if mesh.dim == 2 {
        ElasticityKind::PlaneStrain
    } else {
        ElasticityKind::ThreeDimensional
    };
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: MaterialSpec {
            model: MaterialModel::J2Plasticity,
            youngs_modulus: NONLINEAR_E,
            poisson_ratio: NONLINEAR_NU,
            kind,
            yield_stress: Some(NONLINEAR_YIELD),
            hardening_modulus: Some(NONLINEAR_HARDENING),
        },
        dirichlet: affine_dirichlet(
            mesh,
            [0.012, -0.002, 0.003],
            [0.012, -0.002, -0.002, 0.003, 0.0, 0.0],
        ),
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear: Some(NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        }),
        fracture: None,
        shell: None,
        contact: None,
    }
}

fn phase_field_config(mesh: &Mesh) -> CaseConfig {
    let kind = if mesh.dim == 2 {
        ElasticityKind::PlaneStrain
    } else {
        ElasticityKind::ThreeDimensional
    };
    CaseConfig {
        mesh_path: "unused.msh".into(),
        material: MaterialSpec {
            model: MaterialModel::LinearElastic,
            youngs_modulus: PHASE_FIELD_E,
            poisson_ratio: PHASE_FIELD_NU,
            kind,
            yield_stress: None,
            hardening_modulus: None,
        },
        dirichlet: affine_dirichlet(
            mesh,
            [0.002, -0.0005, 0.0],
            [0.002, -0.0005, -0.0005, 0.0, 0.0, 0.0],
        ),
        surface_tractions: Vec::new(),
        nodal_forces: Vec::new(),
        body_force: [0.0, 0.0, 0.0],
        output_vtu: None,
        output_json: None,
        nonlinear: Some(NonlinearConfig {
            initial_increment: 0.25,
            ..NonlinearConfig::default()
        }),
        fracture: Some(FractureConfig {
            model: FractureModel::PhaseFieldAT2,
            critical_energy_release_rate: PHASE_FIELD_GC,
            length_scale: PHASE_FIELD_LENGTH_SCALE,
            residual_stiffness: PHASE_FIELD_RESIDUAL_STIFFNESS,
            initial_crack_group: None,
            damage_tolerance: PHASE_FIELD_DAMAGE_TOLERANCE,
        }),
        shell: None,
        contact: None,
    }
}

fn run_linear_case(mesh: &Mesh, case: &GridCase, mode: Mode) {
    // Linear assembly uses the deterministic lower-triangle CSR pattern with
    // per-element contributions merged in element order. `serial` runs the
    // serial reference loops; `parallel` / `symbolic-reuse` use rayon for
    // independent element assembly (thread count from rayon defaults /
    // RAYON_NUM_THREADS). Symbolic-reuse mode warms the reusable SPD handle once
    // before timing a cached-symbolic re-solve.
    let (material, dirichlet, tractions) = linear_setup(mesh);

    let assembly_start = Instant::now();
    let assembled = assemble_free_system_with_parallelism(
        mesh,
        &material,
        &dirichlet,
        &[],
        &tractions,
        [0.0, 0.0, 0.0],
        mode.parallelism(),
        None,
    )
    .expect("linear benchmark assembly failed");
    let assembly_time = assembly_start.elapsed();

    let lower_entries = assembled.matrix.pattern().nnz();
    let lower_nnz = assembled
        .matrix
        .values()
        .iter()
        .filter(|&&value| value != 0.0)
        .count();
    let diagonal_nnz = assembled
        .matrix
        .iter_lower()
        .filter(|&(row, col, value)| row == col && value != 0.0)
        .count();
    let symmetric_nnz = 2 * lower_nnz - diagonal_nnz;

    let mut solver = SpdSolver::new();
    let (solution, timings) = if mode == Mode::SymbolicReuse {
        let _ = solver
            .solve(&assembled.matrix, &assembled.b_free)
            .expect("linear benchmark warm-up solve failed");
        solver
            .solve_timed(&assembled.matrix, &assembled.b_free)
            .expect("linear benchmark reused-symbolic solve failed")
    } else {
        solver
            .solve_timed(&assembled.matrix, &assembled.b_free)
            .expect("linear benchmark solve failed")
    };
    let solution_norm = solution
        .iter()
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();

    println!(
        "[linear] dim={} element={} tier={} mode={} grid={} nodes={} elements={} total_dof={} free_dof={} lower_entries={} lower_nnz={} symmetric_nnz={} assembly_ms={:.3} sparse_build_ms={:.3} symbolic_ms={:.3} numeric_ms={:.3} solve_ms={:.3} residual_check_ms={:.3} solver_total_ms={:.3} total_ms={:.3} relative_residual={:.3e} u_l2={:.6e}",
        case.dim,
        case.element_name(),
        case.tier,
        mode.label(),
        case.grid_label(),
        mesh.nodes.len(),
        mesh.domain_cells().len(),
        assembled.dof_map.n_total,
        assembled.dof_map.n_free,
        lower_entries,
        lower_nnz,
        symmetric_nnz,
        elapsed_ms(assembly_time),
        elapsed_ms(timings.sparse_build),
        elapsed_ms(timings.symbolic),
        elapsed_ms(timings.numeric),
        elapsed_ms(timings.solve),
        elapsed_ms(timings.residual_check),
        elapsed_ms(timings.total),
        elapsed_ms(assembly_time) + elapsed_ms(timings.total),
        timings.relative_residual,
        solution_norm,
    );
}

fn run_nonlinear_case(mesh: &Mesh, case: &GridCase, mode: Mode) {
    let cfg = nonlinear_config(mesh);
    let start = Instant::now();
    let result = NonlinearStaticAnalysis::solve_with_parallelism(mesh, &cfg, mode.parallelism())
        .expect("nonlinear benchmark solve failed");
    let total = start.elapsed();
    let total_ms = elapsed_ms(total);
    let iterations = result.n_newton_iterations;
    let ms_per_iteration = if iterations > 0 {
        total_ms / iterations as f64
    } else {
        0.0
    };

    println!(
        "[nonlinear] dim={} element={} tier={} mode={} material=J2 grid={} nodes={} elements={} total_dof={} free_dof={} load_steps={} newton_iterations={} cutbacks={} time_ms={:.3} ms_per_iteration={:.3} relative_residual={:.3e}",
        case.dim,
        case.element_name(),
        case.tier,
        mode.label(),
        case.grid_label(),
        result.report.n_nodes,
        result.report.n_elements,
        result.report.n_total_dof,
        result.report.n_free_dof,
        result.load_steps.len(),
        iterations,
        result.n_cutbacks,
        total_ms,
        ms_per_iteration,
        result.report.relative_residual,
    );
}

fn run_phase_field_case(mesh: &Mesh, case: &GridCase, mode: Mode) {
    let cfg = phase_field_config(mesh);
    let start = Instant::now();
    let result = PhaseFieldStaticAnalysis::solve_with_parallelism(mesh, &cfg, mode.parallelism())
        .expect("phase-field benchmark solve failed");
    let total = start.elapsed();
    let total_ms = elapsed_ms(total);
    let staggers = result.n_staggers;
    let ms_per_stagger = if staggers > 0 {
        total_ms / staggers as f64
    } else {
        0.0
    };
    let max_damage = result.nodal_damage.iter().copied().fold(0.0_f64, f64::max);

    println!(
        "[phase-field] dim={} element={} tier={} mode={} grid={} nodes={} elements={} total_dof={} free_dof={} load_steps={} staggers={} cutbacks={} time_ms={:.3} ms_per_stagger={:.3} relative_residual={:.3e} max_damage={:.6e}",
        case.dim,
        case.element_name(),
        case.tier,
        mode.label(),
        case.grid_label(),
        result.report.n_nodes,
        result.report.n_elements,
        result.report.n_total_dof,
        result.report.n_free_dof,
        result.load_steps.len(),
        staggers,
        result.n_cutbacks,
        total_ms,
        ms_per_stagger,
        result.report.relative_residual,
        max_damage,
    );
}

#[test]
#[ignore = "opt-in release-mode core benchmark; run with: cargo test --release --lib benchmark -- --ignored --nocapture"]
fn core_benchmark() {
    let tier_raw = env_string("RUST_FEM_BENCH_TIERS").unwrap_or_else(|| "10k,100k".to_string());
    let mode_raw = env_string("RUST_FEM_BENCH_MODES").unwrap_or_else(|| "serial".to_string());
    let cases = parse_tiers(&tier_raw);
    let modes = parse_modes(&mode_raw);
    let lowest_tier = lowest_tier_label(&cases);
    let nonlinear_cases = select_subset(&cases, "RUST_FEM_BENCH_NONLINEAR_TIERS", &lowest_tier);
    let phase_field_cases = select_subset(&cases, "RUST_FEM_BENCH_PHASE_FIELD_TIERS", &lowest_tier);

    println!("=== rust-fem Phase 4A core benchmark (release build) ===");
    println!(
        "tiers={} modes={} nonlinear_tiers={} phase_field_tiers={}",
        unique_tier_labels(&cases),
        modes
            .iter()
            .map(|mode| mode.label())
            .collect::<Vec<_>>()
            .join(","),
        unique_tier_labels(&nonlinear_cases),
        unique_tier_labels(&phase_field_cases),
    );
    println!(
        "rayon_threads={} (follows rayon defaults / RAYON_NUM_THREADS)",
        rayon::current_num_threads()
    );
    if modes.iter().any(|mode| *mode != Mode::Serial) {
        println!(
            "note: serial mode runs serial element/Gauss assembly and residual/tangent loops; parallel mode uses rayon with deterministic element-order merging; symbolic-reuse mode times a cached-symbolic linear re-solve after one warm-up solve"
        );
    }

    for case in &cases {
        let mesh = case.mesh();
        for &mode in &modes {
            run_linear_case(&mesh, case, mode);
        }
    }

    if !env_skip("RUST_FEM_BENCH_SKIP_NONLINEAR") {
        for case in &nonlinear_cases {
            let mesh = case.mesh();
            for &mode in &modes {
                run_nonlinear_case(&mesh, case, mode);
            }
        }
    }

    if !env_skip("RUST_FEM_BENCH_SKIP_PHASE_FIELD") {
        for case in &phase_field_cases {
            let mesh = case.mesh();
            for &mode in &modes {
                run_phase_field_case(&mesh, case, mode);
            }
        }
    }
}
