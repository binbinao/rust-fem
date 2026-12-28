use std::path::PathBuf;

use rust_fem::analysis::{LinearStaticAnalysis, NonlinearStaticAnalysis};
use rust_fem::error::{FemError, FemResult};
use rust_fem::io::CaseConfig;
use rust_fem::material::ResolvedMaterial;
use rust_fem::mesh::read_gmsh_22;

fn run_cli(case_path: PathBuf) -> FemResult<()> {
    let cfg = CaseConfig::from_file(&case_path)?;
    let mesh = read_gmsh_22(&cfg.mesh_path)?;
    match cfg.resolved_material()? {
        ResolvedMaterial::LinearElastic(_) => {
            if cfg.nonlinear.is_some() {
                return Err(FemError::Config(
                    "nonlinear configuration block is not applicable to LinearElastic material"
                        .into(),
                ));
            }
            let (_res, report) = LinearStaticAnalysis::run(&mesh, &cfg)?;
            let json = serde_json::to_string_pretty(&report)
                .map_err(|e| FemError::Config(format!("failed to serialize report: {e}")))?;
            println!("{json}");
        }
        ResolvedMaterial::J2Plasticity(_) | ResolvedMaterial::NeoHookean(_) => {
            let result = NonlinearStaticAnalysis::run(&mesh, &cfg)?;
            let report = result.cli_report();
            let json = serde_json::to_string_pretty(&report)
                .map_err(|e| FemError::Config(format!("failed to serialize report: {e}")))?;
            println!("{json}");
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
