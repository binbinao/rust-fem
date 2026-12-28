use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::FemError;
use crate::io::fs::write_text_file;
use crate::material::{
    ElasticityKind, J2Plasticity, LinearElastic, MaterialModel, NeoHookean, ResolvedMaterial,
};

fn default_zero3() -> [f64; 3] {
    [0.0, 0.0, 0.0]
}

fn default_initial_increment() -> f64 {
    0.1
}
fn default_min_increment() -> f64 {
    1.0e-4
}
fn default_max_increment() -> f64 {
    0.25
}
fn default_max_iterations() -> i64 {
    25
}
fn default_residual_tolerance() -> f64 {
    1.0e-8
}
fn default_displacement_tolerance() -> f64 {
    1.0e-8
}
fn default_max_steps() -> i64 {
    1000
}
fn default_residual_stiffness() -> f64 {
    1.0e-8
}
fn default_damage_tolerance() -> f64 {
    1.0e-6
}

/// Optional `nonlinear` solver configuration block in `case.json`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NonlinearConfig {
    #[serde(default = "default_initial_increment")]
    pub initial_increment: f64,
    #[serde(default = "default_min_increment")]
    pub min_increment: f64,
    #[serde(default = "default_max_increment")]
    pub max_increment: f64,
    #[serde(default = "default_max_iterations")]
    pub max_iterations: i64,
    #[serde(default = "default_residual_tolerance")]
    pub residual_tolerance: f64,
    #[serde(default = "default_displacement_tolerance")]
    pub displacement_tolerance: f64,
    #[serde(default = "default_max_steps")]
    pub max_steps: i64,
}

impl Default for NonlinearConfig {
    fn default() -> Self {
        Self {
            initial_increment: default_initial_increment(),
            min_increment: default_min_increment(),
            max_increment: default_max_increment(),
            max_iterations: default_max_iterations(),
            residual_tolerance: default_residual_tolerance(),
            displacement_tolerance: default_displacement_tolerance(),
            max_steps: default_max_steps(),
        }
    }
}

/// One violated [`NonlinearConfig`] invariant, shared by static configuration
/// validation and solver-time configuration checks.
pub(crate) struct NonlinearConfigViolation {
    pub field: &'static str,
    pub message: String,
}

impl NonlinearConfig {
    pub(crate) fn invariant_violations(&self) -> Vec<NonlinearConfigViolation> {
        let mut violations = Vec::new();
        let mut push = |field: &'static str, message: String| {
            violations.push(NonlinearConfigViolation { field, message });
        };

        if !self.min_increment.is_finite() || self.min_increment <= 0.0 {
            push(
                "min_increment",
                format!(
                    "nonlinear.min_increment must be finite and positive, got {}",
                    self.min_increment
                ),
            );
        }
        let min_exceeds_max = self.min_increment.is_finite()
            && self.max_increment.is_finite()
            && self.min_increment > 0.0
            && self.min_increment > self.max_increment;
        if !self.max_increment.is_finite()
            || self.max_increment <= 0.0
            || self.max_increment > 1.0
            || min_exceeds_max
        {
            push(
                "max_increment",
                format!(
                    "nonlinear.max_increment must satisfy 0 < min_increment <= max_increment <= 1, got {}",
                    self.max_increment
                ),
            );
        }
        let outside_bounds = (self.min_increment.is_finite()
            && self.initial_increment < self.min_increment)
            || (self.max_increment.is_finite() && self.initial_increment > self.max_increment);
        if !self.initial_increment.is_finite() || self.initial_increment <= 0.0 || outside_bounds {
            push(
                "initial_increment",
                format!(
                    "nonlinear.initial_increment must satisfy min_increment <= initial_increment <= max_increment, got {}",
                    self.initial_increment
                ),
            );
        }
        if self.max_iterations < 1 {
            push(
                "max_iterations",
                format!(
                    "nonlinear.max_iterations must be >= 1, got {}",
                    self.max_iterations
                ),
            );
        }
        if self.max_steps < 1 {
            push(
                "max_steps",
                format!("nonlinear.max_steps must be >= 1, got {}", self.max_steps),
            );
        }
        if !self.residual_tolerance.is_finite() || self.residual_tolerance <= 0.0 {
            push(
                "residual_tolerance",
                format!(
                    "nonlinear.residual_tolerance must be finite and positive, got {}",
                    self.residual_tolerance
                ),
            );
        }
        if !self.displacement_tolerance.is_finite() || self.displacement_tolerance <= 0.0 {
            push(
                "displacement_tolerance",
                format!(
                    "nonlinear.displacement_tolerance must be finite and positive, got {}",
                    self.displacement_tolerance
                ),
            );
        }
        violations
    }
}

