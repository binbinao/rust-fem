use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::FemError;
use crate::material::{ElasticityKind, LinearElastic};

fn default_zero3() -> [f64; 3] {
    [0.0, 0.0, 0.0]
}

#[derive(Debug, Clone, Deserialize)]
pub struct MaterialSpec {
    pub youngs_modulus: f64,
    pub poisson_ratio: f64,
    pub kind: ElasticityKind,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DirichletSpec {
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub node: Option<usize>,
    pub components: Vec<usize>,
    #[serde(default)]
    pub value: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SurfaceTractionSpec {
    pub group: String,
    pub traction: [f64; 3],
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodalForceSpec {
    pub node: usize,
    pub force: [f64; 3],
}

#[derive(Debug, Clone, Deserialize)]
pub struct CaseConfig {
    pub mesh_path: PathBuf,
    pub material: MaterialSpec,
    #[serde(default)]
    pub dirichlet: Vec<DirichletSpec>,
    #[serde(default)]
    pub surface_tractions: Vec<SurfaceTractionSpec>,
    #[serde(default)]
    pub nodal_forces: Vec<NodalForceSpec>,
    #[serde(default = "default_zero3")]
    pub body_force: [f64; 3],
    #[serde(default)]
    pub output_vtu: Option<PathBuf>,
    #[serde(default)]
    pub output_json: Option<PathBuf>,
}

impl CaseConfig {
    pub fn from_file(path: &Path) -> Result<Self, FemError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            FemError::Config(format!("failed to read config '{}': {e}", path.display()))
        })?;
        let mut cfg: Self = serde_json::from_str(&text)
            .map_err(|e| FemError::Config(format!("invalid JSON in '{}': {e}", path.display())))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        if cfg.mesh_path.is_relative() {
            cfg.mesh_path = base.join(&cfg.mesh_path);
        }
        if let Some(out) = &mut cfg.output_vtu
            && out.is_relative()
        {
            *out = base.join(&*out);
        }
        if let Some(out) = &mut cfg.output_json
            && out.is_relative()
        {
            *out = base.join(&*out);
        }
        Ok(cfg)
    }

