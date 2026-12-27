//! Pure results field mapping, deformation scale, contour color range, and
//! integrity guards for the Results view.

use std::collections::BTreeMap;
use std::sync::Arc;

use rust_fem::analysis::AnalysisResult;
use rust_fem::mesh::Mesh;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResultField {
    DisplacementMagnitude,
    Ux,
    Uy,
    Uz,
    NodalVonMises,
}

impl ResultField {
    pub const ALL: [Self; 5] = [
        Self::DisplacementMagnitude,
        Self::Ux,
        Self::Uy,
        Self::Uz,
        Self::NodalVonMises,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DisplacementMagnitude => "Displacement Magnitude",
            Self::Ux => "Ux",
            Self::Uy => "Uy",
            Self::Uz => "Uz",
            Self::NodalVonMises => "Nodal von Mises",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::NodalVonMises => "Pa",
            _ => "m",
        }
    }

    pub fn allowed_for_dim(self, dim: usize) -> bool {
        dim == 3 || self != Self::Uz
    }

    pub fn default_for_dim(dim: usize) -> Self {
        let _ = dim;
        Self::DisplacementMagnitude
    }

    pub fn fields_for_dim(dim: usize) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|field| field.allowed_for_dim(dim))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScaleMode {
    True,
    #[default]
    Auto,
    Custom,
}

