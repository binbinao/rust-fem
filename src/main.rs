use std::path::PathBuf;

use rust_fem::analysis::{
    LinearStaticAnalysis, NonlinearStaticAnalysis, PhaseFieldStaticAnalysis, ShellStaticAnalysis,
};
use rust_fem::error::{FemError, FemResult};
use rust_fem::io::CaseConfig;
use rust_fem::material::{ElasticityKind, ResolvedMaterial};
use rust_fem::mesh::read_gmsh_22;
use rust_fem::validation::validate;

fn print_report<T: serde::Serialize>(report: &T) -> FemResult<()> {
    let json = serde_json::to_string_pretty(report)
        .map_err(|e| FemError::Config(format!("failed to serialize report: {e}")))?;
    println!("{json}");
    Ok(())
}

fn run_cli(case_path: PathBuf) -> FemResult<()> {
    let cfg = CaseConfig::from_file(&case_path)?;
    let mesh = read_gmsh_22(&cfg.mesh_path)?;
    if cfg.material.kind == ElasticityKind::Shell || cfg.shell.is_some() {
        let result = ShellStaticAnalysis::run(&mesh, &cfg)?;
        let shell = cfg
            .shell
            .ok_or_else(|| FemError::Config("shell configuration block is required".into()))?;
        return print_report(&result.cli_report(&shell));
    }
    if cfg.fracture.is_some() {
        let issues = validate(&mesh, &cfg);
        if !issues.is_empty() {
            let details = issues
                .iter()
                .map(|issue| format!("{}: {}", issue.code, issue.message))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(FemError::Config(format!(
                "phase-field case validation failed: {details}"
            )));
        }
        let result = PhaseFieldStaticAnalysis::run(&mesh, &cfg)?;
        return print_report(&result.cli_report());
    }
    if cfg.contact.is_some() {
        let issues = validate(&mesh, &cfg);
        if !issues.is_empty() {
            let details = issues
                .iter()
                .map(|issue| format!("{}: {}", issue.code, issue.message))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(FemError::Config(format!(
                "contact case validation failed: {details}"
            )));
        }
        // LinearElastic and J2Plasticity contact cases share the load-stepped
        // active-set contact Newton path; unsupported materials/models are
        // rejected by validation above.
        let result = NonlinearStaticAnalysis::run(&mesh, &cfg)?;
        let report = result.cli_report();
        print_report(&report)?;
        return Ok(());
    }
    match cfg.resolved_material()? {
        ResolvedMaterial::LinearElastic(_) => {
            if cfg.nonlinear.is_some() {
                return Err(FemError::Config(
                    "nonlinear configuration block is not applicable to LinearElastic material"
                        .into(),
                ));
            }
            let (_res, report) = LinearStaticAnalysis::run(&mesh, &cfg)?;
            print_report(&report)?;
        }
        ResolvedMaterial::J2Plasticity(_) | ResolvedMaterial::NeoHookean(_) => {
            let result = NonlinearStaticAnalysis::run(&mesh, &cfg)?;
            let report = result.cli_report();
            print_report(&report)?;
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 1 {
        eprintln!("usage: rust-fem <case.json>");
        std::process::exit(2);
    }
    if let Err(err) = run_cli(PathBuf::from(&args[0])) {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
