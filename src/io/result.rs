use std::path::Path;

use serde::Serialize;

use crate::analysis::{
    AnalysisResult, ContactSummary, NonlinearAnalysisResult, PhaseFieldAnalysisResult,
    ShellAnalysisResult,
};
use crate::error::FemError;
use crate::io::config::ShellConfig;
use crate::io::fs::write_text_file;
use crate::io::vtu::{
    write_shell_vtu, write_vtu, write_vtu_with_contact_pressure, write_vtu_with_damage,
};
use crate::mesh::Mesh;

/// Write an ASCII VTU file from an [`AnalysisResult`], reusing its computed
/// nodal von Mises values instead of recomputing stress averages.
pub fn write_vtu_result(path: &Path, mesh: &Mesh, result: &AnalysisResult) -> Result<(), FemError> {
    write_vtu(path, mesh, &result.u_full, Some(&result.nodal_von_mises))
}

/// Write an ASCII VTU file from a [`NonlinearAnalysisResult`], including
/// `EquivalentPlasticStrain` when the material model provides it and
/// `ContactPressure` when the result carries contact diagnostics.
///
/// Non-contact results pass `None` for contact pressure, preserving the exact
/// Phase 1–3 VTU output.
pub fn write_nonlinear_vtu_result(
    path: &Path,
    mesh: &Mesh,
    result: &NonlinearAnalysisResult,
) -> Result<(), FemError> {
    write_vtu_with_contact_pressure(
        path,
        mesh,
        &result.u_full,
        Some(&result.nodal_von_mises),
        result.nodal_equivalent_plastic_strain.as_deref(),
        result.nodal_contact_pressure.as_deref(),
    )
}

/// Write an ASCII VTU file from a [`PhaseFieldAnalysisResult`], including the
/// final-step `Displacement`, `NodalVonMises` and `Damage` point fields.
pub fn write_phase_field_vtu_result(
    path: &Path,
    mesh: &Mesh,
    result: &PhaseFieldAnalysisResult,
) -> Result<(), FemError> {
    write_vtu_with_damage(
        path,
        mesh,
        &result.u_full,
        Some(&result.nodal_von_mises),
        &result.nodal_damage,
    )
}

/// Write an ASCII VTU file from a [`ShellAnalysisResult`], emitting
/// 3-component `Displacement` and `Rotation` point data only.
pub fn write_shell_vtu_result(
    path: &Path,
    mesh: &Mesh,
    result: &ShellAnalysisResult,
) -> Result<(), FemError> {
    result.validate_contract()?;
    if result.report.n_nodes != mesh.nodes.len() {
        return Err(FemError::Config(format!(
            "shell result n_nodes ({}) does not match mesh nodes ({})",
            result.report.n_nodes,
            mesh.nodes.len()
        )));
    }
    write_shell_vtu(path, mesh, &result.u_full)
}

/// Write the CLI-compatible JSON export from a [`ShellAnalysisResult`].
///
/// Payload shape: `{ "u_full": [...], "reaction_sum": [...],
/// "n_free_dof": ..., "shell": { "n_elements": ..., "n_nodes": ...,
/// "n_total_dof": ..., "dof_per_node": 6, "thickness": ..., "pressure": ... } }`.
pub fn write_shell_json_result(
    path: &Path,
    result: &ShellAnalysisResult,
    shell: &ShellConfig,
) -> Result<(), FemError> {
    result.validate_contract()?;
    let metadata = ShellJsonMetadata {
        n_elements: result.report.n_elements,
        n_nodes: result.report.n_nodes,
        n_total_dof: result.report.n_total_dof,
        dof_per_node: ShellAnalysisResult::DOF_PER_NODE,
        thickness: shell.thickness,
        pressure: shell.pressure,
    };
    write_json_export(
        path,
        &result.u_full,
        result.report.reaction_sum,
        result.report.n_free_dof,
        JsonExportOptions {
            shell: Some(metadata),
            ..Default::default()
        },
    )
}