impl ScaleMode {
    pub const ALL: [Self; 3] = [Self::True, Self::Auto, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::True => "True (1.0)",
            Self::Auto => "Auto",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeMode {
    #[default]
    Auto,
    Manual,
}

impl RangeMode {
    pub const ALL: [Self; 2] = [Self::Auto, Self::Manual];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Manual => "Manual",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResultDisplayState {
    pub field: ResultField,
    pub deformed: bool,
    pub scale_mode: ScaleMode,
    pub custom_scale_text: String,
    pub range_mode: RangeMode,
    pub manual_min_text: String,
    pub manual_max_text: String,
}

impl ResultDisplayState {
    pub fn new(mesh_dim: usize) -> Self {
        Self {
            field: ResultField::default_for_dim(mesh_dim),
            deformed: true,
            scale_mode: ScaleMode::Auto,
            custom_scale_text: "1.0".into(),
            range_mode: RangeMode::Auto,
            manual_min_text: String::new(),
            manual_max_text: String::new(),
        }
    }

    pub fn reset_for_dim(&mut self, mesh_dim: usize) {
        if !self.field.allowed_for_dim(mesh_dim) {
            self.field = ResultField::default_for_dim(mesh_dim);
        }
    }
}

/// Validate lengths, report counts, and finiteness before accepting/rendering.
pub fn validate_result(mesh: &Mesh, result: &AnalysisResult) -> Result<(), String> {
    if mesh.dim != 2 && mesh.dim != 3 {
        return Err(format!(
            "Mesh dimension {} is not supported by Results",
            mesh.dim
        ));
    }
    let n_nodes = mesh.nodes.len();
    let n_elements = crate::mesh_metrics::domain_cell_count(mesh);
    let dof = n_nodes * mesh.dim;
    if result.report.n_nodes != n_nodes {
        return Err(format!(
            "AnalysisResult report.n_nodes = {} does not match Mesh nodes {}",
            result.report.n_nodes, n_nodes
        ));
    }
    if result.report.n_elements != n_elements {
        return Err(format!(
            "AnalysisResult report.n_elements = {} does not match domain elements {}",
            result.report.n_elements, n_elements
        ));
    }
    if result.report.n_total_dof != dof {
        return Err(format!(
            "AnalysisResult report.n_total_dof = {} does not match n_nodes * dim = {}",
            result.report.n_total_dof, dof
        ));
    }
    if result.report.n_free_dof > result.report.n_total_dof {
        return Err(format!(
            "AnalysisResult report.n_free_dof = {} exceeds n_total_dof = {}",
            result.report.n_free_dof, result.report.n_total_dof
        ));
    }
    if result.u_full.len() != dof {
        return Err(format!(
            "AnalysisResult u_full length {} does not match n_nodes * dim = {}",
            result.u_full.len(),
            dof
        ));
    }
    if !result.u_full.iter().all(|value| value.is_finite()) {
        return Err("AnalysisResult u_full contains non-finite values".into());
    }
    if result.reaction_forces.len() != dof {
        return Err(format!(
            "AnalysisResult reaction_forces length {} does not match n_nodes * dim = {}",
            result.reaction_forces.len(),
            dof
        ));
    }
    if !result.reaction_forces.iter().all(|value| value.is_finite()) {
        return Err("AnalysisResult reaction_forces contains non-finite values".into());
    }
    if result.nodal_von_mises.len() != n_nodes {
        return Err(format!(
            "AnalysisResult nodal_von_mises length {} does not match Mesh nodes {}",
            result.nodal_von_mises.len(),
            n_nodes
        ));
    }
    if !result.nodal_von_mises.iter().all(|value| value.is_finite()) {
        return Err("AnalysisResult nodal_von_mises contains non-finite values".into());
    }
    if !result.report.relative_residual.is_finite()
        || !result.report.equilibrium_rel_error.is_finite()
        || !result.report.max_displacement_norm.is_finite()
        || result
            .report
            .reaction_sum
            .iter()
            .any(|value| !value.is_finite())
    {
        return Err("AnalysisResult report contains non-finite values".into());
    }
    Ok(())
}

/// f64 scalar values per node for one result field; used for caching and tests.
pub fn compute_field_values_f64(
    mesh_dim: usize,
    result: &AnalysisResult,
    field: ResultField,
) -> Vec<f64> {
    let n_nodes = result.report.n_nodes;
    match field {
        ResultField::NodalVonMises => result.nodal_von_mises.clone(),
        ResultField::DisplacementMagnitude => (0..n_nodes)
            .map(|node| {
                let base = node * mesh_dim;
                let mut sum = 0.0;
                for component in 0..mesh_dim {
                    let value = result.u_full[base + component];
                    sum += value * value;
                }
                sum.sqrt()
            })
            .collect(),
        ResultField::Ux | ResultField::Uy | ResultField::Uz => {
            let component = match field {
                ResultField::Ux => 0,
                ResultField::Uy => 1,
                ResultField::Uz => 2,
                _ => unreachable!(),
            };
            (0..n_nodes)
                .map(|node| {
                    if component < mesh_dim {
                        result.u_full[node * mesh_dim + component]
                    } else {
                        0.0
                    }
                })
                .collect()
        }
    }
}

#[derive(Debug, Clone)]
pub struct CachedField {
    pub values: Arc<Vec<f32>>,
    pub values_f64: Arc<Vec<f64>>,
    pub min: f64,
    pub max: f64,
    pub min_node: usize,
    pub max_node: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResultProbe {
    pub node: usize,
    pub coordinates: [f64; 3],
    pub displacement: [f64; 3],
    pub displacement_magnitude: f64,
    pub nodal_von_mises: f64,
    pub reaction: [f64; 3],
    pub current_field: ResultField,
    pub current_value: f64,
}

pub struct ResultCache {
    pub mesh_dim: usize,
    pub displacement: Arc<Vec<[f32; 3]>>,
    fields: BTreeMap<ResultField, CachedField>,
}

impl ResultCache {
    pub fn new(mesh_dim: usize, result: &AnalysisResult) -> Self {
        let n_nodes = result.report.n_nodes;
        let displacement: Vec<[f32; 3]> = (0..n_nodes)
            .map(|node| {
                let base = node * mesh_dim;
                let ux = result.u_full[base] as f32;
                let uy = result.u_full[base + 1] as f32;
                let uz = if mesh_dim == 3 {
                    result.u_full[base + 2] as f32
                } else {
                    0.0
                };
                [ux, uy, uz]
            })
            .collect();
        Self {
            mesh_dim,
            displacement: Arc::new(displacement),
            fields: BTreeMap::new(),
        }
    }

    /// Precompute displacement and every field allowed for `mesh_dim`.
    ///
    /// Called from the background Solve job so field switches on the UI thread
    /// only look up cached buffers and never compute cloud fields.
    pub fn prepare_all(mesh_dim: usize, result: &AnalysisResult) -> Self {
        let mut cache = Self::new(mesh_dim, result);
        for field in ResultField::fields_for_dim(mesh_dim) {
            let cached = build_cached_field(mesh_dim, result, field);
            cache.fields.insert(field, cached);
        }
        cache
    }

    pub fn cached(&self, field: ResultField) -> Option<&CachedField> {
        self.fields.get(&field)
    }

    pub fn field_or_compute(
        &mut self,
        mesh_dim: usize,
        result: &AnalysisResult,
        field: ResultField,
    ) -> CachedField {
        if let Some(cached) = self.fields.get(&field) {
            return cached.clone();
        }
        let cached = build_cached_field(mesh_dim, result, field);
        self.fields.insert(field, cached.clone());
        cached
    }
}

fn build_cached_field(mesh_dim: usize, result: &AnalysisResult, field: ResultField) -> CachedField {
    let values_f64 = compute_field_values_f64(mesh_dim, result, field);
    let (min, max, min_node, max_node) = if values_f64.is_empty() {
        (0.0, 0.0, 0, 0)
    } else {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut min_node = 0;
        let mut max_node = 0;
        for (node, &value) in values_f64.iter().enumerate() {
            if value < min {
                min = value;
                min_node = node;
            }
            if value > max {
                max = value;
                max_node = node;
            }
        }
        (min, max, min_node, max_node)
    };
    let values_f64 = Arc::new(values_f64);
    let values: Vec<f32> = values_f64.iter().map(|&value| value as f32).collect();
    CachedField {
        values: Arc::new(values),
        values_f64,
        min,
        max,
        min_node,
        max_node,
    }
}

impl ResultCache {
    pub fn extrema(&self, field: ResultField) -> Option<(usize, usize)> {
        self.fields
            .get(&field)
            .map(|cached| (cached.min_node, cached.max_node))
    }

    pub fn probe(
        &self,
        mesh: &Mesh,
        result: &AnalysisResult,
        field: ResultField,
        node: usize,
    ) -> Option<ResultProbe> {
        if self.mesh_dim != mesh.dim || node >= mesh.nodes.len() {
            return None;
        }
        let coordinates = *mesh.nodes.get(node)?;
        let dim = mesh.dim;
        let base = node * dim;
        if base + dim > result.u_full.len() || base + dim > result.reaction_forces.len() {
            return None;
        }
        let displacement = [
            result.u_full[base],
            result.u_full[base + 1],
            if dim == 3 {
                result.u_full[base + 2]
            } else {
                0.0
            },
        ];
        let displacement_magnitude =
            (displacement[0].powi(2) + displacement[1].powi(2) + displacement[2].powi(2)).sqrt();
        let reaction = [
            result.reaction_forces[base],
            result.reaction_forces[base + 1],
            if dim == 3 {
                result.reaction_forces[base + 2]
            } else {
                0.0
            },
        ];
        let nodal_von_mises = *result.nodal_von_mises.get(node)?;
        let cached = self.fields.get(&field)?;
        let current_value = *cached.values_f64.get(node)?;
        Some(ResultProbe {
            node,
            coordinates,
            displacement,
            displacement_magnitude,
            nodal_von_mises,
            reaction,
            current_field: field,
            current_value,
        })
    }
}

pub fn auto_deformation_scale(bbox_diagonal: f64, max_displacement_norm: f64) -> f64 {
    if !bbox_diagonal.is_finite()
        || !max_displacement_norm.is_finite()
        || max_displacement_norm <= 0.0
        || bbox_diagonal <= 0.0
    {
        1.0
    } else {
        0.1 * bbox_diagonal / max_displacement_norm
    }
}

pub fn parse_custom_scale(text: &str) -> Result<f64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Custom scale is required".into());
    }
    let value = trimmed
        .parse::<f64>()
        .map_err(|_| "Custom scale must be a number".to_string())?;
    if !value.is_finite() {
        return Err("Custom scale must be finite".into());
    }
    if value <= 0.0 {
        return Err("Custom scale must be greater than 0".into());
    }
    Ok(value)
}

pub fn parse_manual_range(min_text: &str, max_text: &str) -> Result<[f64; 2], String> {
    let min = min_text
        .trim()
        .parse::<f64>()
        .map_err(|_| "Manual min must be a number".to_string())?;
    let max = max_text
        .trim()
        .parse::<f64>()
        .map_err(|_| "Manual max must be a number".to_string())?;
    if !min.is_finite() || !max.is_finite() {
        return Err("Manual range values must be finite".into());
    }
    if min >= max {
        return Err("Manual min must be less than max".into());
    }
    Ok([min, max])
}

pub fn effective_scale(
    mode: ScaleMode,
    bbox_diagonal: f64,
    max_displacement_norm: f64,
    custom_scale: Option<f64>,
) -> f64 {
    match mode {
        ScaleMode::True => 1.0,
        ScaleMode::Auto => auto_deformation_scale(bbox_diagonal, max_displacement_norm),
        ScaleMode::Custom => custom_scale.unwrap_or(1.0),
    }
}

/// Linear blue -> cyan -> yellow -> red palette shared by the GPU shader and
/// the CPU legend.
pub fn contour_color(t: f64) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0) as f32;
    let scaled = t * 3.0;
    let mix = |a: [f32; 3], b: [f32; 3], f: f32| {
        [
            a[0] + (b[0] - a[0]) * f,
            a[1] + (b[1] - a[1]) * f,
            a[2] + (b[2] - a[2]) * f,
        ]
    };
    let blue = [0.0, 0.0, 1.0];
    let cyan = [0.0, 1.0, 1.0];
    let yellow = [1.0, 1.0, 0.0];
    let red = [1.0, 0.0, 0.0];
    if scaled < 1.0 {
        mix(blue, cyan, scaled)
    } else if scaled < 2.0 {
        mix(cyan, yellow, scaled - 1.0)
    } else {
        mix(yellow, red, (scaled - 2.0).clamp(0.0, 1.0))
    }
}

