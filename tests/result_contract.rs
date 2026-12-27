mod common;

use std::path::PathBuf;

use approx::assert_relative_eq;
use rust_fem::analysis::LinearStaticAnalysis;
use rust_fem::io::{CaseConfig, write_json_result, write_vtu_result};
use rust_fem::mesh::read_gmsh_22;

fn cantilever_case() -> (rust_fem::mesh::Mesh, CaseConfig) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/cantilever_q4");
    let case_path = dir.join("case.json");
    let cfg = CaseConfig::from_file(&case_path).unwrap();
    let mesh = read_gmsh_22(&cfg.mesh_path).unwrap();
    (mesh, cfg)
}

#[test]
fn solve_is_pure_and_returns_complete_analysis_result() {
    let (mesh, mut cfg) = cantilever_case();
    let dir = common::temp_dir("solve-purity");
    cfg.output_vtu = Some(dir.join("must_not_exist.vtu"));
    cfg.output_json = Some(dir.join("must_not_exist.json"));

    let result = LinearStaticAnalysis::solve(&mesh, &cfg).unwrap();

    assert_eq!(result.report.n_nodes, mesh.nodes.len());
    assert_eq!(result.report.n_elements, mesh.domain_cells().len());
    assert_eq!(result.report.n_total_dof, mesh.nodes.len() * mesh.dim);
    assert_eq!(result.u_full.len(), mesh.nodes.len() * mesh.dim);
    assert_eq!(result.reaction_forces.len(), mesh.nodes.len() * mesh.dim);
    assert_eq!(result.nodal_von_mises.len(), mesh.nodes.len());
    assert!(result.u_full.iter().all(|v| v.is_finite()));
    assert!(result.reaction_forces.iter().all(|v| v.is_finite()));
    assert!(result.nodal_von_mises.iter().all(|v| v.is_finite()));
    assert!(
        result.nodal_von_mises.iter().any(|&v| v > 0.0),
        "nodal von Mises must be computed even without output paths"
    );
    assert!(!cfg.output_vtu.as_ref().unwrap().exists());
    assert!(!cfg.output_json.as_ref().unwrap().exists());

    let _ = std::fs::remove_dir_all(&dir);
}

fn vtu_data_array(text: &str, name: &str) -> Vec<f64> {
    let marker = format!("Name=\"{name}\"");
    let array_start = text.find(&marker).expect("VTU array present");
    let content_start = text[array_start..]
        .find('>')
        .map(|i| array_start + i + 1)
        .unwrap();
    let content_end = text[content_start..]
        .find("</DataArray>")
        .map(|i| content_start + i)
        .unwrap();
    text[content_start..content_end]
        .split_whitespace()
        .map(|s| s.parse::<f64>().unwrap())
        .collect()
}

#[test]
fn result_helpers_cross_validate_vtu_json_and_run_compatibility() {
    let (mesh, mut cfg) = cantilever_case();
    let result = LinearStaticAnalysis::solve(&mesh, &cfg).unwrap();

    let dir = common::temp_dir("result-helpers");
    let vtu_path = dir.join("nested/result.vtu");
    let json_path = dir.join("nested/result.json");

    write_vtu_result(&vtu_path, &mesh, &result).unwrap();
    write_json_result(&json_path, &result).unwrap();

    let exported: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    let u_json: Vec<f64> = exported["u_full"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert_eq!(u_json.len(), result.u_full.len());
    for (a, b) in u_json.iter().zip(result.u_full.iter()) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    for (a, b) in exported["reaction_sum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .zip(result.report.reaction_sum.iter())
    {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-6);
    }
    assert_eq!(
        exported["n_free_dof"].as_u64().unwrap() as usize,
        result.report.n_free_dof
    );

    let vtu_text = std::fs::read_to_string(&vtu_path).unwrap();
    let vtk_displacement = vtu_data_array(&vtu_text, "Displacement");
    assert_eq!(vtk_displacement.len(), mesh.nodes.len() * 3);
    for node in 0..mesh.nodes.len() {
        for comp in 0..mesh.dim {
            assert_relative_eq!(
                vtk_displacement[node * 3 + comp],
                result.u_full[node * mesh.dim + comp],
                max_relative = 1e-14,
                epsilon = 1e-30
            );
        }
        if mesh.dim < 3 {
            assert_relative_eq!(vtk_displacement[node * 3 + 2], 0.0, epsilon = 1e-30);
        }
    }
    let vtk_von_mises = vtu_data_array(&vtu_text, "NodalVonMises");
    assert_eq!(vtk_von_mises.len(), result.nodal_von_mises.len());
    for (a, b) in vtk_von_mises.iter().zip(result.nodal_von_mises.iter()) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }

    // The VTU helper must consume AnalysisResult::nodal_von_mises verbatim, not recompute it.
    let mut sentinel = result.clone();
    sentinel.nodal_von_mises = vec![12345.0; mesh.nodes.len()];
    let sentinel_path = dir.join("sentinel.vtu");
    write_vtu_result(&sentinel_path, &mesh, &sentinel).unwrap();
    let sentinel_text = std::fs::read_to_string(&sentinel_path).unwrap();
    let sentinel_values = vtu_data_array(&sentinel_text, "NodalVonMises");
    assert_eq!(sentinel_values.len(), mesh.nodes.len());
    for value in sentinel_values {
        assert_relative_eq!(value, 12345.0, max_relative = 1e-14);
    }

    // Compatibility wrapper: run() writes the same result through the helpers.
    let run_vtu = dir.join("run/result.vtu");
    let run_json = dir.join("run/result.json");
    cfg.output_vtu = Some(run_vtu.clone());
    cfg.output_json = Some(run_json.clone());
    let (system_result, report) = LinearStaticAnalysis::run(&mesh, &cfg).unwrap();
    assert_eq!(report.n_nodes, result.report.n_nodes);
    assert_eq!(report.n_elements, result.report.n_elements);
    assert_eq!(report.n_total_dof, result.report.n_total_dof);
    assert_eq!(report.n_free_dof, result.report.n_free_dof);
    assert_relative_eq!(
        report.relative_residual,
        result.report.relative_residual,
        max_relative = 1e-14,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        report.equilibrium_rel_error,
        result.report.equilibrium_rel_error,
        max_relative = 1e-14,
        epsilon = 1e-12
    );
    assert_relative_eq!(
        report.max_displacement_norm,
        result.report.max_displacement_norm,
        max_relative = 1e-14,
        epsilon = 1e-30
    );
    for (a, b) in report
        .reaction_sum
        .iter()
        .zip(result.report.reaction_sum.iter())
    {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-6);
    }
    assert_eq!(system_result.u_full.len(), result.u_full.len());
    for (a, b) in system_result.u_full.iter().zip(result.u_full.iter()) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    assert_eq!(
        system_result.reaction_forces.len(),
        result.reaction_forces.len()
    );
    for (a, b) in system_result
        .reaction_forces
        .iter()
        .zip(result.reaction_forces.iter())
    {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }
    assert!(run_vtu.exists());
    assert!(run_json.exists());
    let run_vtu_text = std::fs::read_to_string(&run_vtu).unwrap();
    let run_von_mises = vtu_data_array(&run_vtu_text, "NodalVonMises");
    assert_eq!(run_von_mises.len(), result.nodal_von_mises.len());
    for (a, b) in run_von_mises.iter().zip(result.nodal_von_mises.iter()) {
        assert_relative_eq!(a, b, max_relative = 1e-14, epsilon = 1e-30);
    }

    let _ = std::fs::remove_dir_all(&dir);
}