/// Phase-field fracture model discriminator in `case.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub enum FractureModel {
    PhaseFieldAT2,
    /// Catch-all for missing or unknown `fracture.model` strings so validation
    /// can report a stable error code instead of failing during JSON parsing.
    #[default]
    Unsupported,
}

impl<'de> Deserialize<'de> for FractureModel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "PhaseFieldAT2" => Self::PhaseFieldAT2,
            _ => Self::Unsupported,
        })
    }
}

impl FractureModel {
    pub fn is_supported(&self) -> bool {
        matches!(self, Self::PhaseFieldAT2)
    }
}

/// Optional `fracture` configuration block in `case.json` enabling
/// phase-field fracture for a `LinearElastic` material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FractureConfig {
    #[serde(default)]
    pub model: FractureModel,
    /// Required; omitted fields deserialize as 0 so validation reports
    /// `FRACTURE_CONFIG_INVALID` instead of failing JSON parsing.
    #[serde(default)]
    pub critical_energy_release_rate: f64,
    /// Required; omitted fields deserialize as 0 so validation reports
    /// `FRACTURE_CONFIG_INVALID` instead of failing JSON parsing.
    #[serde(default)]
    pub length_scale: f64,
    #[serde(default = "default_residual_stiffness")]
    pub residual_stiffness: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_crack_group: Option<String>,
    #[serde(default = "default_damage_tolerance")]
    pub damage_tolerance: f64,
}

/// Optional `shell` configuration block in `case.json` for linear Quad4
/// MITC4 flat-facet shell analyses (`material.kind = "Shell"`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShellConfig {
    /// Shell thickness. Required and must be finite and positive; omitted
    /// fields deserialize as `0.0` so validation reports `SHELL_CONFIG_INVALID`
    /// instead of failing JSON parsing.
    #[serde(default)]
    pub thickness: f64,
    /// Uniform normal pressure over all shell mid-surface elements. Optional
    /// and finite; defaults to `0.0`. Positive pressure acts along each
    /// element's local positive normal defined by Quad4 node ordering.
    #[serde(default)]
    pub pressure: f64,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            thickness: 0.0,
            pressure: 0.0,
        }
    }
}

/// One explicit master/slave boundary physical-group contact pair in
/// `contact.pairs`.
///
/// `master` and `slave` name boundary (`dim - 1`) physical groups by name or
/// numeric tag. Missing fields deserialize as empty strings so validation can
/// report `CONTACT_PAIR_INVALID` instead of failing JSON parsing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactPairConfig {
    #[serde(default)]
    pub master: String,
    #[serde(default)]
    pub slave: String,
    /// Optional explicit normal penalty stiffness. When omitted, the
    /// deterministic automatic penalty formula is used; present values must be
    /// finite and positive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub penalty_stiffness: Option<f64>,
}