pub fn format_result_value(value: f64) -> String {
    if value == 0.0 {
        "0".into()
    } else {
        format!("{value:.6e}")
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_abs_diff_eq;
    use rust_fem::analysis::{AnalysisReport, AnalysisResult};
    use rust_fem::mesh::{structured_hex, structured_quad};

    use super::*;

    fn sample_result(mesh: &Mesh) -> AnalysisResult {
        let n_nodes = mesh.nodes.len();
        let dim = mesh.dim;
        let u_full: Vec<f64> = (0..n_nodes * dim)
            .map(|index| (index as f64 + 1.0) * 1e-3)
            .collect();
        let reaction_forces = vec![0.0; n_nodes * dim];
        let nodal_von_mises: Vec<f64> = (0..n_nodes).map(|i| (i as f64) * 10.0).collect();
        AnalysisResult {
            report: AnalysisReport {
                n_nodes,
                n_elements: mesh.domain_cells().len(),
                n_total_dof: n_nodes * dim,
                n_free_dof: n_nodes * dim,
                relative_residual: 1e-12,
                equilibrium_rel_error: 2e-13,
                max_displacement_norm: (1..=n_nodes * dim)
                    .map(|i| (i as f64 * 1e-3).powi(2))
                    .sum::<f64>()
                    .sqrt(),
                reaction_sum: [0.0; 3],
            },
            u_full,
            reaction_forces,
            nodal_von_mises,
        }
    }

    #[test]
    fn result_fields_are_derived_and_cached_without_recomputing_von_mises() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let result = sample_result(&mesh);
        let mut cache = ResultCache::new(2, &result);
        let mag = cache.field_or_compute(2, &result, ResultField::DisplacementMagnitude);
        let expected_mag = (0.001_f64.powi(2) + 0.002_f64.powi(2)).sqrt();
        assert_abs_diff_eq!(mag.min, expected_mag, epsilon = 1e-12);
        let ux = cache.field_or_compute(2, &result, ResultField::Ux);
        assert_abs_diff_eq!(ux.values[0] as f64, 0.001, epsilon = 1e-9);
        let vm = cache.field_or_compute(2, &result, ResultField::NodalVonMises);
        assert_abs_diff_eq!(
            vm.values[3] as f64,
            result.nodal_von_mises[3],
            epsilon = 1e-9
        );
        assert_eq!(vm.min, 0.0);
        assert_eq!(vm.max, 30.0);
        assert_eq!(cache.displacement[0], [0.001, 0.002, 0.0]);
        let first_mag_arc = mag.values.clone();
        let second_mag = cache.field_or_compute(2, &result, ResultField::DisplacementMagnitude);
        assert!(Arc::ptr_eq(&first_mag_arc, &second_mag.values));
    }

    #[test]
    fn field_lists_and_3d_displacement_vectors_follow_mesh_dimension() {
        assert!(!ResultField::Uz.allowed_for_dim(2));
        assert!(ResultField::Uz.allowed_for_dim(3));
        assert_eq!(ResultField::fields_for_dim(2).len(), 4);
        assert_eq!(ResultField::fields_for_dim(3).len(), 5);
        let mesh3 = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
        let result3 = sample_result(&mesh3);
        let cache = ResultCache::new(3, &result3);
        assert_eq!(cache.displacement[0], [0.001, 0.002, 0.003]);
        assert_eq!(cache.displacement.len(), mesh3.nodes.len());
    }

    #[test]
    fn scale_modes_and_manual_range_validation() {
        assert_abs_diff_eq!(auto_deformation_scale(10.0, 0.5), 2.0, epsilon = 1e-12);
        assert_abs_diff_eq!(auto_deformation_scale(10.0, 0.0), 1.0, epsilon = 0.0);
        assert_abs_diff_eq!(
            effective_scale(ScaleMode::True, 10.0, 0.5, None),
            1.0,
            epsilon = 0.0
        );
        assert_abs_diff_eq!(
            effective_scale(ScaleMode::Auto, 10.0, 0.5, None),
            2.0,
            epsilon = 1e-12
        );
        assert_abs_diff_eq!(
            effective_scale(ScaleMode::Custom, 10.0, 0.5, Some(7.5)),
            7.5,
            epsilon = 0.0
        );
        assert!(parse_custom_scale("0").is_err());
        assert!(parse_custom_scale("NaN").is_err());
        assert!(parse_custom_scale("abc").is_err());
        assert_abs_diff_eq!(parse_custom_scale("12.5").unwrap(), 12.5, epsilon = 0.0);
        assert!(parse_manual_range("2", "1").is_err());
        assert!(parse_manual_range("a", "1").is_err());
        assert_eq!(parse_manual_range("-1", "2").unwrap(), [-1.0, 2.0]);
    }

    #[test]
    fn contour_palette_matches_blue_cyan_yellow_red_stops() {
        assert_eq!(contour_color(0.0), [0.0, 0.0, 1.0]);
        assert!((contour_color(1.0 / 3.0)[0] - 0.0).abs() < 1e-6);
        assert!((contour_color(1.0 / 3.0)[1] - 1.0).abs() < 1e-6);
        assert!((contour_color(0.5)[0] - 0.5).abs() < 1e-6);
        assert!((contour_color(0.5)[1] - 1.0).abs() < 1e-6);
        assert_eq!(contour_color(1.0), [1.0, 0.0, 0.0]);
        assert_eq!(format_result_value(0.0), "0");
    }

    #[test]
    fn prepare_all_caches_every_allowed_field_for_background_use() {
        let mesh2 = structured_quad(1, 1, 1.0, 1.0, false);
        let result2 = sample_result(&mesh2);
        let cache2 = ResultCache::prepare_all(2, &result2);
        for field in ResultField::fields_for_dim(2) {
            assert!(cache2.cached(field).is_some(), "missing 2D field {field:?}");
        }
        assert!(cache2.cached(ResultField::Uz).is_none());
        assert!(cache2.extrema(ResultField::NodalVonMises).is_some());

        let mesh3 = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
        let result3 = sample_result(&mesh3);
        let cache3 = ResultCache::prepare_all(3, &result3);
        for field in ResultField::fields_for_dim(3) {
            assert!(cache3.cached(field).is_some(), "missing 3D field {field:?}");
        }
        assert!(cache3.cached(ResultField::Uz).is_some());
    }

    #[test]
    fn probe_and_extrema_reuse_cached_field_and_handle_free_and_constrained_reactions() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let mut result = sample_result(&mesh);
        result.reaction_forces[0] = 12.0;
        result.reaction_forces[1] = -34.0;
        let mut cache = ResultCache::new(2, &result);
        let _ = cache.field_or_compute(2, &result, ResultField::NodalVonMises);
        let (min_node, max_node) = cache.extrema(ResultField::NodalVonMises).unwrap();
        assert_eq!((min_node, max_node), (0, 3));

        let probe = cache
            .probe(&mesh, &result, ResultField::NodalVonMises, 0)
            .unwrap();
        assert_eq!(probe.node, 0);
        assert_eq!(probe.coordinates, [0.0, 0.0, 0.0]);
        assert_abs_diff_eq!(probe.displacement[0], 0.001, epsilon = 1e-15);
        assert_abs_diff_eq!(probe.displacement[1], 0.002, epsilon = 1e-15);
        assert_abs_diff_eq!(probe.displacement[2], 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(
            probe.displacement_magnitude,
            (0.001_f64.powi(2) + 0.002_f64.powi(2)).sqrt(),
            epsilon = 1e-15
        );
        assert_abs_diff_eq!(probe.reaction[0], 12.0, epsilon = 1e-15);
        assert_abs_diff_eq!(probe.reaction[1], -34.0, epsilon = 1e-15);
        assert_abs_diff_eq!(probe.reaction[2], 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(probe.nodal_von_mises, 0.0, epsilon = 0.0);
        assert_eq!(probe.current_field, ResultField::NodalVonMises);
        assert_abs_diff_eq!(probe.current_value, 0.0, epsilon = 0.0);

        let free = cache
            .probe(&mesh, &result, ResultField::NodalVonMises, 1)
            .unwrap();
        assert_abs_diff_eq!(free.reaction[0], 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(free.reaction[1], 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(free.current_value, 10.0, epsilon = 0.0);

        let mesh3 = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
        let mut result3 = sample_result(&mesh3);
        result3.reaction_forces[2] = 99.0;
        let mut cache3 = ResultCache::new(3, &result3);
        let _ = cache3.field_or_compute(3, &result3, ResultField::Uz);
        let probe3 = cache3.probe(&mesh3, &result3, ResultField::Uz, 0).unwrap();
        assert_abs_diff_eq!(probe3.displacement[2], 0.003, epsilon = 1e-15);
        assert_abs_diff_eq!(probe3.reaction[2], 99.0, epsilon = 1e-15);
        assert_abs_diff_eq!(probe3.current_value, 0.003, epsilon = 1e-15);
    }

    #[test]
    fn integrity_guard_rejects_truncated_non_finite_and_mismatched_results() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let valid = sample_result(&mesh);
        assert!(validate_result(&mesh, &valid).is_ok());

        let mut bad = valid.clone();
        bad.u_full.pop();
        assert!(validate_result(&mesh, &bad).is_err());

        let mut bad = valid.clone();
        bad.u_full[0] = f64::NAN;
        assert!(validate_result(&mesh, &bad).is_err());

        let mut bad = valid.clone();
        bad.reaction_forces.pop();
        assert!(validate_result(&mesh, &bad).is_err());

        let mut bad = valid.clone();
        bad.nodal_von_mises[0] = f64::INFINITY;
        assert!(validate_result(&mesh, &bad).is_err());

        let mut bad = valid.clone();
        bad.report.n_nodes += 1;
        assert!(validate_result(&mesh, &bad).is_err());

        let mut bad = valid.clone();
        bad.report.n_elements += 1;
        assert!(validate_result(&mesh, &bad).is_err());

        let mut bad = valid.clone();
        bad.report.max_displacement_norm = f64::NAN;
        assert!(validate_result(&mesh, &bad).is_err());
    }
}
