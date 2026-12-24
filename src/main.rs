use std::path::PathBuf;

use rust_fem::analysis::LinearStaticAnalysis;
use rust_fem::error::{FemError, FemResult};
use rust_fem::io::CaseConfig;
use rust_fem::mesh::read_gmsh_22;

fn run_cli(case_path: PathBuf) -> FemResult<()> {
    let cfg = CaseConfig::from_file(&case_path)?;
    let mesh = read_gmsh_22(&cfg.mesh_path)?;
    let (_res, report) = LinearStaticAnalysis::run(&mesh, &cfg)?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| FemError::Config(format!("failed to serialize report: {e}")))?;
    println!("{json}");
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