/// Write the CLI-compatible nodal JSON export from a [`PhaseFieldAnalysisResult`].
///
/// Payload shape: `{ "u_full": [...], "reaction_sum": [...],
/// "n_free_dof": ..., "nodal_damage": [...] }`.
pub fn write_phase_field_json_result(
    path: &Path,
    result: &PhaseFieldAnalysisResult,
) -> Result<(), FemError> {
    write_json_export(
        path,
        &result.u_full,
        result.report.reaction_sum,
        result.report.n_free_dof,
        JsonExportOptions {
            nodal_damage: Some(&result.nodal_damage),
            ..Default::default()
        },
    )
}

/// Write the CLI-compatible nodal displacement JSON export from an [`AnalysisResult`].
///
/// Payload shape (preserved from the pre-`AnalysisResult` CLI contract):
/// `{ "u_full": [...], "reaction_sum": [...], "n_free_dof": ... }`.
pub fn write_json_result(path: &Path, result: &AnalysisResult) -> Result<(), FemError> {
    write_json_export(
        path,
        &result.u_full,
        result.report.reaction_sum,
        result.report.n_free_dof,
        JsonExportOptions::default(),
    )
}

/// Write the CLI-compatible nodal JSON export from a [`NonlinearAnalysisResult`].
///
/// Preserves `u_full`, `reaction_sum`, and `n_free_dof`, and adds
/// `nodal_equivalent_plastic_strain` for J2 plasticity. When contact is
/// configured it also writes `nodal_contact_pressure` and the `contact`
/// summary (`n_contact_pairs`, final `n_active_contacts`, `max_penetration`,
/// and per-load-step `load_steps`). Both contact fields are omitted when absent,
/// leaving non-contact JSON output byte-for-byte unchanged.
pub fn write_nonlinear_json_result(
    path: &Path,
    result: &NonlinearAnalysisResult,
) -> Result<(), FemError> {
    write_json_export(
        path,
        &result.u_full,
        result.report.reaction_sum,
        result.report.n_free_dof,
        JsonExportOptions {
            nodal_equivalent_plastic_strain: result.nodal_equivalent_plastic_strain.as_deref(),
            nodal_contact_pressure: result.nodal_contact_pressure.as_deref(),
            contact: result.contact.as_ref(),
            ..Default::default()
        },
    )
}

#[derive(Debug, Clone, Copy, Serialize)]
struct ShellJsonMetadata {
    n_elements: usize,
    n_nodes: usize,
    n_total_dof: usize,
    dof_per_node: usize,
    thickness: f64,
    pressure: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct JsonExportOptions<'a> {
    nodal_equivalent_plastic_strain: Option<&'a [f64]>,
    nodal_contact_pressure: Option<&'a [f64]>,
    nodal_damage: Option<&'a [f64]>,
    shell: Option<ShellJsonMetadata>,
    contact: Option<&'a ContactSummary>,
}

fn write_json_export(
    path: &Path,
    u_full: &[f64],
    reaction_sum: [f64; 3],
    n_free_dof: usize,
    options: JsonExportOptions<'_>,
) -> Result<(), FemError> {
    #[derive(Serialize)]
    struct JsonResultExport<'a> {
        u_full: &'a [f64],
        reaction_sum: [f64; 3],
        n_free_dof: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        nodal_equivalent_plastic_strain: Option<&'a [f64]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        nodal_contact_pressure: Option<&'a [f64]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        nodal_damage: Option<&'a [f64]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        shell: Option<ShellJsonMetadata>,
        #[serde(skip_serializing_if = "Option::is_none")]
        contact: Option<&'a ContactSummary>,
    }

    let payload = JsonResultExport {
        u_full,
        reaction_sum,
        n_free_dof,
        nodal_equivalent_plastic_strain: options.nodal_equivalent_plastic_strain,
        nodal_contact_pressure: options.nodal_contact_pressure,
        nodal_damage: options.nodal_damage,
        shell: options.shell,
        contact: options.contact,
    };
    let text = serde_json::to_string_pretty(&payload)
        .map_err(|e| FemError::Config(format!("failed to serialize result JSON: {e}")))?;
    write_text_file(path, &text)?;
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