    pub fn material(&self) -> Result<LinearElastic, FemError> {
        LinearElastic::new(
            self.material.youngs_modulus,
            self.material.poisson_ratio,
            self.material.kind,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::build_dirichlet_dofs;
    use crate::mesh::{Cell, CellType, Mesh, PhysicalGroup, structured_quad};
    use approx::assert_abs_diff_eq;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("rust-fem-cfg-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn config_parses_group_and_node_dirichlet() {
        let dir = temp_dir("parse");
        let cfg_path = dir.join("case.json");
        std::fs::write(
            &cfg_path,
            r#"{
                "mesh_path": "mesh.msh",
                "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
                "dirichlet": [
                    { "group": "left", "components": [0] },
                    { "node": 0, "components": [0, 1], "value": 0.002 }
                ],
                "surface_tractions": [ { "group": "right", "traction": [1000000.0, 0.0, 0.0] } ],
                "nodal_forces": [ { "node": 3, "force": [10.0, 0.0, 0.0] } ],
                "output_vtu": "out/result.vtu",
                "output_json": "out/result.json"
            }"#,
        )
        .unwrap();

        let cfg = CaseConfig::from_file(&cfg_path).unwrap();
        assert_eq!(cfg.mesh_path, dir.join("mesh.msh"));
        assert_eq!(
            cfg.output_vtu.as_deref(),
            Some(dir.join("out/result.vtu").as_path())
        );
        assert_eq!(
            cfg.output_json.as_deref(),
            Some(dir.join("out/result.json").as_path())
        );
        assert_eq!(cfg.body_force, [0.0, 0.0, 0.0]);
        assert_eq!(cfg.dirichlet.len(), 2);
        assert_eq!(cfg.dirichlet[0].group.as_deref(), Some("left"));
        assert_eq!(cfg.dirichlet[1].node, Some(0));
        assert_abs_diff_eq!(cfg.dirichlet[1].value.unwrap(), 0.002, epsilon = 1e-15);
        assert_eq!(cfg.material.kind, ElasticityKind::PlaneStress);
        assert!(cfg.material().is_ok());

        let mesh = structured_quad(2, 2, 1.0, 1.0, false);
        // Node 0 component 0 is identical to the group default only if value matches; here it conflicts (0.002 vs 0.0).
        let conflict = build_dirichlet_dofs(&mesh, &cfg.dirichlet);
        assert!(matches!(
            conflict,
            Err(FemError::ConflictingConstraint { .. })
        ));
        let nonconflicting = [
            DirichletSpec {
                group: Some("left".into()),
                node: None,
                components: vec![0],
                value: None,
            },
            DirichletSpec {
                group: None,
                node: Some(0),
                components: vec![0],
                value: Some(0.0),
            },
        ];
        let dir_full = build_dirichlet_dofs(&mesh, &nonconflicting).unwrap();
        assert!(dir_full.contains(&(0, 0, 0.0)));
        // Remaining "left" group nodes: 3, 6 with component 0 fixed at default 0.0.
        for n in [3usize, 6] {
            assert!(dir_full.contains(&(n, 0, 0.0)));
        }
        // Node 0 component 0 must be deduplicated (appear only once).
        assert_eq!(
            dir_full
                .iter()
                .filter(|&&(n, c, _)| n == 0 && c == 0)
                .count(),
            1
        );

        // Invalid component [3] on 2D mesh -> Err(Config).
        let bad_comp = [DirichletSpec {
            group: Some("left".into()),
            node: None,
            components: vec![3],
            value: None,
        }];
        assert!(matches!(
            build_dirichlet_dofs(&mesh, &bad_comp),
            Err(FemError::Config(_))
        ));

        // Both group and node specified -> Err(Config).
        let both = [DirichletSpec {
            group: Some("left".into()),
            node: Some(0),
            components: vec![0],
            value: None,
        }];
        assert!(matches!(
            build_dirichlet_dofs(&mesh, &both),
            Err(FemError::Config(_))
        ));

        // Neither group nor node -> Err(Config).
        let neither = [DirichletSpec {
            group: None,
            node: None,
            components: vec![0],
            value: None,
        }];
        assert!(matches!(
            build_dirichlet_dofs(&mesh, &neither),
            Err(FemError::Config(_))
        ));

        // Nonexistent group -> Err(Config).
        let missing_group = [DirichletSpec {
            group: Some("does_not_exist".into()),
            node: None,
            components: vec![0],
            value: None,
        }];
        assert!(matches!(
            build_dirichlet_dofs(&mesh, &missing_group),
            Err(FemError::Config(_))
        ));

        // Deduplicate shared nodes across adjacent boundary Line2 edges.
        let two_edge_mesh = Mesh {
            dim: 2,
            nodes: vec![
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 2.0, 0.0],
                [1.0, 0.0, 0.0],
            ],
            cells: vec![
                Cell {
                    id: 1,
                    cell_type: CellType::Quad4,
                    nodes: vec![0, 3, 1, 2],
                    physical_tag: Some(10),
                },
                Cell {
                    id: 2,
                    cell_type: CellType::Line2,
                    nodes: vec![0, 1],
                    physical_tag: Some(4),
                },
                Cell {
                    id: 3,
                    cell_type: CellType::Line2,
                    nodes: vec![1, 2],
                    physical_tag: Some(5),
                },
            ],
            physical_groups: vec![
                PhysicalGroup {
                    dimension: 1,
                    tag: 4,
                    name: Some("left_a".into()),
                },
                PhysicalGroup {
                    dimension: 1,
                    tag: 5,
                    name: Some("left_b".into()),
                },
            ],
        };
        let specs = [
            DirichletSpec {
                group: Some("left_a".into()),
                node: None,
                components: vec![0],
                value: Some(0.5),
            },
            DirichletSpec {
                group: Some("left_b".into()),
                node: None,
                components: vec![0],
                value: Some(0.5),
            },
        ];
        let dofs = build_dirichlet_dofs(&two_edge_mesh, &specs).unwrap();
        assert_eq!(dofs, vec![(0, 0, 0.5), (1, 0, 0.5), (2, 0, 0.5)]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
