//! CPU-side mesh view preparation run inside background jobs.
//!
//! Parsing/conversion, metrics, reference surface triangulation, and the CPU
//! picking BVH all complete before the render thread uploads GPU buffers.

use rust_fem::mesh::Mesh;

use crate::gpu_budget;
use crate::mesh_metrics::{self, MeshMetrics};
use crate::viewport::Scene;

pub(crate) struct PreparedMesh {
    pub mesh: Mesh,
    pub metrics: MeshMetrics,
    pub scene: Scene,
    pub warnings: Vec<String>,
}

pub(crate) fn prepare_mesh_view(mesh: Mesh, on_stage: &mut dyn FnMut(&str)) -> PreparedMesh {
    on_stage("Computing mesh metrics…");
    let metrics = mesh_metrics::mesh_metrics(&mesh);
    on_stage("Building picking index…");
    let scene = Scene::from_mesh(&mesh);
    let triangle_count = scene.render.triangle_indices.len() / 3;
    let warnings = gpu_budget::large_mesh_warnings(
        metrics.domain_element_count,
        mesh.nodes.len(),
        triangle_count,
    );
    PreparedMesh {
        mesh,
        metrics,
        scene,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use rust_fem::mesh::structured_quad;

    use super::*;

    #[test]
    fn preparation_emits_stage_text_and_builds_scene_and_metrics_once() {
        let mesh = structured_quad(2, 2, 2.0, 2.0, false);
        let mut stages = Vec::new();
        let prepared = prepare_mesh_view(mesh, &mut |stage| stages.push(stage.to_string()));
        assert_eq!(
            stages,
            vec!["Computing mesh metrics…", "Building picking index…"]
        );
        assert_eq!(prepared.metrics.domain_element_count, 4);
        assert_eq!(prepared.mesh.nodes.len(), 9);
        assert!(!prepared.scene.render.positions.is_empty());
        assert!(!prepared.scene.render.triangle_indices.is_empty());
        assert!(prepared.warnings.is_empty());
    }
}