/// Optional `contact` configuration block in `case.json` enabling small-strain
/// frictionless node-to-segment penalty contact.
///
/// `pairs` must be non-empty; omitted fields deserialize as an empty list so
/// validation reports `CONTACT_CONFIG_INVALID` instead of failing JSON parsing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactConfig {
    #[serde(default)]
    pub pairs: Vec<ContactPairConfig>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialSpec {
    #[serde(default, skip_serializing_if = "MaterialModel::is_linear_elastic")]
    pub model: MaterialModel,
    pub youngs_modulus: f64,
    pub poisson_ratio: f64,
    pub kind: ElasticityKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yield_stress: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardening_modulus: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirichletSpec {
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub node: Option<usize>,
    pub components: Vec<usize>,
    #[serde(default)]
    pub value: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceTractionSpec {
    pub group: String,
    pub traction: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodalForceSpec {
    pub node: usize,
    pub force: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonlinear: Option<NonlinearConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fracture: Option<FractureConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<ShellConfig>,
    /// Optional `contact` configuration block with explicit master/slave
    /// boundary physical-group pairs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<ContactConfig>,
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !out.has_root() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn absolute_lexical(path: &Path) -> PathBuf {
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    normalize_lexical(&path)
}

/// Compute a relative path from one directory to a target path.
///
/// Both paths are made absolute lexically (relative to the process CWD) first,
/// then shared components are stripped and `..` segments are inserted.
fn relative_path(from_dir: &Path, target: &Path) -> PathBuf {
    let base = absolute_lexical(from_dir);
    let target = absolute_lexical(target);
    let base_components: Vec<Component<'_>> = base.components().collect();
    let target_components: Vec<Component<'_>> = target.components().collect();

    let mut common = 0;
    while common < base_components.len()
        && common < target_components.len()
        && base_components[common].as_os_str() == target_components[common].as_os_str()
    {
        common += 1;
    }

    if common == 0 && (base.has_root() || target.has_root()) {
        return target;
    }

    let mut result = PathBuf::new();
    for component in &base_components[common..] {
        if matches!(component, Component::Normal(_)) {
            result.push("..");
        }
    }
    for component in &target_components[common..] {
        if matches!(component, Component::Normal(_)) {
            result.push(component.as_os_str());
        }
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

impl CaseConfig {
    pub fn from_file(path: &Path) -> Result<Self, FemError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            FemError::Config(format!("failed to read config '{}': {e}", path.display()))
        })?;
        let mut cfg: Self = serde_json::from_str(&text)
            .map_err(|e| FemError::Config(format!("invalid JSON in '{}': {e}", path.display())))?;
        let base = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let base = normalize_lexical(base);
        let resolved_mesh = if cfg.mesh_path.is_relative() {
            base.join(&cfg.mesh_path)
        } else {
            cfg.mesh_path.clone()
        };
        cfg.mesh_path = normalize_lexical(&resolved_mesh);
        if let Some(out) = &mut cfg.output_vtu {
            let resolved = if out.is_relative() {
                base.join(&*out)
            } else {
                out.clone()
            };
            *out = normalize_lexical(&resolved);
        }
        if let Some(out) = &mut cfg.output_json {
            let resolved = if out.is_relative() {
                base.join(&*out)
            } else {
                out.clone()
            };
            *out = normalize_lexical(&resolved);
        }
        Ok(cfg)
    }

    /// Resolve the legacy linear-elastic material entry.
    ///
    /// Non-linear `material.model` values are rejected here; use
    /// [`CaseConfig::resolved_material`] for model dispatch.
    pub fn material(&self) -> Result<LinearElastic, FemError> {
        if !self.material.model.is_linear_elastic() {
            return Err(FemError::InvalidMaterial(format!(
                "material.model {:?} is not a linear elastic material",
                self.material.model
            )));
        }
        LinearElastic::new(
            self.material.youngs_modulus,
            self.material.poisson_ratio,
            self.material.kind,
        )
    }

    /// Resolve the configured material model from `material.model`.
    pub fn resolved_material(&self) -> Result<ResolvedMaterial, FemError> {
        let spec = &self.material;
        match spec.model {
            MaterialModel::LinearElastic => self.material().map(ResolvedMaterial::LinearElastic),
            MaterialModel::J2Plasticity => {
                let yield_stress = spec.yield_stress.ok_or_else(|| {
                    FemError::InvalidMaterial("J2Plasticity requires material.yield_stress".into())
                })?;
                let hardening_modulus = spec.hardening_modulus.ok_or_else(|| {
                    FemError::InvalidMaterial(
                        "J2Plasticity requires material.hardening_modulus".into(),
                    )
                })?;
                J2Plasticity::new(
                    spec.youngs_modulus,
                    spec.poisson_ratio,
                    spec.kind,
                    yield_stress,
                    hardening_modulus,
                )
                .map(ResolvedMaterial::J2Plasticity)
            }
            MaterialModel::NeoHookean => {
                NeoHookean::new(spec.youngs_modulus, spec.poisson_ratio, spec.kind)
                    .map(ResolvedMaterial::NeoHookean)
            }
            MaterialModel::Unsupported => Err(FemError::InvalidMaterial(
                "material.model is not supported".into(),
            )),
        }
    }

    /// Effective nonlinear solver configuration (convention defaults when the
    /// optional `nonlinear` block is omitted).
    pub fn nonlinear_config(&self) -> NonlinearConfig {
        self.nonlinear.unwrap_or_default()
    }

    /// Save this configuration to `path`, rebasing `mesh_path`, `output_vtu` and
    /// `output_json` to paths relative to the directory containing `path`.
    ///
    /// The receiver is not mutated; callers can continue using their in-memory
    /// resolved paths.
    pub fn save_to_file(&self, path: &Path) -> Result<(), FemError> {
        let base_dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut rebased = self.clone();
        rebased.mesh_path = relative_path(base_dir, &self.mesh_path);
        rebased.output_vtu = self
            .output_vtu
            .as_deref()
            .map(|out| relative_path(base_dir, out));
        rebased.output_json = self
            .output_json
            .as_deref()
            .map(|out| relative_path(base_dir, out));

        let text = serde_json::to_string_pretty(&rebased)
            .map_err(|e| FemError::Config(format!("failed to serialize config: {e}")))?;
        write_text_file(path, &text)?;
        Ok(())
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
