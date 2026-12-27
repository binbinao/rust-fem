use std::path::Path;

use serde::Serialize;

use crate::analysis::AnalysisResult;
use crate::error::FemError;
use crate::io::vtu::write_vtu;
use crate::mesh::Mesh;

/// Write an ASCII VTU file from an [`AnalysisResult`], reusing its computed
/// nodal von Mises values instead of recomputing stress averages.
pub fn write_vtu_result(path: &Path, mesh: &Mesh, result: &AnalysisResult) -> Result<(), FemError> {
    write_vtu(path, mesh, &result.u_full, Some(&result.nodal_von_mises))
}

/// Write the CLI-compatible nodal displacement JSON export from an [`AnalysisResult`].
///
/// Payload shape (preserved from the pre-`AnalysisResult` CLI contract):
/// `{ "u_full": [...], "reaction_sum": [...], "n_free_dof": ... }`.
pub fn write_json_result(path: &Path, result: &AnalysisResult) -> Result<(), FemError> {
    #[derive(Serialize)]
    struct JsonResultExport<'a> {
        u_full: &'a [f64],
        reaction_sum: [f64; 3],
        n_free_dof: usize,
    }

    let payload = JsonResultExport {
        u_full: &result.u_full,
        reaction_sum: result.report.reaction_sum,
        n_free_dof: result.report.n_free_dof,
    };
    let text = serde_json::to_string_pretty(&payload)
        .map_err(|e| FemError::Config(format!("failed to serialize result JSON: {e}")))?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text).map_err(|e| {
        FemError::Io(std::io::Error::new(
            e.kind(),
            format!("failed to write '{}': {e}", path.display()),
        ))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::AnalysisReport;

    fn sample_result(n_nodes: usize, dim: usize) -> AnalysisResult {
        AnalysisResult {
            report: AnalysisReport {
                n_nodes,
                n_elements: 1,
                n_total_dof: n_nodes * dim,
                n_free_dof: n_nodes * dim,
                relative_residual: 0.0,
                equilibrium_rel_error: 0.0,
                max_displacement_norm: 1.0,
                reaction_sum: [0.0; 3],
            },
            u_full: vec![0.25; n_nodes * dim],
            reaction_forces: vec![0.0; n_nodes * dim],
            nodal_von_mises: vec![2.5; n_nodes],
        }
    }

    #[test]
    fn json_result_helper_preserves_export_contract() {
        let path = std::env::temp_dir().join(format!(
            "rust-fem-json-result-unit-{}.json",
            std::process::id()
        ));
        let result = sample_result(2, 2);
        write_json_result(&path, &result).unwrap();
        let exported: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(exported["u_full"].as_array().unwrap().len(), 4);
        assert_eq!(exported["n_free_dof"].as_u64().unwrap(), 4);
        assert!(exported["reaction_sum"].is_array());
        let _ = std::fs::remove_file(&path);
    }
}
