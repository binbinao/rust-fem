//! Application state and command surface for the desktop Pre/Post Processor.
//!
//! `AppState` owns the single open Analysis Case (when present), UI selection,
//! Material editing buffers, diagnostics, pending prompts, and background jobs.
//! The `ui` module renders this state; headless tests drive it through the same
//! commands without opening native dialogs.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rust_fem::analysis::{AnalysisResult, LinearStaticAnalysis};
use rust_fem::error::FemError;
use rust_fem::io::{CaseConfig, MaterialSpec};
use rust_fem::material::{ElasticityKind, LinearElastic, MaterialModel};
use rust_fem::mesh::Mesh;
use rust_fem::validation::{ValidationDetail, ValidationIssue, ValidationTarget, validate};

use crate::bc_loads::BcFormDraft;
use crate::diagnostics;
use crate::examples::{self, BUNDLED_EXAMPLES, BundledExample, BundledExamples};
use crate::geometry_descriptor::{self, GroupDescriptor};
use crate::gmsh::{self, GmshConfig, GmshError};
use crate::jobs::{JobEvent, JobOutput, JobProgress, JobRunner, Jobs, ThreadJobRunner};
use crate::mesh_generate;
use crate::mesh_import::{self, ImportProgress};
use crate::mesh_metrics::{self, MeshMetrics};
use crate::mesh_prepare::{self, PreparedMesh};
use crate::preferences::{Preferences, PreferencesStore};
use crate::project_io;
use crate::recent::{RecentStore, record_recent_path};
use crate::results::{
    RangeMode, ResultCache, ResultDisplayState, ResultField, ResultProbe, ScaleMode,
    effective_scale, parse_custom_scale, parse_manual_range, validate_result,
};
use crate::theme::ThemePreference;
use crate::ui::strings;
use crate::viewport::{GpuBufferError, Highlight, Viewport, ViewportEvent};
pub use crate::workflow::{BlockerAction, StepBlocker, StepBlockerKind, StepStatus, WorkflowStep};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeSelection {
    Mesh,
    Material,
    Dirichlet(usize),
    SurfaceTraction(usize),
    NodalForce(usize),
    BodyForce,
    Solve,
    Results,
    PhysicalGroup(usize),
    Node(usize),
}

/// Inspector form a Viewport Target Pick assigns into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPickTarget {
    Dirichlet(usize),
    SurfaceTraction(usize),
}

/// Viewport Target Pick mode: target form, required boundary dimension
/// (`mesh.dim - 1`) and the currently hovered compatible group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetPickState {
    pub target: TargetPickTarget,
    pub dimension: usize,
    pub hovered_group: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

impl DiagnosticSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => strings::SEVERITY_INFO,
            Self::Warning => strings::SEVERITY_WARNING,
            Self::Error => strings::SEVERITY_ERROR,
        }
    }
}

/// Severity filter for the Diagnostics Drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagnosticFilter {
    #[default]
    All,
    Errors,
    Warnings,
    Info,
}

impl DiagnosticFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Errors, Self::Warnings, Self::Info];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => strings::FILTER_ALL,
            Self::Errors => strings::FILTER_ERRORS,
            Self::Warnings => strings::FILTER_WARNINGS,
            Self::Info => strings::FILTER_INFO,
        }
    }

    pub fn matches(self, severity: DiagnosticSeverity) -> bool {
        match self {
            Self::All => true,
            Self::Errors => severity == DiagnosticSeverity::Error,
            Self::Warnings => severity == DiagnosticSeverity::Warning,
            Self::Info => severity == DiagnosticSeverity::Info,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticPhase {
    General,
    Gmsh,
    Validate,
    Solve,
}

impl DiagnosticPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Gmsh => "gmsh",
            Self::Validate => "validate",
            Self::Solve => "solve",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub severity: DiagnosticSeverity,
    pub phase: DiagnosticPhase,
    pub code: Option<String>,
    pub message: String,
    pub target: Option<ValidationTarget>,
    pub detail: Option<ValidationDetail>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingAction {
    New { path: PathBuf },
    Open { path: PathBuf },
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirtyDecision {
    Save,
    Discard,
    Cancel,
}

/// Input classification for the unified Start from CAD/Mesh flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartInputKind {
    Cad,
    Mesh,
}

impl StartInputKind {
    /// Classify a supported input path by extension (case-insensitive).
    pub fn detect(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "msh" => Some(Self::Mesh),
            "stp" | "step" | "brep" | "geo" => Some(Self::Cad),
            _ => None,
        }
    }
}

fn parse_mesh_size_text(text: &str) -> Result<Option<f64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: f64 = trimmed
        .parse()
        .map_err(|_| strings::ERR_MAX_SIZE_NUMBER.to_string())?;
    if !value.is_finite() || value <= 0.0 {
        return Err(strings::ERR_MAX_SIZE_POSITIVE.to_string());
    }
    Ok(Some(value))
}

/// Resolution of an `Open Example` conflict when the destination already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExampleConflictDecision {
    OpenExisting,
    CopyFresh,
    Cancel,
}

/// Pending `Open Example` conflict between bundled resources and a user copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExampleConflict {
    pub name: String,
    pub source: PathBuf,
    pub destination: PathBuf,
}

/// Native file-prompt request routed through `AppState`.
///
/// Headless tests inject a deterministic provider with
/// [`AppState::with_file_dialog_provider`] instead of opening native dialogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDialogKind {
    NewCase,
    OpenCase,
    SaveAs,
}

type FileDialogProvider = Box<dyn Fn(FileDialogKind, Option<&Path>) -> Option<PathBuf> + 'static>;

/// Read-only Gmsh Prerequisite status shown on the Start Screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GmshPrerequisiteStatus {
    Available(PathBuf),
    Missing,
}

impl GmshPrerequisiteStatus {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    /// Chinese-first status line with install guidance when Gmsh is missing.
    pub fn label(&self) -> String {
        match self {
            Self::Available(program) => {
                format!("Gmsh 外部前提: 已就绪 — {}", program.display())
            }
            Self::Missing => format!(
                "Gmsh 外部前提: 未找到 — 请安装 Gmsh (>= {})：`brew install gmsh`，或将 `RUST_FEM_GMSH` 设置为可执行文件路径",
                gmsh::MIN_GMSH_VERSION
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct StartCadMeshDialog {
    case_path_text: String,
    input_path_text: String,
    mesh_size_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartSuccessTarget {
    CadSetupMaterial,
    MeshStep,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MaterialErrors {
    pub youngs_modulus: Option<String>,
    pub poisson_ratio: Option<String>,
    pub kind: Option<String>,
}

impl MaterialErrors {
    pub fn is_empty(&self) -> bool {
        self.youngs_modulus.is_none() && self.poisson_ratio.is_none() && self.kind.is_none()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MaterialEditor {
    pub(crate) youngs_modulus_text: String,
    pub(crate) poisson_ratio_text: String,
    pub(crate) kind: ElasticityKind,
    pub(crate) defined: bool,
}

impl Default for MaterialEditor {
    fn default() -> Self {
        Self::draft()
    }
}

impl MaterialEditor {
    pub fn draft() -> Self {
        Self {
            youngs_modulus_text: String::new(),
            poisson_ratio_text: String::new(),
            kind: ElasticityKind::PlaneStress,
            defined: false,
        }
    }

    pub fn from_spec(spec: &MaterialSpec) -> Self {
        Self {
            youngs_modulus_text: format!("{}", spec.youngs_modulus),
            poisson_ratio_text: format!("{}", spec.poisson_ratio),
            kind: spec.kind,
            defined: true,
        }
    }

    pub fn defined(&self) -> bool {
        self.defined
    }

    pub fn kind(&self) -> ElasticityKind {
        self.kind
    }

    pub fn youngs_modulus_text(&self) -> &str {
        &self.youngs_modulus_text
    }

    pub fn poisson_ratio_text(&self) -> &str {
        &self.poisson_ratio_text
    }

    pub fn errors(&self, mesh_dim: Option<usize>) -> MaterialErrors {
        let e_text = self.youngs_modulus_text.trim();
        let nu_text = self.poisson_ratio_text.trim();

        let e_errors = |value_error: &str| Some(value_error.to_string());
        let youngs_modulus = if e_text.is_empty() {
            self.defined
                .then(|| strings::ERR_YOUNGS_REQUIRED.to_string())
        } else {
            match e_text.parse::<f64>() {
                Err(_) => e_errors(strings::ERR_YOUNGS_NUMBER),
                Ok(value) => match LinearElastic::new(value, 0.0, self.kind) {
                    Ok(_) => None,
                    Err(_) => Some(strings::err_youngs_positive(value)),
                },
            }
        };

        let poisson_ratio = if nu_text.is_empty() {
            self.defined
                .then(|| strings::ERR_POISSON_REQUIRED.to_string())
        } else {
            match nu_text.parse::<f64>() {
                Err(_) => e_errors(strings::ERR_POISSON_NUMBER),
                Ok(value) => match LinearElastic::new(1.0, value, self.kind) {
                    Ok(_) => None,
                    Err(error) => Some(error.to_string()),
                },
            }
        };

        let kind = match mesh_dim {
            Some(2)
                if !matches!(
                    self.kind,
                    ElasticityKind::PlaneStress | ElasticityKind::PlaneStrain
                ) =>
            {
                Some(strings::err_elasticity_2d(&format!("{:?}", self.kind)))
            }
            Some(3) if self.kind != ElasticityKind::ThreeDimensional => {
                Some(strings::err_elasticity_3d(&format!("{:?}", self.kind)))
            }
            _ => None,
        };

        MaterialErrors {
            youngs_modulus,
            poisson_ratio,
            kind,
        }
    }

    pub fn spec(&self, mesh_dim: Option<usize>) -> Option<MaterialSpec> {
        if !self.defined || !self.errors(mesh_dim).is_empty() {
            return None;
        }
        let youngs_modulus = self.youngs_modulus_text.trim().parse::<f64>().ok()?;
        let poisson_ratio = self.poisson_ratio_text.trim().parse::<f64>().ok()?;
        Some(MaterialSpec {
            model: MaterialModel::LinearElastic,
            youngs_modulus,
            poisson_ratio,
            kind: self.kind,
            yield_stress: None,
            hardening_modulus: None,
        })
    }
}

/// Allowed Material `ElasticityKind` values for a Mesh dimension.
pub fn allowed_material_kinds(mesh_dim: usize) -> &'static [ElasticityKind] {
    match mesh_dim {
        2 => &[ElasticityKind::PlaneStress, ElasticityKind::PlaneStrain],
        3 => &[ElasticityKind::ThreeDimensional],
        _ => &[],
    }
}

#[derive(Debug)]
pub struct ProjectState {
    pub(crate) case_path: PathBuf,
    pub(crate) config: CaseConfig,
    pub(crate) mesh: Option<Mesh>,
    pub(crate) metrics: Option<MeshMetrics>,
    pub(crate) group_descriptors: Vec<GroupDescriptor>,
    pub(crate) dirty: bool,
    pub(crate) analysis_result: Option<AnalysisResult>,
    pub(crate) result_stale: bool,
}

impl ProjectState {
    pub fn case_path(&self) -> &Path {
        &self.case_path
    }

    pub fn config(&self) -> &CaseConfig {
        &self.config
    }

    pub fn mesh(&self) -> Option<&Mesh> {
        self.mesh.as_ref()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn mesh_metrics(&self) -> Option<MeshMetrics> {
        self.metrics
    }

    /// Cached read-only Geometry Descriptors for this Mesh snapshot's groups.
    pub fn group_descriptors(&self) -> &[GroupDescriptor] {
        &self.group_descriptors
    }

    pub fn analysis_result(&self) -> Option<&AnalysisResult> {
        self.analysis_result.as_ref()
    }

    pub fn result_stale(&self) -> bool {
        self.result_stale
    }
}

struct PendingOpen {
    job_id: u64,
    case_path: PathBuf,
    config: CaseConfig,
    start_step_revision: u64,
}

enum OpenMeshOutcome {
    Loaded(Box<PreparedMesh>),
    Cancelled,
    Failed { error: GmshError, message: String },
}

struct PreparedImportedMesh {
    prepared: PreparedMesh,
    relative_mesh_path: PathBuf,
    converted: bool,
}

struct PreparedSolveOutcome {
    result: Result<AnalysisResult, FemError>,
    cache: Option<ResultCache>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshJobKind {
    Import,
    Generate,
}

#[derive(Debug, Clone, PartialEq)]
enum PendingOverwriteAction {
    Import {
        start_success: Option<StartSuccessTarget>,
    },
    Generate {
        max_element_size: Option<f64>,
        start_success: Option<StartSuccessTarget>,
    },
}

/// Overwrite confirmation for an imported or generated Mesh whose file name
/// already exists in the Analysis Case directory.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingMeshOverwrite {
    pub input: PathBuf,
    pub target: PathBuf,
    project_dir: PathBuf,
    action: PendingOverwriteAction,
}

/// Non-blocking progress shown while a background Mesh import/generation job runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshTaskState {
    kind: MeshJobKind,
    stage: String,
    logs: Vec<String>,
    cancelling: bool,
}

impl MeshTaskState {
    pub fn kind(&self) -> MeshJobKind {
        self.kind
    }

    pub fn stage(&self) -> &str {
        &self.stage
    }

    pub fn logs(&self) -> &[String] {
        &self.logs
    }

    pub fn is_cancelling(&self) -> bool {
        self.cancelling
    }
}

struct PendingMeshJob {
    job_id: u64,
    case_path: PathBuf,
    kind: MeshJobKind,
    input: PathBuf,
    target: PathBuf,
    start_step_revision: u64,
    start_success: Option<StartSuccessTarget>,
}

/// Progress shown while a background Solve job is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolveTaskState {
    stage: String,
}

impl SolveTaskState {
    pub fn stage(&self) -> &str {
        &self.stage
    }
}

struct PendingSolveJob {
    job_id: u64,
    case_path: PathBuf,
    start_step_revision: u64,
}

pub struct AppState {
    pub(crate) project: Option<ProjectState>,
    pub(crate) selection: TreeSelection,
    pub(crate) material_editor: MaterialEditor,
    pub(crate) bc_draft: Option<BcFormDraft>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) diagnostics_expanded: bool,
    diagnostic_filter: DiagnosticFilter,
    pub(crate) workflow_step: WorkflowStep,
    step_revision: u64,
    pub(crate) theme_preference: ThemePreference,
    outline_collapsed: bool,
    inspector_collapsed: bool,
    outline_scroll_to_selection: bool,
    pending_delete: Option<TreeSelection>,
    physical_group_filter: String,
    target_pick: Option<TargetPickState>,
    preferences_store: Option<PreferencesStore>,
    pub(crate) dirty_prompt: Option<PendingAction>,
    pub(crate) last_validation: Option<Vec<ValidationIssue>>,
    pub(crate) result_display: ResultDisplayState,
    result_cache: Option<ResultCache>,
    pub(crate) probed_result_node: Option<usize>,
    result_revision: u64,
    field_revision: u64,
    last_gpu_error: Option<GpuBufferError>,
    viewport: Viewport,
    jobs: Jobs,
    gmsh_config: GmshConfig,
    pending_open: Option<PendingOpen>,
    pending_mesh_job: Option<PendingMeshJob>,
    pending_mesh_overwrite: Option<PendingMeshOverwrite>,
    pending_solve_job: Option<PendingSolveJob>,
    mesh_task_state: Option<MeshTaskState>,
    open_mesh_stage: Option<String>,
    solve_task_state: Option<SolveTaskState>,
    generate_dialog_open: bool,
    generate_max_size_text: String,
    open_cancelling: bool,
    close_approved: bool,
    should_close: bool,
    recent_store: Option<RecentStore>,
    recent_cases: Vec<PathBuf>,
    examples: BundledExamples,
    examples_destination_root: Option<PathBuf>,
    example_picker_open: bool,
    example_conflict: Option<ExampleConflict>,
    start_cad_mesh_dialog: Option<StartCadMeshDialog>,
    start_cad_mesh_error: Option<String>,
    gmsh_status: GmshPrerequisiteStatus,
    file_dialog_provider: Option<FileDialogProvider>,
    fit_view_requested: bool,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        let store = PreferencesStore::at_default_path();
        let preferences = store
            .as_ref()
            .map(PreferencesStore::load)
            .unwrap_or_default();
        let mut state = Self::with_runner_gmsh_and_preferences(
            Box::new(ThreadJobRunner),
            GmshConfig::from_env(),
            preferences,
            store,
        );
        if let Some(recent_store) = RecentStore::at_default_path() {
            state.recent_cases = recent_store.load_and_prune();
            state.recent_store = Some(recent_store);
        }
        state
    }

    pub fn with_job_runner(runner: Box<dyn JobRunner>) -> Self {
        Self::with_job_runner_and_gmsh(runner, GmshConfig::from_env())
    }

    pub fn with_job_runner_and_gmsh(runner: Box<dyn JobRunner>, gmsh_config: GmshConfig) -> Self {
        Self::with_runner_gmsh_and_preferences(runner, gmsh_config, Preferences::default(), None)
    }

    /// Construct an `AppState` whose preferences load from and persist to `path`.
    pub fn with_job_runner_and_gmsh_and_preferences_path(
        runner: Box<dyn JobRunner>,
        gmsh_config: GmshConfig,
        path: impl Into<PathBuf>,
    ) -> Self {
        let store = PreferencesStore::new(path);
        let preferences = store.load();
        Self::with_runner_gmsh_and_preferences(runner, gmsh_config, preferences, Some(store))
    }

    fn with_runner_gmsh_and_preferences(
        runner: Box<dyn JobRunner>,
        gmsh_config: GmshConfig,
        preferences: Preferences,
        preferences_store: Option<PreferencesStore>,
    ) -> Self {
        let gmsh_status = match gmsh::discover_gmsh(&gmsh_config) {
            Ok(program) => GmshPrerequisiteStatus::Available(program),
            Err(_) => GmshPrerequisiteStatus::Missing,
        };
        Self {
            project: None,
            selection: TreeSelection::Mesh,
            material_editor: MaterialEditor::draft(),
            bc_draft: None,
            diagnostics: Vec::new(),
            diagnostics_expanded: preferences.diagnostics_expanded,
            diagnostic_filter: DiagnosticFilter::All,
            workflow_step: WorkflowStep::Mesh,
            step_revision: 0,
            theme_preference: preferences.theme,
            outline_collapsed: preferences.outline_collapsed,
            inspector_collapsed: preferences.inspector_collapsed,
            outline_scroll_to_selection: false,
            pending_delete: None,
            physical_group_filter: String::new(),
            target_pick: None,
            preferences_store,
            dirty_prompt: None,
            last_validation: None,
            result_display: ResultDisplayState::new(2),
            result_cache: None,
            probed_result_node: None,
            result_revision: 0,
            field_revision: 0,
            last_gpu_error: None,
            viewport: Viewport::new(),
            jobs: Jobs::with_runner(runner),
            gmsh_config,
            pending_open: None,
            pending_mesh_job: None,
            pending_mesh_overwrite: None,
            pending_solve_job: None,
            mesh_task_state: None,
            open_mesh_stage: None,
            solve_task_state: None,
            generate_dialog_open: false,
            generate_max_size_text: String::new(),
            open_cancelling: false,
            close_approved: false,
            should_close: false,
            recent_store: None,
            recent_cases: Vec::new(),
            examples: BundledExamples::from_environment(),
            examples_destination_root: examples::default_examples_destination_root(),
            example_picker_open: false,
            example_conflict: None,
            start_cad_mesh_dialog: None,
            start_cad_mesh_error: None,
            gmsh_status,
            file_dialog_provider: None,
            fit_view_requested: false,
        }
    }

    /// Inject a deterministic folder/file prompt provider for headless tests.
    pub fn with_file_dialog_provider(
        mut self,
        provider: impl Fn(FileDialogKind, Option<&Path>) -> Option<PathBuf> + 'static,
    ) -> Self {
        self.file_dialog_provider = Some(Box::new(provider));
        self
    }

    /// Inject the Recent Case JSON store path (tests use a temporary directory).
    pub fn with_recent_store_path(mut self, path: impl Into<PathBuf>) -> Self {
        let store = RecentStore::new(path);
        self.recent_cases = store.load_and_prune();
        self.recent_store = Some(store);
        self
    }

    /// Inject bundled-example resource and user destination roots for tests.
    pub fn with_examples_paths(
        mut self,
        source_root: impl Into<PathBuf>,
        destination_root: impl Into<PathBuf>,
    ) -> Self {
        self.examples = BundledExamples::new(source_root);
        self.examples_destination_root = Some(destination_root.into());
        self
    }

    pub fn theme_preference(&self) -> ThemePreference {
        self.theme_preference
    }

    /// Update the theme preference and persist it when a preferences path is configured.
    pub fn set_theme_preference(&mut self, preference: ThemePreference) {
        self.theme_preference = preference;
        self.persist_preferences();
    }

    /// Cycle Dark -> Light -> System and persist the new preference.
    pub fn cycle_theme(&mut self) {
        self.set_theme_preference(self.theme_preference.next());
    }

    /// Whether the left Model Outline panel is collapsed.
    pub fn outline_collapsed(&self) -> bool {
        self.outline_collapsed
    }

    /// Whether the right Inspector panel is collapsed.
    pub fn inspector_collapsed(&self) -> bool {
        self.inspector_collapsed
    }

    /// Collapse or expand the Model Outline, persisting the state.
    pub fn set_outline_collapsed(&mut self, collapsed: bool) {
        if self.outline_collapsed != collapsed {
            self.outline_collapsed = collapsed;
            self.persist_preferences();
        }
    }

    /// Collapse or expand the Inspector, persisting the state.
    pub fn set_inspector_collapsed(&mut self, collapsed: bool) {
        if self.inspector_collapsed != collapsed {
            self.inspector_collapsed = collapsed;
            self.persist_preferences();
        }
    }

    /// Whether the bottom Diagnostics Drawer is expanded.
    pub fn diagnostics_expanded(&self) -> bool {
        self.diagnostics_expanded
    }

    /// Expand or collapse the Diagnostics Drawer, persisting the state.
    pub fn set_diagnostics_expanded(&mut self, expanded: bool) {
        if self.diagnostics_expanded != expanded {
            self.diagnostics_expanded = expanded;
            self.persist_preferences();
        }
    }

    /// Toggle the Diagnostics Drawer expanded state.
    pub fn toggle_diagnostics_expanded(&mut self) {
        self.set_diagnostics_expanded(!self.diagnostics_expanded);
    }

    /// Current severity filter applied to the Diagnostics Drawer list.
    pub fn diagnostic_filter(&self) -> DiagnosticFilter {
        self.diagnostic_filter
    }

    /// Change the severity filter applied to the Diagnostics Drawer list.
    pub fn set_diagnostic_filter(&mut self, filter: DiagnosticFilter) {
        self.diagnostic_filter = filter;
    }

    /// Clear user-visible diagnostics without touching validation or blocker state.
    pub fn clear_diagnostics(&mut self) {
        self.diagnostics.clear();
    }

    /// Diagnostics matching the current filter, paired with their original indices.
    pub fn visible_diagnostics(&self) -> Vec<(usize, &Diagnostic)> {
        self.diagnostics
            .iter()
            .enumerate()
            .filter(|(_, diagnostic)| self.diagnostic_filter.matches(diagnostic.severity))
            .collect()
    }

    /// Whether a programmatic selection should reveal its outline item.
    pub(crate) fn outline_scroll_to_selection_pending(&self) -> bool {
        self.outline_scroll_to_selection
    }

    /// Consume a pending request to scroll the selected outline item into view.
    pub(crate) fn take_outline_scroll_to_selection(&mut self) -> bool {
        std::mem::take(&mut self.outline_scroll_to_selection)
    }

    /// Clear an unconsumed reveal request (for selections without an outline row).
    pub(crate) fn clear_outline_scroll_to_selection(&mut self) {
        self.outline_scroll_to_selection = false;
    }

    /// Current Model Outline Physical Group filter query.
    pub fn physical_group_filter(&self) -> &str {
        &self.physical_group_filter
    }

    /// Update the Physical Group filter query (name / descriptor / dim / tag).
    pub fn set_physical_group_filter(&mut self, query: impl Into<String>) {
        self.physical_group_filter = query.into();
    }

    /// Active Viewport Target Pick state, if any.
    pub fn target_pick(&self) -> Option<TargetPickState> {
        self.target_pick
    }

    pub fn is_picking_target(&self) -> bool {
        self.target_pick.is_some()
    }

    /// Required group dimension while Viewport Target Pick is active.
    pub fn target_pick_dimension(&self) -> Option<usize> {
        self.target_pick.map(|pick| pick.dimension)
    }

    /// Enter Viewport Target Pick for the selected Dirichlet or Surface
    /// Traction form. Only boundary groups with dimension `mesh.dim - 1` are
    /// selectable while active.
    pub fn start_target_pick(&mut self) -> bool {
        if self.is_solving() {
            return false;
        }
        let Some(mesh_dim) = self.mesh_dim() else {
            return false;
        };
        if mesh_dim == 0 {
            return false;
        }
        let target = match self.selection {
            TreeSelection::Dirichlet(index) if !self.dirichlet_use_node(index) => {
                TargetPickTarget::Dirichlet(index)
            }
            TreeSelection::SurfaceTraction(index) => TargetPickTarget::SurfaceTraction(index),
            _ => return false,
        };
        let dimension = mesh_dim - 1;
        let has_compatible = self
            .project
            .as_ref()
            .and_then(|project| project.mesh.as_ref())
            .is_some_and(|mesh| {
                mesh.physical_groups
                    .iter()
                    .any(|group| group.dimension == dimension)
            });
        if !has_compatible {
            return false;
        }
        self.target_pick = Some(TargetPickState {
            target,
            dimension,
            hovered_group: None,
        });
        true
    }

    /// Cancel Viewport Target Pick without changing the target group.
    pub fn cancel_target_pick(&mut self) {
        self.target_pick = None;
    }

    /// Update the hovered compatible boundary group during Viewport Target
    /// Pick and return its group index.
    pub fn hover_target_pick(
        &mut self,
        screen: [f64; 2],
        viewport_size: [f64; 2],
    ) -> Option<usize> {
        let pick = self.target_pick?;
        let hit = self
            .viewport
            .pick_group_filtered(screen, viewport_size, pick.dimension);
        if let Some(state) = &mut self.target_pick {
            state.hovered_group = hit;
        }
        hit
    }

    /// Clear the hover highlight while the pointer leaves the viewport.
    pub fn clear_target_pick_hover(&mut self) {
        if let Some(pick) = &mut self.target_pick {
            pick.hovered_group = None;
        }
    }

    /// Selection awaiting delete confirmation, if any.
    pub fn pending_delete(&self) -> Option<TreeSelection> {
        self.pending_delete
    }

    /// Ask for confirmation before deleting a configured BC/Load/Force.
    pub fn request_delete(&mut self, selection: TreeSelection) {
        if !self.is_solving() {
            self.pending_delete = Some(selection);
        }
    }

    /// Cancel a pending delete confirmation.
    pub fn cancel_delete(&mut self) {
        self.pending_delete = None;
    }

    /// Delete the configured object after the user confirms.
    pub fn confirm_delete(&mut self) -> bool {
        let Some(selection) = self.pending_delete.take() else {
            return false;
        };
        match selection {
            TreeSelection::Dirichlet(index) => self.delete_dirichlet(index),
            TreeSelection::SurfaceTraction(index) => self.delete_surface_traction(index),
            TreeSelection::NodalForce(index) => self.delete_nodal_force(index),
            _ => false,
        }
    }

    fn persist_preferences(&mut self) {
        let error = match self.preferences_store.as_ref() {
            Some(store) => store
                .save(&Preferences {
                    theme: self.theme_preference,
                    outline_collapsed: self.outline_collapsed,
                    inspector_collapsed: self.inspector_collapsed,
                    diagnostics_expanded: self.diagnostics_expanded,
                })
                .err()
                .map(|error| (store.path().to_path_buf(), error)),
            None => None,
        };
        if let Some((path, error)) = error {
            self.push_diagnostic(
                DiagnosticSeverity::Warning,
                strings::msg_prefs_save_failed(&path.display().to_string(), &error.to_string()),
            );
        }
    }

    // ---- Start Screen: Gmsh Prerequisite ----

    pub fn gmsh_status(&self) -> &GmshPrerequisiteStatus {
        &self.gmsh_status
    }

    // ---- Start Screen: Recent Cases ----

    pub fn recent_cases(&self) -> &[PathBuf] {
        &self.recent_cases
    }

    fn persist_recent(&mut self) {
        let error = match self.recent_store.as_ref() {
            Some(store) => store
                .save(&self.recent_cases)
                .err()
                .map(|error| (store.path().to_path_buf(), error)),
            None => None,
        };
        if let Some((path, error)) = error {
            self.push_diagnostic(
                DiagnosticSeverity::Warning,
                strings::msg_recent_save_failed(&path.display().to_string(), &error.to_string()),
            );
        }
    }

    /// Record an Analysis Case as the newest Recent Case and persist the list.
    pub fn record_recent_case(&mut self, path: impl AsRef<Path>) {
        record_recent_path(&mut self.recent_cases, path.as_ref());
        self.persist_recent();
    }

    /// Clear the Recent Case list and persist the empty list.
    pub fn clear_recent_cases(&mut self) {
        self.recent_cases.clear();
        let error = match self.recent_store.as_ref() {
            Some(store) => store
                .clear()
                .err()
                .map(|error| (store.path().to_path_buf(), error)),
            None => None,
        };
        if let Some((path, error)) = error {
            self.push_diagnostic(
                DiagnosticSeverity::Warning,
                strings::msg_recent_clear_failed(&path.display().to_string(), &error.to_string()),
            );
        }
    }

    /// Open a Recent Case by list index, pruning it when the file disappeared.
    pub fn open_recent_case_at(&mut self, index: usize) -> bool {
        let Some(path) = self.recent_cases.get(index).cloned() else {
            return false;
        };
        if !path.is_file() {
            self.recent_cases.remove(index);
            self.persist_recent();
            self.push_error(strings::msg_recent_missing(&path.display().to_string()));
            return false;
        }
        self.request_open_case(path);
        true
    }

    // ---- Start Screen: Bundled Examples ----

    pub fn bundled_examples(&self) -> &'static [BundledExample] {
        &BUNDLED_EXAMPLES
    }

    pub fn bundled_example_dir(&self, name: &str) -> Option<PathBuf> {
        self.examples.dir(name)
    }

    pub fn examples_destination_root(&self) -> Option<&Path> {
        self.examples_destination_root.as_deref()
    }

    pub fn example_picker_open(&self) -> bool {
        self.example_picker_open
    }

    pub fn open_example_picker(&mut self) {
        self.example_picker_open = true;
    }

    pub fn close_example_picker(&mut self) {
        self.example_picker_open = false;
    }

    pub fn example_conflict(&self) -> Option<&ExampleConflict> {
        self.example_conflict.as_ref()
    }

    /// Request opening a Bundled Example. Copies to the user examples
    /// directory, or raises conflict handling when the destination exists.
    pub fn request_open_example(&mut self, name: &str) -> bool {
        if self.reject_while_solving(strings::ACTION_OPEN_EXAMPLE)
            || self.reject_while_loading(strings::ACTION_OPEN_EXAMPLE)
        {
            return false;
        }
        if self.is_mesh_job_running() {
            self.push_error(strings::MSG_EXAMPLE_BLOCKED_BY_MESH_JOB);
            return false;
        }
        let Some(source) = self.examples.dir(name) else {
            self.push_error(strings::msg_example_missing(
                name,
                &self.examples.root().display().to_string(),
            ));
            return false;
        };
        let Some(destination_root) = self.examples_destination_root.clone() else {
            self.push_error(strings::MSG_HOME_NOT_SET);
            return false;
        };
        self.example_picker_open = false;
        let destination = destination_root.join(name);
        if destination.exists() {
            self.example_conflict = Some(ExampleConflict {
                name: name.to_string(),
                source,
                destination,
            });
            return true;
        }
        self.copy_and_open_example(&source, &destination)
    }

    fn copy_and_open_example(&mut self, source: &Path, destination: &Path) -> bool {
        if let Err(error) = examples::copy_example_tree(source, destination) {
            self.push_error(strings::msg_example_copy_failed(
                &destination.display().to_string(),
                &error.to_string(),
            ));
            return false;
        }
        let case_path = destination.join("case.json");
        if !case_path.is_file() {
            self.push_error(strings::msg_example_missing_case(
                &destination.display().to_string(),
            ));
            return false;
        }
        self.request_open_case(case_path);
        true
    }

    /// Resolve an existing-destination `Open Example` conflict.
    pub fn resolve_example_conflict(&mut self, decision: ExampleConflictDecision) {
        let Some(conflict) = self.example_conflict.take() else {
            return;
        };
        match decision {
            ExampleConflictDecision::Cancel => {
                self.push_info(strings::msg_example_copy_cancelled(
                    &conflict.destination.display().to_string(),
                ));
            }
            ExampleConflictDecision::OpenExisting => {
                let case_path = conflict.destination.join("case.json");
                if !case_path.is_file() {
                    self.push_error(strings::msg_existing_example_missing_case(
                        &conflict.destination.display().to_string(),
                    ));
                    return;
                }
                self.request_open_case(case_path);
            }
            ExampleConflictDecision::CopyFresh => {
                self.copy_and_open_example(&conflict.source, &conflict.destination);
            }
        }
    }

    // ---- Start Screen: Start from CAD/Mesh ----

    pub fn start_cad_mesh_dialog_open(&self) -> bool {
        self.start_cad_mesh_dialog.is_some()
    }

    pub fn open_start_cad_mesh_dialog(&mut self) {
        if self.reject_while_solving(strings::ACTION_START_CAD_MESH)
            || self.reject_while_loading(strings::ACTION_START_CAD_MESH)
        {
            return;
        }
        if self.is_mesh_job_running() {
            self.push_error(strings::MSG_START_CAD_BLOCKED_BY_MESH_JOB);
            return;
        }
        self.start_cad_mesh_dialog = Some(StartCadMeshDialog::default());
        self.start_cad_mesh_error = None;
    }

    pub fn close_start_cad_mesh_dialog(&mut self) {
        self.start_cad_mesh_dialog = None;
    }

    pub fn start_cad_mesh_case_path_text(&self) -> &str {
        self.start_cad_mesh_dialog
            .as_ref()
            .map(|dialog| dialog.case_path_text.as_str())
            .unwrap_or("")
    }

    pub fn set_start_cad_mesh_case_path_text(&mut self, text: impl Into<String>) {
        if let Some(dialog) = &mut self.start_cad_mesh_dialog {
            dialog.case_path_text = text.into();
        }
        self.start_cad_mesh_error = None;
    }

    pub fn start_cad_mesh_input_path_text(&self) -> &str {
        self.start_cad_mesh_dialog
            .as_ref()
            .map(|dialog| dialog.input_path_text.as_str())
            .unwrap_or("")
    }

    pub fn set_start_cad_mesh_input_path_text(&mut self, text: impl Into<String>) {
        if let Some(dialog) = &mut self.start_cad_mesh_dialog {
            dialog.input_path_text = text.into();
        }
        self.start_cad_mesh_error = None;
    }

    pub fn start_cad_mesh_size_text(&self) -> &str {
        self.start_cad_mesh_dialog
            .as_ref()
            .map(|dialog| dialog.mesh_size_text.as_str())
            .unwrap_or("")
    }

    pub fn set_start_cad_mesh_size_text(&mut self, text: impl Into<String>) {
        if let Some(dialog) = &mut self.start_cad_mesh_dialog {
            dialog.mesh_size_text = text.into();
        }
        self.start_cad_mesh_error = None;
    }

    pub fn start_cad_mesh_error(&self) -> Option<&str> {
        self.start_cad_mesh_error.as_deref()
    }

    pub fn start_cad_mesh_input_kind(&self) -> Option<StartInputKind> {
        let input = self.start_cad_mesh_input_path_text().trim();
        if input.is_empty() {
            return None;
        }
        StartInputKind::detect(Path::new(input))
    }

    fn set_start_cad_mesh_error(&mut self, message: impl Into<String>) {
        self.start_cad_mesh_error = Some(message.into());
    }

    fn report_start_cad_mesh_error(&mut self, error: GmshError) {
        self.push_gmsh_error(strings::MSG_START_CAD_FAILED, &error);
        self.set_start_cad_mesh_error(error.to_string());
    }

    /// Confirm the guided Start from CAD/Mesh modal.
    ///
    /// All inputs are validated before the modal is closed or a new Analysis
    /// Case is created, so validation errors stay visible inline and leave no
    /// dirty empty project behind. Returns `true` when a background job or
    /// overwrite prompt was started.
    pub fn confirm_start_cad_mesh(&mut self) -> bool {
        let Some(dialog) = self.start_cad_mesh_dialog.clone() else {
            return false;
        };
        if self.reject_while_solving(strings::ACTION_START_CAD_MESH)
            || self.reject_while_loading(strings::ACTION_START_CAD_MESH)
        {
            return false;
        }
        if self.is_mesh_job_running() {
            self.set_start_cad_mesh_error(strings::MSG_START_CAD_MESH_JOB);
            self.push_error(strings::MSG_START_CAD_BLOCKED_BY_MESH_JOB);
            return false;
        }
        if self.is_dirty() {
            self.set_start_cad_mesh_error(strings::MSG_START_CAD_DIRTY);
            self.push_error(strings::MSG_START_CAD_BLOCKED_BY_DIRTY);
            return false;
        }
        let case_text = dialog.case_path_text.trim();
        let input_text = dialog.input_path_text.trim();
        if case_text.is_empty() {
            self.set_start_cad_mesh_error(strings::MSG_START_CAD_CASE_PATH_REQUIRED);
            return false;
        }
        if input_text.is_empty() {
            self.set_start_cad_mesh_error(strings::MSG_START_CAD_INPUT_REQUIRED);
            return false;
        }
        let case_path = PathBuf::from(case_text);
        if case_path.file_name().is_none() || case_path.is_dir() {
            self.set_start_cad_mesh_error(strings::MSG_START_CAD_CASE_PATH_FILE);
            return false;
        }
        let input = PathBuf::from(input_text);
        let Some(kind) = StartInputKind::detect(&input) else {
            self.report_start_cad_mesh_error(GmshError::UnsupportedGeometry(
                strings::msg_start_cad_unsupported_input(&input.display().to_string()),
            ));
            return false;
        };
        if !input.is_file() {
            let message = match kind {
                StartInputKind::Mesh => {
                    strings::msg_mesh_file_missing(&input.display().to_string())
                }
                StartInputKind::Cad => {
                    strings::msg_geometry_file_missing(&input.display().to_string())
                }
            };
            self.report_start_cad_mesh_error(GmshError::Io(message));
            return false;
        }
        let project_dir = case_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let max_element_size = match kind {
            StartInputKind::Mesh => {
                if input.file_name().is_none() {
                    self.report_start_cad_mesh_error(GmshError::Io(
                        strings::MSG_CANNOT_IMPORT_NO_FILENAME.to_string(),
                    ));
                    return false;
                }
                None
            }
            StartInputKind::Cad => {
                let max_element_size = match parse_mesh_size_text(&dialog.mesh_size_text) {
                    Ok(value) => value,
                    Err(error) => {
                        self.report_start_cad_mesh_error(GmshError::InvalidParameter(error));
                        return false;
                    }
                };
                if let Err(error) = mesh_generate::generated_mesh_target(&input, &project_dir) {
                    self.report_start_cad_mesh_error(error);
                    return false;
                }
                max_element_size
            }
        };
        let started = match kind {
            StartInputKind::Mesh => {
                self.generate_max_size_text.clear();
                self.begin_import_mesh(
                    case_path.clone(),
                    project_dir,
                    input,
                    Some(StartSuccessTarget::MeshStep),
                )
            }
            StartInputKind::Cad => {
                self.generate_max_size_text = dialog.mesh_size_text.trim().to_string();
                self.begin_generate_mesh(
                    case_path.clone(),
                    project_dir,
                    input,
                    max_element_size,
                    Some(StartSuccessTarget::CadSetupMaterial),
                )
            }
        };
        if !started {
            match kind {
                StartInputKind::Mesh => {
                    self.set_start_cad_mesh_error(strings::MSG_START_CAD_IMPORT_NOT_STARTED);
                }
                StartInputKind::Cad => {
                    self.set_start_cad_mesh_error(strings::MSG_START_CAD_GENERATE_NOT_STARTED);
                }
            }
            return false;
        }
        self.start_cad_mesh_dialog = None;
        self.install_new_case_state(case_path.clone());
        // The Mesh job started before the new case was installed, so align its
        // auto-advance revision baseline with the installed case.
        if let Some(pending) = &mut self.pending_mesh_job
            && pending.case_path == case_path
        {
            pending.start_step_revision = self.step_revision;
        }
        true
    }

    pub fn project(&self) -> Option<&ProjectState> {
        self.project.as_ref()
    }

    pub fn selection(&self) -> TreeSelection {
        self.selection
    }

    pub fn select(&mut self, selection: TreeSelection) {
        self.select_with_scroll(selection, true);
    }

    /// Select an item clicked directly in the outline without scrolling it.
    pub(crate) fn select_from_outline(&mut self, selection: TreeSelection) {
        self.select_with_scroll(selection, false);
    }

    fn select_with_scroll(&mut self, selection: TreeSelection, scroll_into_view: bool) {
        if self.selection != selection {
            self.bc_draft = None;
            self.target_pick = None;
        }
        self.pending_delete = None;
        if selection != TreeSelection::Results {
            self.probed_result_node = None;
        }
        self.selection = selection;
        self.outline_scroll_to_selection = scroll_into_view;
        let stage = step_for_selection(selection);
        if self.workflow_step != stage {
            self.workflow_step = stage;
            self.step_revision = self.step_revision.wrapping_add(1);
        }
        self.sync_bc_draft();
    }

    pub(crate) fn notify_model_changed(&mut self) {
        if let Some(project) = &mut self.project {
            project.dirty = true;
            if project.analysis_result.take().is_some() {
                project.result_stale = true;
            }
        }
        self.last_validation = None;
        self.clear_result_view();
    }

    fn clear_result_view(&mut self) {
        self.result_cache = None;
        self.probed_result_node = None;
        self.viewport.clear_result();
        self.result_revision = self.result_revision.wrapping_add(1);
        self.field_revision = self.field_revision.wrapping_add(1);
    }

    pub fn result_display(&self) -> &ResultDisplayState {
        &self.result_display
    }

    pub fn has_displayable_result(&self) -> bool {
        self.project
            .as_ref()
            .is_some_and(|project| project.analysis_result.is_some())
            && self.result_cache.is_some()
    }

    pub fn result_revisions(&self) -> (u64, u64) {
        (self.result_revision, self.field_revision)
    }

    fn result_bbox_diagonal(&self) -> f64 {
        let Some(project) = self.project.as_ref() else {
            return 0.0;
        };
        if let Some(metrics) = &project.metrics {
            return metrics.bbox_diagonal;
        }
        project
            .mesh
            .as_ref()
            .map(|mesh| mesh_metrics::mesh_metrics(mesh).bbox_diagonal)
            .unwrap_or(0.0)
    }

    pub fn effective_deformation_scale(&self) -> Option<f64> {
        let project = self.project.as_ref()?;
        let result = project.analysis_result.as_ref()?;
        self.result_cache.as_ref()?;
        let bbox = self.result_bbox_diagonal();
        let custom = parse_custom_scale(&self.result_display.custom_scale_text).ok();
        if self.result_display.scale_mode == ScaleMode::Custom && custom.is_none() {
            return None;
        }
        Some(effective_scale(
            self.result_display.scale_mode,
            bbox,
            result.report.max_displacement_norm,
            custom,
        ))
    }

    pub fn custom_scale_error(&self) -> Option<String> {
        if !self.has_displayable_result() || self.result_display.scale_mode != ScaleMode::Custom {
            return None;
        }
        parse_custom_scale(&self.result_display.custom_scale_text).err()
    }

    pub fn result_range_error(&self) -> Option<String> {
        if !self.has_displayable_result() || self.result_display.range_mode != RangeMode::Manual {
            return None;
        }
        parse_manual_range(
            &self.result_display.manual_min_text,
            &self.result_display.manual_max_text,
        )
        .err()
    }

    pub fn active_color_range(&self) -> Option<[f64; 2]> {
        if !self.has_displayable_result() {
            return None;
        }
        let cache = self.result_cache.as_ref()?;
        let cached = cache.cached(self.result_display.field)?;
        let auto = [cached.min, cached.max];
        Some(match self.result_display.range_mode {
            RangeMode::Auto => auto,
            RangeMode::Manual => parse_manual_range(
                &self.result_display.manual_min_text,
                &self.result_display.manual_max_text,
            )
            .unwrap_or(auto),
        })
    }

    fn sync_result_view(&mut self) {
        let Some(project) = self.project.as_ref() else {
            self.viewport.clear_result();
            return;
        };
        let Some(result) = project.analysis_result.as_ref() else {
            self.viewport.clear_result();
            return;
        };
        let Some(mesh) = project.mesh.as_ref() else {
            self.viewport.clear_result();
            return;
        };
        let mesh_dim = mesh.dim;
        let max_displacement = result.report.max_displacement_norm;
        let bbox = self.result_bbox_diagonal();
        let display = self.result_display.clone();
        let result_revision = self.result_revision;
        let field_revision = self.field_revision;
        let Some(cache) = self.result_cache.as_mut() else {
            self.viewport.clear_result();
            return;
        };
        if cache.mesh_dim != mesh_dim {
            self.viewport.clear_result();
            return;
        }
        let cached = cache.field_or_compute(mesh_dim, result, display.field);
        let displacement = Arc::clone(&cache.displacement);
        let custom = parse_custom_scale(&display.custom_scale_text).ok();
        let scale = effective_scale(display.scale_mode, bbox, max_displacement, custom);
        let auto_range = [cached.min, cached.max];
        let range = match display.range_mode {
            RangeMode::Auto => auto_range,
            RangeMode::Manual => {
                parse_manual_range(&display.manual_min_text, &display.manual_max_text)
                    .unwrap_or(auto_range)
            }
        };
        let deform_factor = if display.deformed { scale } else { 0.0 };
        self.viewport.set_result_frame(
            result_revision,
            field_revision,
            displacement,
            cached.values,
            deform_factor,
            range,
        );
    }

    fn install_solve_result(
        &mut self,
        result: AnalysisResult,
        prepared_cache: Option<ResultCache>,
    ) -> Result<(), String> {
        let mesh_dim = {
            let project = self
                .project
                .as_ref()
                .ok_or_else(|| strings::MSG_ANALYSIS_RESULT_WITHOUT_CASE.to_string())?;
            let mesh = project
                .mesh
                .as_ref()
                .ok_or_else(|| strings::MSG_ANALYSIS_RESULT_WITHOUT_MESH.to_string())?;
            validate_result(mesh, &result)?;
            mesh.dim
        };
        let cache = prepared_cache
            .filter(|cache| cache.mesh_dim == mesh_dim)
            .unwrap_or_else(|| ResultCache::new(mesh_dim, &result));
        self.result_revision = self.result_revision.wrapping_add(1);
        self.field_revision = self.field_revision.wrapping_add(1);
        self.result_display.reset_for_dim(mesh_dim);
        self.result_cache = Some(cache);
        self.probed_result_node = None;
        if let Some(project) = &mut self.project {
            project.analysis_result = Some(result);
            project.result_stale = false;
        }
        self.sync_result_view();
        Ok(())
    }

    pub fn set_result_field(&mut self, field: ResultField) -> bool {
        let Some(dim) = self.mesh_dim() else {
            return false;
        };
        if !self.has_displayable_result() || !field.allowed_for_dim(dim) {
            return false;
        }
        if self.result_display.field != field {
            self.result_display.field = field;
            self.field_revision = self.field_revision.wrapping_add(1);
            self.sync_result_view();
        }
        true
    }

    pub fn set_result_deformed(&mut self, deformed: bool) {
        if self.result_display.deformed != deformed {
            self.result_display.deformed = deformed;
            self.sync_result_view();
        }
    }

    pub fn set_result_scale_mode(&mut self, mode: ScaleMode) {
        if self.result_display.scale_mode != mode {
            self.result_display.scale_mode = mode;
            self.sync_result_view();
        }
    }

    pub fn set_custom_scale_text(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.result_display.custom_scale_text != text {
            self.result_display.custom_scale_text = text;
            self.sync_result_view();
        }
    }

    pub fn set_result_range_mode(&mut self, mode: RangeMode) {
        if self.result_display.range_mode == mode {
            return;
        }
        if mode == RangeMode::Manual
            && (self.result_display.manual_min_text.trim().is_empty()
                || self.result_display.manual_max_text.trim().is_empty())
            && let Some(range) = self.active_color_range()
        {
            self.result_display.manual_min_text = crate::results::format_result_value(range[0]);
            self.result_display.manual_max_text = crate::results::format_result_value(range[1]);
        }
        self.result_display.range_mode = mode;
        self.sync_result_view();
    }

    pub fn set_manual_range_min_text(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.result_display.manual_min_text != text {
            self.result_display.manual_min_text = text;
            self.sync_result_view();
        }
    }

    pub fn set_manual_range_max_text(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.result_display.manual_max_text != text {
            self.result_display.manual_max_text = text;
            self.sync_result_view();
        }
    }

    pub fn reset_result_range_auto(&mut self) {
        self.result_display.range_mode = RangeMode::Auto;
        self.sync_result_view();
    }

    pub fn result_probe_node(&self) -> Option<usize> {
        self.probed_result_node
    }

    pub fn clear_result_probe(&mut self) {
        self.probed_result_node = None;
    }

    pub fn select_result_node(&mut self, node: usize) -> bool {
        if !self.has_displayable_result() {
            return false;
        }
        let Some(node_count) = self
            .project
            .as_ref()
            .and_then(|project| project.analysis_result.as_ref())
            .map(|result| result.report.n_nodes)
        else {
            return false;
        };
        if node >= node_count {
            return false;
        }
        self.select(TreeSelection::Results);
        self.probed_result_node = Some(node);
        true
    }

    pub fn pick_results_viewport(
        &mut self,
        screen: [f64; 2],
        viewport_size: [f64; 2],
    ) -> Option<usize> {
        if !self.has_displayable_result() {
            self.probed_result_node = None;
            return None;
        }
        let picked = self.viewport.pick_result_node(screen, viewport_size);
        self.probed_result_node = picked;
        picked
    }

    pub fn result_probe_info(&self) -> Option<ResultProbe> {
        let node = self.probed_result_node?;
        let project = self.project.as_ref()?;
        let mesh = project.mesh.as_ref()?;
        let result = project.analysis_result.as_ref()?;
        self.result_cache
            .as_ref()?
            .probe(mesh, result, self.result_display.field, node)
    }

    pub fn result_extrema(&self) -> Option<(usize, usize)> {
        if !self.has_displayable_result() {
            return None;
        }
        self.result_cache
            .as_ref()?
            .extrema(self.result_display.field)
    }

    pub fn is_solving(&self) -> bool {
        self.pending_solve_job.is_some()
    }

    pub fn solve_task_state(&self) -> Option<&SolveTaskState> {
        self.solve_task_state.as_ref()
    }

    pub fn solve_stage(&self) -> Option<&str> {
        self.solve_task_state.as_ref().map(SolveTaskState::stage)
    }

    pub fn validation_report(&self) -> Option<&[ValidationIssue]> {
        self.last_validation.as_deref()
    }

    pub fn validation_issues(&self) -> &[ValidationIssue] {
        self.last_validation.as_deref().unwrap_or(&[])
    }

    pub fn validation_issue_count(&self, selection: TreeSelection) -> usize {
        let Some(issues) = self.last_validation.as_ref() else {
            return 0;
        };
        let Some(project) = self.project.as_ref() else {
            return 0;
        };
        let mesh = project.mesh.as_ref();
        let config = &project.config;
        issues
            .iter()
            .filter(|issue| {
                diagnostics::target_matches_selection(mesh, Some(config), &issue.target, selection)
            })
            .count()
    }

    pub fn workflow_blocker(&self) -> Option<&'static str> {
        let Some(project) = &self.project else {
            return Some(strings::BLOCKER_NO_PROJECT);
        };
        if project.mesh.is_none() {
            return Some(strings::BLOCKER_MESH_MISSING);
        }
        if self.is_loading_mesh()
            || self.is_importing_mesh()
            || self.is_generating_mesh()
            || self.pending_mesh_job.is_some()
        {
            return Some(strings::BLOCKER_MESH_RUNNING);
        }
        if self.is_solving() {
            return Some(strings::BLOCKER_SOLVE_RUNNING);
        }
        if !self.material_editor.defined() {
            return Some(strings::BLOCKER_MATERIAL_UNDEFINED);
        }
        if !self.material_errors().is_empty() {
            return Some(strings::BLOCKER_MATERIAL_INVALID);
        }
        if self.has_bc_parse_errors() {
            return Some(strings::BLOCKER_BC_INPUT);
        }
        None
    }

    pub fn can_check_model(&self) -> bool {
        self.workflow_blocker().is_none()
    }

    pub fn can_solve(&self) -> bool {
        self.workflow_blocker().is_none()
    }

    /// Current Workflow Step selected in the App Bar stepper.
    pub fn workflow_step(&self) -> WorkflowStep {
        self.workflow_step
    }

    /// Manually navigate to a Workflow Step; navigation never locks out.
    pub fn select_workflow_step(&mut self, step: WorkflowStep) {
        self.workflow_step = step;
        self.step_revision = self.step_revision.wrapping_add(1);
        match step {
            WorkflowStep::Mesh => self.select(TreeSelection::Mesh),
            WorkflowStep::Setup => self.select(TreeSelection::Material),
            WorkflowStep::Solve => self.select(TreeSelection::Solve),
            WorkflowStep::Results => self.select(TreeSelection::Results),
        }
    }

    fn auto_advance_step(&mut self, step: WorkflowStep) {
        self.workflow_step = step;
        self.step_revision = self.step_revision.wrapping_add(1);
        if step == WorkflowStep::Results {
            self.select(TreeSelection::Results);
        }
    }

    fn mesh_task_blocker(&self, step: WorkflowStep) -> Option<StepBlocker> {
        if !(self.is_loading_mesh() || self.is_mesh_job_running()) {
            return None;
        }
        Some(StepBlocker {
            step,
            kind: StepBlockerKind::MeshJobRunning,
            message: strings::BLOCKER_MESH_RUNNING.to_string(),
            action_label: strings::ACTION_VIEW_MESH_PROGRESS,
            action: BlockerAction::GoToStep(WorkflowStep::Mesh),
        })
    }

    fn setup_upstream_blocker(&self, step: WorkflowStep) -> Option<StepBlocker> {
        if let Some(blocker) = self.mesh_task_blocker(step) {
            return Some(blocker);
        }
        let project = self.project.as_ref()?;
        if project.mesh.is_none() {
            return Some(StepBlocker {
                step,
                kind: StepBlockerKind::MeshMissing,
                message: strings::BLOCKER_MESH_MISSING.to_string(),
                action_label: strings::ACTION_GO_TO_MESH,
                action: BlockerAction::GoToStep(WorkflowStep::Mesh),
            });
        }
        if !self.material_editor.defined() {
            return Some(StepBlocker {
                step,
                kind: StepBlockerKind::MaterialUndefined,
                message: strings::BLOCKER_MATERIAL_UNDEFINED.to_string(),
                action_label: strings::ACTION_EDIT_MATERIAL,
                action: BlockerAction::FocusSelection(TreeSelection::Material),
            });
        }
        if !self.material_errors().is_empty() {
            return Some(StepBlocker {
                step,
                kind: StepBlockerKind::MaterialInvalid,
                message: strings::BLOCKER_MATERIAL_INVALID.to_string(),
                action_label: strings::ACTION_EDIT_MATERIAL,
                action: BlockerAction::FocusSelection(TreeSelection::Material),
            });
        }
        if self.has_bc_parse_errors() {
            let selection = self
                .first_bc_input_error_selection()
                .unwrap_or(TreeSelection::Material);
            return Some(StepBlocker {
                step,
                kind: StepBlockerKind::BcLoadInputError,
                message: strings::BLOCKER_BC_INPUT.to_string(),
                action_label: strings::ACTION_FIX_INPUTS,
                action: BlockerAction::FocusSelection(selection),
            });
        }
        None
    }

    fn first_bc_input_error_selection(&self) -> Option<TreeSelection> {
        let project = self.project.as_ref()?;
        for index in 0..project.config.dirichlet.len() {
            if !self.dirichlet_errors(index).is_empty() {
                return Some(TreeSelection::Dirichlet(index));
            }
        }
        for index in 0..project.config.surface_tractions.len() {
            if !self.surface_traction_errors(index).is_empty() {
                return Some(TreeSelection::SurfaceTraction(index));
            }
        }
        for index in 0..project.config.nodal_forces.len() {
            if !self.nodal_force_errors(index).is_empty() {
                return Some(TreeSelection::NodalForce(index));
            }
        }
        if !self.body_force_errors().is_empty() {
            return Some(TreeSelection::BodyForce);
        }
        None
    }

    fn validation_blocker(&self, step: WorkflowStep) -> Option<StepBlocker> {
        let issues = self.last_validation.as_ref()?;
        if issues.is_empty() {
            return None;
        }
        let project = self.project.as_ref()?;
        let first = &issues[0];
        let selection = diagnostics::target_selection(
            project.mesh.as_ref(),
            Some(&project.config),
            &first.target,
        );
        let (action, action_label) = match selection {
            Some(selection) => (
                BlockerAction::FocusSelection(selection),
                strings::ACTION_FIX_VALIDATION_ISSUE,
            ),
            None => (
                BlockerAction::GoToStep(WorkflowStep::Solve),
                strings::ACTION_VIEW_SOLVE,
            ),
        };
        Some(StepBlocker {
            step,
            kind: StepBlockerKind::ValidationFailed,
            message: strings::blocker_validation_failed(issues.len(), &first.message),
            action_label,
            action,
        })
    }

    /// Derive the highest-priority Step Blocker for one Workflow Step.
    pub fn step_blocker(&self, step: WorkflowStep) -> Option<StepBlocker> {
        if let Some(blocker) = self.mesh_task_blocker(step) {
            return Some(blocker);
        }
        let Some(project) = self.project.as_ref() else {
            return Some(StepBlocker {
                step,
                kind: StepBlockerKind::NoProject,
                message: strings::BLOCKER_NO_PROJECT.to_string(),
                action_label: strings::ACTION_OPEN_ANALYSIS_CASE,
                action: BlockerAction::OpenAnalysisCase,
            });
        };
        match step {
            WorkflowStep::Mesh => {
                if project.mesh.is_none() {
                    Some(StepBlocker {
                        step,
                        kind: StepBlockerKind::MeshMissing,
                        message: strings::BLOCKER_MESH_MISSING.to_string(),
                        action_label: strings::ACTION_GO_TO_MESH,
                        action: BlockerAction::GoToStep(WorkflowStep::Mesh),
                    })
                } else {
                    None
                }
            }
            WorkflowStep::Setup => self.setup_upstream_blocker(step),
            WorkflowStep::Solve => {
                if let Some(blocker) = self.setup_upstream_blocker(step) {
                    return Some(blocker);
                }
                if self.is_solving() {
                    return Some(StepBlocker {
                        step,
                        kind: StepBlockerKind::SolveRunning,
                        message: strings::BLOCKER_SOLVE_RUNNING.to_string(),
                        action_label: strings::ACTION_VIEW_SOLVE_PROGRESS,
                        action: BlockerAction::GoToStep(WorkflowStep::Solve),
                    });
                }
                self.validation_blocker(step)
            }
            WorkflowStep::Results => {
                if self.is_solving() {
                    return Some(StepBlocker {
                        step,
                        kind: StepBlockerKind::SolveRunning,
                        message: strings::BLOCKER_SOLVE_RUNNING.to_string(),
                        action_label: strings::ACTION_VIEW_SOLVE_PROGRESS,
                        action: BlockerAction::GoToStep(WorkflowStep::Solve),
                    });
                }
                if let Some(blocker) = self.setup_upstream_blocker(step) {
                    return Some(blocker);
                }
                if let Some(blocker) = self.validation_blocker(step) {
                    return Some(blocker);
                }
                if project.analysis_result.is_some() {
                    None
                } else if project.result_stale {
                    Some(StepBlocker {
                        step,
                        kind: StepBlockerKind::ResultStale,
                        message: strings::BLOCKER_RESULT_STALE.to_string(),
                        action_label: strings::ACTION_RERUN_SOLVE,
                        action: BlockerAction::GoToStep(WorkflowStep::Solve),
                    })
                } else {
                    Some(StepBlocker {
                        step,
                        kind: StepBlockerKind::ResultMissing,
                        message: strings::BLOCKER_RESULT_MISSING.to_string(),
                        action_label: strings::ACTION_GO_TO_SOLVE,
                        action: BlockerAction::GoToStep(WorkflowStep::Solve),
                    })
                }
            }
        }
    }

    /// Derived factual status for a Workflow Step.
    pub fn step_status(&self, step: WorkflowStep) -> StepStatus {
        if self.project.is_none() && !self.is_loading_mesh() && !self.is_mesh_job_running() {
            return StepStatus::Pending;
        }
        if let Some(blocker) = self.step_blocker(step) {
            return match blocker.kind {
                StepBlockerKind::MeshJobRunning | StepBlockerKind::SolveRunning => {
                    StepStatus::Running
                }
                StepBlockerKind::ResultStale => StepStatus::Stale,
                _ => StepStatus::Blocked,
            };
        }
        match step {
            WorkflowStep::Mesh | WorkflowStep::Setup => StepStatus::Complete,
            WorkflowStep::Solve => {
                if self
                    .project
                    .as_ref()
                    .is_some_and(|project| project.analysis_result.is_some())
                {
                    StepStatus::Complete
                } else {
                    StepStatus::Ready
                }
            }
            WorkflowStep::Results => StepStatus::Complete,
        }
    }

    /// Status shown by the stepper UI: the current ready/complete step is Active.
    pub fn stepper_status(&self, step: WorkflowStep) -> StepStatus {
        let status = self.step_status(step);
        if self.workflow_step == step && matches!(status, StepStatus::Ready | StepStatus::Complete)
        {
            StepStatus::Active
        } else {
            status
        }
    }

    /// Highest-priority Step Blocker across the Workflow Steps.
    pub fn context_blocker(&self) -> Option<StepBlocker> {
        WorkflowStep::ALL
            .into_iter()
            .find_map(|step| self.step_blocker(step))
    }

    /// Apply a Step Blocker's target action. Returns `false` when the action
    /// requires a native file dialog (`OpenAnalysisCase`) and must be handled by
    /// the UI layer.
    pub fn activate_blocker(&mut self, blocker: &StepBlocker) -> bool {
        match blocker.action {
            BlockerAction::OpenAnalysisCase => false,
            BlockerAction::GoToStep(step) => {
                self.select_workflow_step(step);
                true
            }
            BlockerAction::FocusSelection(selection) => {
                self.workflow_step = step_for_selection(selection);
                self.step_revision = self.step_revision.wrapping_add(1);
                self.select(selection);
                true
            }
        }
    }

    fn synced_workflow_inputs(&self) -> Option<(Mesh, CaseConfig, PathBuf)> {
        let project = self.project.as_ref()?;
        let mesh = project.mesh.clone()?;
        let material = self.material_editor.spec(Some(mesh.dim))?;
        let mut config = project.config.clone();
        config.material = material;
        Some((mesh, config, project.case_path.clone()))
    }

    fn focus_validation_target(&mut self, target: &ValidationTarget) {
        let selection = {
            let project = self.project.as_ref();
            diagnostics::target_selection(
                project.and_then(|project| project.mesh.as_ref()),
                project.map(|project| &project.config),
                target,
            )
        };
        if let Some(selection) = selection {
            self.select(selection);
        }
    }

    pub fn focus_diagnostic(&mut self, index: usize) -> bool {
        let Some(target) = self
            .diagnostics
            .get(index)
            .and_then(|diagnostic| diagnostic.target.clone())
        else {
            return false;
        };
        self.focus_validation_target(&target);
        true
    }

    fn run_validation(&mut self) -> Option<bool> {
        let (mesh, config, _) = self.synced_workflow_inputs()?;
        let issues = validate(&mesh, &config);
        let diagnostics_to_add: Vec<Diagnostic> = issues
            .iter()
            .map(diagnostics::validation_diagnostic)
            .collect();
        self.diagnostics.extend(diagnostics_to_add);
        if let Some(first) = issues.first() {
            self.focus_validation_target(&first.target);
            self.push_info(strings::msg_check_model_issues(issues.len()));
            self.last_validation = Some(issues);
            Some(false)
        } else {
            self.push_info(strings::MSG_CHECK_MODEL_VALID);
            self.last_validation = Some(Vec::new());
            Some(true)
        }
    }

    /// Run full core validation and record structured Validate diagnostics.
    ///
    /// Returns `true` when the model has no validation errors.
    pub fn check_model(&mut self) -> bool {
        if let Some(blocker) = self.workflow_blocker() {
            self.push_error(strings::msg_cannot_check_model(blocker));
            return false;
        }
        self.run_validation().unwrap_or(false)
    }

    /// Validate, then run `LinearStaticAnalysis::solve` in a background job.
    ///
    /// Returns `true` when a Solve job was submitted. The result is delivered
    /// through `poll_jobs`; no files are written by the GUI.
    pub fn solve(&mut self) -> bool {
        if let Some(blocker) = self.workflow_blocker() {
            self.push_error(strings::msg_cannot_solve(blocker));
            return false;
        }
        match self.run_validation() {
            Some(true) => {}
            Some(false) | None => return false,
        }
        let Some((mesh, config, case_path)) = self.synced_workflow_inputs() else {
            self.push_error(strings::MSG_CANNOT_SOLVE_INVALID_MATERIAL);
            return false;
        };
        if let Some(project) = &mut self.project {
            project.analysis_result = None;
            project.result_stale = false;
        }
        self.clear_result_view();
        let job_id = self.jobs.submit_custom(move |_control, emit| {
            emit(JobProgress::Stage(
                strings::STAGE_SOLVING_LINEAR_SYSTEM.into(),
            ));
            let outcome = match LinearStaticAnalysis::solve(&mesh, &config) {
                Ok(result) => {
                    let cache = if validate_result(&mesh, &result).is_ok() {
                        emit(JobProgress::Stage(
                            strings::STAGE_PREPARING_RESULT_CACHE.into(),
                        ));
                        Some(ResultCache::prepare_all(mesh.dim, &result))
                    } else {
                        None
                    };
                    PreparedSolveOutcome {
                        result: Ok(result),
                        cache,
                    }
                }
                Err(error) => PreparedSolveOutcome {
                    result: Err(error),
                    cache: None,
                },
            };
            Box::new(outcome) as crate::jobs::JobPayload
        });
        self.pending_solve_job = Some(PendingSolveJob {
            job_id,
            case_path,
            start_step_revision: self.step_revision,
        });
        self.solve_task_state = Some(SolveTaskState {
            stage: strings::STAGE_SOLVING_LINEAR_SYSTEM.into(),
        });
        self.push_info(strings::SOLVING);
        true
    }

    /// Read-only access for viewport painting, projection, and math tests.
    pub fn viewport(&self) -> &Viewport {
        &self.viewport
    }

    pub fn viewport_mut(&mut self) -> &mut Viewport {
        &mut self.viewport
    }

    pub(crate) fn mesh_metrics(&self) -> Option<MeshMetrics> {
        self.project.as_ref().and_then(ProjectState::mesh_metrics)
    }

    pub fn mesh_task_state(&self) -> Option<&MeshTaskState> {
        self.mesh_task_state.as_ref()
    }

    pub fn open_mesh_stage(&self) -> Option<&str> {
        self.open_mesh_stage.as_deref()
    }

    pub fn import_state(&self) -> Option<&MeshTaskState> {
        self.mesh_task_state
            .as_ref()
            .filter(|state| state.kind == MeshJobKind::Import)
    }

    pub fn generate_state(&self) -> Option<&MeshTaskState> {
        self.mesh_task_state
            .as_ref()
            .filter(|state| state.kind == MeshJobKind::Generate)
    }

    pub fn mesh_overwrite_prompt(&self) -> Option<&PendingMeshOverwrite> {
        self.pending_mesh_overwrite.as_ref()
    }

    pub fn is_importing_mesh(&self) -> bool {
        self.pending_mesh_job
            .as_ref()
            .is_some_and(|job| job.kind == MeshJobKind::Import)
    }

    pub fn is_generating_mesh(&self) -> bool {
        self.pending_mesh_job
            .as_ref()
            .is_some_and(|job| job.kind == MeshJobKind::Generate)
    }

    pub fn is_mesh_job_running(&self) -> bool {
        self.pending_mesh_job.is_some()
    }

    pub fn generate_dialog_open(&self) -> bool {
        self.generate_dialog_open
    }

    pub fn open_generate_dialog(&mut self) {
        if self.reject_while_solving(strings::ACTION_GENERATE_MESH) {
            return;
        }
        if self.project.is_none() {
            self.push_error(strings::MSG_CANNOT_GENERATE_MESH_NO_CASE);
            return;
        }
        if self.is_loading_mesh() || self.is_mesh_job_running() {
            self.push_error(strings::MSG_CANNOT_GENERATE_MESH_IN_PROGRESS);
            return;
        }
        self.generate_dialog_open = true;
    }

    pub fn close_generate_dialog(&mut self) {
        self.generate_dialog_open = false;
    }

    pub fn generate_max_size_text(&self) -> &str {
        &self.generate_max_size_text
    }

    pub fn set_generate_max_size_text(&mut self, text: impl Into<String>) {
        self.generate_max_size_text = text.into();
    }

    pub fn parse_generate_max_size(&self) -> Result<Option<f64>, String> {
        parse_mesh_size_text(&self.generate_max_size_text)
    }

    pub fn generate_max_size_error(&self) -> Option<String> {
        self.parse_generate_max_size().err()
    }

    pub fn is_cancelling_mesh_load(&self) -> bool {
        self.open_cancelling
    }

    /// Request cancellation of the running open-case Mesh job (including a
    /// Gmsh 4.x/binary conversion subprocess).
    pub fn cancel_mesh_load(&mut self) {
        let Some(pending) = &self.pending_open else {
            return;
        };
        if !self.open_cancelling {
            self.jobs.cancel(pending.job_id);
            self.open_cancelling = true;
            self.push_info(strings::CANCELLING_MESH_LOAD);
        }
    }

    pub fn viewport_highlight(&self) -> Highlight {
        if let Some(pick) = self.target_pick
            && let Some(group) = pick.hovered_group
        {
            return Highlight::PhysicalGroup(group);
        }
        match self.selection {
            TreeSelection::PhysicalGroup(index) => Highlight::PhysicalGroup(index),
            TreeSelection::Node(index) => Highlight::Node(index),
            TreeSelection::Material
            | TreeSelection::Mesh
            | TreeSelection::BodyForce
            | TreeSelection::Solve => Highlight::None,
            TreeSelection::Results => self
                .probed_result_node
                .map(Highlight::Node)
                .unwrap_or(Highlight::None),
            TreeSelection::Dirichlet(_)
            | TreeSelection::SurfaceTraction(_)
            | TreeSelection::NodalForce(_) => self.bc_load_highlight(),
        }
    }

    /// Pick in the viewport and apply the resulting selection to AppState.
    pub fn pick_viewport(
        &mut self,
        screen: [f64; 2],
        viewport_size: [f64; 2],
    ) -> Option<ViewportEvent> {
        if self.selection == TreeSelection::Results {
            self.pick_results_viewport(screen, viewport_size);
            return None;
        }
        if let Some(pick) = self.target_pick {
            return self.pick_target_group(screen, viewport_size, pick);
        }
        let event = self.viewport.pick(screen, viewport_size)?;
        self.apply_viewport_event(event);
        Some(event)
    }

    fn pick_target_group(
        &mut self,
        screen: [f64; 2],
        viewport_size: [f64; 2],
        pick: TargetPickState,
    ) -> Option<ViewportEvent> {
        let index = self
            .viewport
            .pick_group_filtered(screen, viewport_size, pick.dimension)?;
        let (dimension, key) = {
            let mesh = self.project.as_ref()?.mesh.as_ref()?;
            let group = mesh.physical_groups.get(index)?;
            (
                group.dimension,
                crate::bc_loads::physical_group_key(group, &mesh.physical_groups),
            )
        };
        if dimension != pick.dimension {
            return None;
        }
        match pick.target {
            TargetPickTarget::Dirichlet(item) => {
                if self
                    .project
                    .as_ref()
                    .and_then(|project| project.config.dirichlet.get(item))
                    .is_none()
                {
                    self.target_pick = None;
                    return None;
                }
                self.set_dirichlet_group(item, Some(key));
            }
            TargetPickTarget::SurfaceTraction(item) => {
                if self
                    .project
                    .as_ref()
                    .and_then(|project| project.config.surface_tractions.get(item))
                    .is_none()
                {
                    self.target_pick = None;
                    return None;
                }
                self.set_surface_traction_group(item, Some(key));
            }
        }
        self.target_pick = None;
        Some(ViewportEvent::SelectPhysicalGroup(index))
    }

    /// Apply a viewport selection event; invalid indices are ignored.
    pub fn apply_viewport_event(&mut self, event: ViewportEvent) {
        if self.is_solving() {
            return;
        }
        let Some((group_count, node_count)) = self
            .project
            .as_ref()
            .and_then(|project| project.mesh.as_ref())
            .map(|mesh| (mesh.physical_groups.len(), mesh.nodes.len()))
        else {
            return;
        };
        match event {
            ViewportEvent::SelectPhysicalGroup(index) if index < group_count => {
                let group_key = self
                    .project
                    .as_ref()
                    .and_then(|project| project.mesh.as_ref())
                    .and_then(|mesh| {
                        mesh.physical_groups.get(index).map(|group| {
                            crate::bc_loads::physical_group_key(group, &mesh.physical_groups)
                        })
                    });
                match self.selection {
                    TreeSelection::Dirichlet(item) => {
                        self.set_dirichlet_group(item, group_key);
                    }
                    TreeSelection::SurfaceTraction(item) => {
                        self.set_surface_traction_group(item, group_key);
                    }
                    _ => self.select(TreeSelection::PhysicalGroup(index)),
                }
            }
            ViewportEvent::SelectNode(index) if index < node_count => match self.selection {
                TreeSelection::Dirichlet(item) => {
                    self.set_dirichlet_use_node(item, true);
                    self.set_dirichlet_node_text(item, index.to_string());
                }
                TreeSelection::NodalForce(item) => {
                    self.set_nodal_force_node_text(item, index.to_string());
                }
                _ => self.select(TreeSelection::Node(index)),
            },
            ViewportEvent::SelectPhysicalGroup(_) | ViewportEvent::SelectNode(_) => {}
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.project.as_ref().is_some_and(|project| project.dirty)
    }

    pub fn is_loading_mesh(&self) -> bool {
        self.pending_open.is_some()
    }

    pub fn mesh_dim(&self) -> Option<usize> {
        self.project
            .as_ref()
            .and_then(|project| project.mesh.as_ref())
            .map(|mesh| mesh.dim)
    }

    /// Cached read-only Geometry Descriptors for the current Mesh groups.
    pub fn group_descriptors(&self) -> &[GroupDescriptor] {
        self.project
            .as_ref()
            .map_or(&[], |project| project.group_descriptors())
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn material_editor(&self) -> &MaterialEditor {
        &self.material_editor
    }

    pub fn material_errors(&self) -> MaterialErrors {
        self.material_editor.errors(self.mesh_dim())
    }

    pub fn body_force(&self) -> Option<[f64; 3]> {
        self.project
            .as_ref()
            .map(|project| project.config.body_force)
    }

    pub fn dirty_prompt(&self) -> Option<&PendingAction> {
        self.dirty_prompt.as_ref()
    }

    /// Whether any modal dialog is currently open (including inline dirty and
    /// overwrite prompts); when true, only the modal handles Escape.
    pub fn any_modal_open(&self) -> bool {
        self.dirty_prompt.is_some()
            || self.pending_mesh_overwrite.is_some()
            || self.generate_dialog_open
            || self.example_picker_open
            || self.example_conflict.is_some()
            || self.start_cad_mesh_dialog.is_some()
    }

    /// Request a Fit View on the next layout pass (global `F` shortcut).
    pub fn request_fit_view(&mut self) {
        if self.mesh_dim().is_some() {
            self.fit_view_requested = true;
        }
    }

    pub(crate) fn take_fit_view_request(&mut self) -> bool {
        std::mem::take(&mut self.fit_view_requested)
    }

    /// Prompt for a new Analysis Case path (native dialog in production).
    pub fn pick_new_case_path(&self) -> Option<PathBuf> {
        self.prompt_file_dialog(FileDialogKind::NewCase)
    }

    /// Prompt for an existing Analysis Case path (native dialog in production).
    pub fn pick_open_case_path(&self) -> Option<PathBuf> {
        self.prompt_file_dialog(FileDialogKind::OpenCase)
    }

    /// Prompt for a Save As path, starting next to the current case when set.
    pub fn pick_save_as_path(&self) -> Option<PathBuf> {
        self.prompt_file_dialog(FileDialogKind::SaveAs)
    }

    fn prompt_file_dialog(&self, kind: FileDialogKind) -> Option<PathBuf> {
        let current_case = self
            .project
            .as_ref()
            .map(|project| project.case_path.as_path());
        if let Some(provider) = &self.file_dialog_provider {
            return provider(kind, current_case);
        }
        match kind {
            FileDialogKind::NewCase => rfd::FileDialog::new()
                .add_filter(strings::FILTER_ANALYSIS_CASE, &["json"])
                .set_file_name("case.json")
                .save_file(),
            FileDialogKind::OpenCase => rfd::FileDialog::new()
                .add_filter(strings::FILTER_ANALYSIS_CASE, &["json"])
                .pick_file(),
            FileDialogKind::SaveAs => {
                let mut dialog = rfd::FileDialog::new()
                    .add_filter(strings::FILTER_ANALYSIS_CASE, &["json"])
                    .set_file_name("case.json");
                if let Some(parent) = current_case
                    .and_then(Path::parent)
                    .filter(|path| !path.as_os_str().is_empty())
                {
                    dialog = dialog.set_directory(parent);
                }
                dialog.save_file()
            }
        }
    }

    pub fn close_approved(&self) -> bool {
        self.close_approved
    }

    pub fn take_close_command(&mut self) -> bool {
        let should_close = self.should_close;
        self.should_close = false;
        should_close
    }

    pub fn can_save(&self) -> bool {
        let Some(project) = &self.project else {
            return false;
        };
        let Some(mesh) = &project.mesh else {
            return false;
        };
        self.material_editor.spec(Some(mesh.dim)).is_some()
            && !self.has_bc_parse_errors()
            && !self.has_non_finite_bc_load_values()
            && !self.is_solving()
    }

    pub(crate) fn reject_while_solving(&mut self, action: &str) -> bool {
        if self.is_solving() {
            self.push_error(strings::msg_reject_while_solving(action));
            true
        } else {
            false
        }
    }

    fn handle_solve_job_event(&mut self, event: JobEvent) {
        match event.output {
            JobOutput::Progress(JobProgress::Stage(stage)) => {
                if let Some(state) = &mut self.solve_task_state {
                    state.stage = stage.clone();
                }
                self.push_info(strings::msg_solve_stage(&stage));
            }
            JobOutput::Progress(JobProgress::Log(line)) => {
                self.push_info(line);
            }
            JobOutput::Custom(payload) => {
                let Some(pending) = self.pending_solve_job.take() else {
                    return;
                };
                let start_step_revision = pending.start_step_revision;
                self.solve_task_state = None;
                let (result, prepared_cache) = match payload.downcast::<PreparedSolveOutcome>() {
                    Ok(outcome) => {
                        let outcome = *outcome;
                        (outcome.result, outcome.cache)
                    }
                    Err(payload) => match payload.downcast::<Result<AnalysisResult, FemError>>() {
                        Ok(result) => (*result, None),
                        Err(_) => {
                            self.push_error(strings::MSG_SOLVE_UNEXPECTED_OUTPUT);
                            return;
                        }
                    },
                };
                if self
                    .project
                    .as_ref()
                    .is_none_or(|project| project.case_path != pending.case_path)
                {
                    self.push_warning(strings::MSG_SOLVE_FINISHED_CASE_CHANGED);
                    return;
                }
                match result {
                    Ok(result) => match self.install_solve_result(result, prepared_cache) {
                        Ok(()) => {
                            let max_displacement = self
                                .project
                                .as_ref()
                                .and_then(|project| project.analysis_result.as_ref())
                                .map(|result| result.report.max_displacement_norm)
                                .unwrap_or(0.0);
                            self.push_info(strings::msg_solve_succeeded(max_displacement));
                            if self.step_revision == start_step_revision {
                                self.auto_advance_step(WorkflowStep::Results);
                            }
                        }
                        Err(error) => {
                            if let Some(project) = &mut self.project {
                                project.analysis_result = None;
                                project.result_stale = false;
                            }
                            self.clear_result_view();
                            self.diagnostics.push(Diagnostic {
                                severity: DiagnosticSeverity::Error,
                                phase: DiagnosticPhase::Solve,
                                code: Some("RESULT_INTEGRITY_ERROR".into()),
                                message: strings::msg_result_integrity_failed(&error),
                                target: None,
                                detail: None,
                            });
                        }
                    },
                    Err(error) => {
                        if let Some(project) = &mut self.project {
                            project.analysis_result = None;
                            project.result_stale = false;
                        }
                        self.clear_result_view();
                        let diagnostic = diagnostics::solve_diagnostic(&error);
                        self.push_phase_diagnostic(diagnostic);
                    }
                }
            }
        }
    }

    fn reject_while_loading(&mut self, action: &str) -> bool {
        if self.is_loading_mesh() || self.is_importing_mesh() || self.is_generating_mesh() {
            self.push_error(strings::msg_reject_while_loading(action));
            true
        } else {
            false
        }
    }

    /// Request importing a `.msh` file into the open Analysis Case directory.
    ///
    /// The current project and Mesh remain intact until the import job succeeds.
    /// If the target file name already exists in the project directory (and is
    /// not the same file as the input), an overwrite prompt is raised first.
    pub fn request_import_mesh(&mut self, input: impl Into<PathBuf>) {
        let _ = self.request_import_mesh_with_success(input, None);
    }

    fn request_import_mesh_with_success(
        &mut self,
        input: impl Into<PathBuf>,
        start_success: Option<StartSuccessTarget>,
    ) -> bool {
        let input = input.into();
        if self.reject_while_solving(strings::ACTION_IMPORT_MESH) {
            return false;
        }
        if self.is_loading_mesh() {
            self.push_error(strings::MSG_CANNOT_IMPORT_MESH_WHILE_LOADING);
            return false;
        }
        if self.is_importing_mesh() {
            self.push_error(strings::MSG_CANNOT_IMPORT_MESH_WHILE_IMPORTING);
            return false;
        }
        if self.is_generating_mesh() {
            self.push_error(strings::MSG_CANNOT_IMPORT_MESH_WHILE_GENERATING);
            return false;
        }
        let Some(case_path) = self
            .project
            .as_ref()
            .map(|project| project.case_path.clone())
        else {
            self.push_error(strings::MSG_CANNOT_IMPORT_MESH_NO_CASE);
            return false;
        };
        if !input.is_file() {
            let error = GmshError::Io(strings::msg_mesh_file_missing(&input.display().to_string()));
            self.push_gmsh_error("", &error);
            return false;
        }
        let project_dir = self.project_dir();
        self.begin_import_mesh(case_path, project_dir, input, start_success)
    }

    fn begin_import_mesh(
        &mut self,
        case_path: PathBuf,
        project_dir: PathBuf,
        input: PathBuf,
        start_success: Option<StartSuccessTarget>,
    ) -> bool {
        let Some(file_name) = input.file_name().map(ToOwned::to_owned) else {
            self.push_error(strings::MSG_CANNOT_IMPORT_NO_FILENAME);
            return false;
        };
        let target = project_dir.join(&file_name);
        if target.exists() && !mesh_import::same_file(&input, &target) {
            self.pending_mesh_overwrite = Some(PendingMeshOverwrite {
                input,
                target,
                project_dir,
                action: PendingOverwriteAction::Import { start_success },
            });
            return true;
        }
        let allow_overwrite = target.exists();
        self.start_import_mesh_job(
            case_path,
            project_dir,
            input,
            allow_overwrite,
            start_success,
        )
    }

    /// Request generating a Mesh from STEP/STP, BREP, or `.geo`.
    ///
    /// The optional global `MeshSizeMax` comes from the Generate Mesh dialog
    /// draft (empty = Gmsh auto). Validation and overwrite confirmation happen
    /// before a background job is submitted.
    pub fn request_generate_mesh(&mut self, geometry: impl Into<PathBuf>) {
        let _ = self.request_generate_mesh_with_success(geometry, None);
    }

    fn request_generate_mesh_with_success(
        &mut self,
        geometry: impl Into<PathBuf>,
        start_success: Option<StartSuccessTarget>,
    ) -> bool {
        let geometry = geometry.into();
        if self.reject_while_solving(strings::ACTION_GENERATE_MESH) {
            return false;
        }
        if self.is_loading_mesh() {
            self.push_error(strings::MSG_CANNOT_GENERATE_MESH_WHILE_LOADING);
            return false;
        }
        if self.is_importing_mesh() {
            self.push_error(strings::MSG_CANNOT_GENERATE_MESH_WHILE_IMPORTING);
            return false;
        }
        if self.is_generating_mesh() {
            self.push_error(strings::MSG_CANNOT_GENERATE_MESH_WHILE_GENERATING);
            return false;
        }
        let Some(case_path) = self
            .project
            .as_ref()
            .map(|project| project.case_path.clone())
        else {
            self.push_error(strings::MSG_CANNOT_GENERATE_MESH_NO_CASE);
            return false;
        };
        let max_element_size = match self.parse_generate_max_size() {
            Ok(value) => value,
            Err(error) => {
                self.push_error(format!("无法生成 Mesh：{error}"));
                return false;
            }
        };
        if let Err(error) = gmsh::classify_geometry(&geometry) {
            self.push_gmsh_error(strings::MSG_MESH_GENERATION_FAILED, &error);
            return false;
        }
        if !geometry.is_file() {
            let error = GmshError::Io(strings::msg_geometry_file_missing(
                &geometry.display().to_string(),
            ));
            self.push_gmsh_error(strings::MSG_MESH_GENERATION_FAILED, &error);
            return false;
        }
        let project_dir = self.project_dir();
        self.begin_generate_mesh(
            case_path,
            project_dir,
            geometry,
            max_element_size,
            start_success,
        )
    }

    fn begin_generate_mesh(
        &mut self,
        case_path: PathBuf,
        project_dir: PathBuf,
        geometry: PathBuf,
        max_element_size: Option<f64>,
        start_success: Option<StartSuccessTarget>,
    ) -> bool {
        let (target, _relative) =
            match mesh_generate::generated_mesh_target(&geometry, &project_dir) {
                Ok(target) => target,
                Err(error) => {
                    self.push_gmsh_error(strings::MSG_MESH_GENERATION_FAILED, &error);
                    return false;
                }
            };
        self.generate_dialog_open = false;
        if target.exists() {
            self.pending_mesh_overwrite = Some(PendingMeshOverwrite {
                input: geometry,
                target,
                project_dir,
                action: PendingOverwriteAction::Generate {
                    max_element_size,
                    start_success,
                },
            });
            return true;
        }
        self.start_generate_mesh_job(
            case_path,
            project_dir,
            geometry,
            max_element_size,
            false,
            start_success,
        )
    }

    /// Resolve the overwrite confirmation for import or mesh generation.
    pub fn resolve_mesh_overwrite(&mut self, overwrite: bool) {
        let Some(pending) = self.pending_mesh_overwrite.take() else {
            return;
        };
        if !overwrite {
            let operation = match pending.action {
                PendingOverwriteAction::Import { .. } => strings::MSG_MESH_IMPORT_OPERATION,
                PendingOverwriteAction::Generate { .. } => strings::MSG_MESH_GENERATION_OPERATION,
            };
            self.push_info(strings::msg_mesh_overwrite_cancelled(
                operation,
                &pending.target.display().to_string(),
            ));
            return;
        }
        match pending.action {
            PendingOverwriteAction::Import { start_success } => {
                let _ =
                    self.start_import_mesh(pending.input, pending.project_dir, true, start_success);
            }
            PendingOverwriteAction::Generate {
                max_element_size,
                start_success,
            } => {
                let _ = self.start_generate_mesh(
                    pending.input,
                    pending.project_dir,
                    max_element_size,
                    true,
                    start_success,
                );
            }
        }
    }

    fn project_dir(&self) -> PathBuf {
        self.project
            .as_ref()
            .and_then(|project| project.case_path.parent())
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    }

    fn start_import_mesh(
        &mut self,
        input: PathBuf,
        project_dir: PathBuf,
        allow_overwrite: bool,
        start_success: Option<StartSuccessTarget>,
    ) -> bool {
        let Some(case_path) = self
            .project
            .as_ref()
            .map(|project| project.case_path.clone())
        else {
            self.push_error(strings::MSG_CANNOT_IMPORT_MESH_NO_CASE);
            return false;
        };
        self.start_import_mesh_job(
            case_path,
            project_dir,
            input,
            allow_overwrite,
            start_success,
        )
    }

    fn start_import_mesh_job(
        &mut self,
        case_path: PathBuf,
        project_dir: PathBuf,
        input: PathBuf,
        allow_overwrite: bool,
        start_success: Option<StartSuccessTarget>,
    ) -> bool {
        let Some(file_name) = input.file_name().map(ToOwned::to_owned) else {
            self.push_error(strings::MSG_CANNOT_IMPORT_NO_FILENAME);
            return false;
        };
        let target = project_dir.join(file_name);
        let input_for_worker = input.clone();
        let project_dir_for_worker = project_dir.clone();
        let config = self.gmsh_config.clone();
        let job_id = self.jobs.submit_custom(move |control, emit| {
            let mut progress = |event: ImportProgress| {
                emit_import_progress(&mut *emit, event);
            };
            let result = mesh_import::import_mesh(
                &input_for_worker,
                &project_dir_for_worker,
                &config,
                allow_overwrite,
                &|| control.is_cancelled(),
                &mut progress,
            )
            .map(|imported| {
                let mut stage = |stage: &str| emit(JobProgress::Stage(stage.to_string()));
                let prepared = mesh_prepare::prepare_mesh_view(imported.mesh, &mut stage);
                PreparedImportedMesh {
                    prepared,
                    relative_mesh_path: imported.relative_mesh_path,
                    converted: imported.converted,
                }
            });
            Box::new(result) as crate::jobs::JobPayload
        });
        self.pending_mesh_job = Some(PendingMeshJob {
            job_id,
            case_path,
            kind: MeshJobKind::Import,
            input: input.clone(),
            target,
            start_step_revision: self.step_revision,
            start_success,
        });
        self.mesh_task_state = Some(MeshTaskState {
            kind: MeshJobKind::Import,
            stage: strings::MSG_START_IMPORTING.into(),
            logs: Vec::new(),
            cancelling: false,
        });
        self.push_info(strings::msg_importing_mesh(&input.display().to_string()));
        true
    }

    fn start_generate_mesh(
        &mut self,
        geometry: PathBuf,
        project_dir: PathBuf,
        max_element_size: Option<f64>,
        allow_overwrite: bool,
        start_success: Option<StartSuccessTarget>,
    ) -> bool {
        let Some(case_path) = self
            .project
            .as_ref()
            .map(|project| project.case_path.clone())
        else {
            self.push_error(strings::MSG_CANNOT_GENERATE_MESH_NO_CASE);
            return false;
        };
        self.start_generate_mesh_job(
            case_path,
            project_dir,
            geometry,
            max_element_size,
            allow_overwrite,
            start_success,
        )
    }

    fn start_generate_mesh_job(
        &mut self,
        case_path: PathBuf,
        project_dir: PathBuf,
        geometry: PathBuf,
        max_element_size: Option<f64>,
        allow_overwrite: bool,
        start_success: Option<StartSuccessTarget>,
    ) -> bool {
        let (target, _relative) =
            match mesh_generate::generated_mesh_target(&geometry, &project_dir) {
                Ok(target) => target,
                Err(error) => {
                    self.push_gmsh_error(strings::MSG_MESH_GENERATION_FAILED, &error);
                    return false;
                }
            };
        let geometry_for_worker = geometry.clone();
        let project_dir_for_worker = project_dir.clone();
        let config = self.gmsh_config.clone();
        let job_id = self.jobs.submit_custom(move |control, emit| {
            let mut progress = |event: ImportProgress| {
                emit_import_progress(&mut *emit, event);
            };
            let result = mesh_generate::generate_mesh_to_project(
                &geometry_for_worker,
                &project_dir_for_worker,
                max_element_size,
                &config,
                allow_overwrite,
                &|| control.is_cancelled(),
                &mut progress,
            )
            .map(|imported| {
                let mut stage = |stage: &str| emit(JobProgress::Stage(stage.to_string()));
                let prepared = mesh_prepare::prepare_mesh_view(imported.mesh, &mut stage);
                PreparedImportedMesh {
                    prepared,
                    relative_mesh_path: imported.relative_mesh_path,
                    converted: imported.converted,
                }
            });
            Box::new(result) as crate::jobs::JobPayload
        });
        self.pending_mesh_job = Some(PendingMeshJob {
            job_id,
            case_path,
            kind: MeshJobKind::Generate,
            input: geometry.clone(),
            target,
            start_step_revision: self.step_revision,
            start_success,
        });
        self.mesh_task_state = Some(MeshTaskState {
            kind: MeshJobKind::Generate,
            stage: strings::MSG_START_GENERATING.into(),
            logs: Vec::new(),
            cancelling: false,
        });
        self.push_info(strings::msg_generating_mesh(
            &geometry.display().to_string(),
        ));
        true
    }

    /// Request cancellation of the running Mesh import or generation job.
    pub fn cancel_mesh_job(&mut self) {
        let Some(pending) = &self.pending_mesh_job else {
            return;
        };
        self.jobs.cancel(pending.job_id);
        if !self
            .mesh_task_state
            .as_ref()
            .is_some_and(|state| state.cancelling)
        {
            if let Some(state) = &mut self.mesh_task_state {
                state.stage = match state.kind {
                    MeshJobKind::Import => strings::CANCELLING_MESH_IMPORT.into(),
                    MeshJobKind::Generate => strings::CANCELLING_MESH_GENERATION.into(),
                };
                state.cancelling = true;
            }
            self.push_info(strings::MSG_CANCELLING_MESH_JOB);
        }
    }

    /// Request creation of a draft Analysis Case at `case_path`.
    ///
    /// If the current project is dirty, this opens the unsaved-changes prompt
    /// instead of applying the action immediately.
    pub fn request_new_case(&mut self, case_path: impl Into<PathBuf>) {
        if self.reject_while_solving(strings::ACTION_CREATE_NEW_CASE)
            || self.reject_while_loading(strings::ACTION_CREATE_NEW_CASE)
        {
            return;
        }
        let case_path = case_path.into();
        if self.is_dirty() {
            self.dirty_prompt = Some(PendingAction::New { path: case_path });
        } else {
            self.new_case_at(case_path);
        }
    }

    /// Apply New Analysis Case immediately (dirty confirmation already resolved).
    pub fn new_case_at(&mut self, case_path: impl Into<PathBuf>) {
        let case_path = case_path.into();
        if let Some(pending) = self.pending_mesh_job.take() {
            self.jobs.cancel(pending.job_id);
        }
        self.pending_mesh_overwrite = None;
        self.mesh_task_state = None;
        self.install_new_case_state(case_path);
    }

    /// Install a fresh draft Analysis Case without disturbing a Mesh job that
    /// was already started for its `case_path`.
    fn install_new_case_state(&mut self, case_path: PathBuf) {
        self.dirty_prompt = None;
        self.pending_open = None;
        self.generate_dialog_open = false;
        self.generate_max_size_text.clear();
        self.open_cancelling = false;
        self.open_mesh_stage = None;
        self.last_validation = None;
        self.target_pick = None;
        self.result_display = ResultDisplayState::new(2);
        self.clear_result_view();
        self.viewport.clear_mesh();
        self.project = Some(ProjectState {
            case_path: case_path.clone(),
            config: CaseConfig {
                mesh_path: PathBuf::new(),
                material: MaterialSpec {
                    model: MaterialModel::LinearElastic,
                    youngs_modulus: 0.0,
                    poisson_ratio: 0.0,
                    kind: ElasticityKind::PlaneStress,
                    yield_stress: None,
                    hardening_modulus: None,
                },
                dirichlet: Vec::new(),
                surface_tractions: Vec::new(),
                nodal_forces: Vec::new(),
                body_force: [0.0; 3],
                output_vtu: None,
                output_json: None,
                nonlinear: None,
                fracture: None,
                shell: None,
                contact: None,
            },
            mesh: None,
            metrics: None,
            group_descriptors: Vec::new(),
            dirty: true,
            analysis_result: None,
            result_stale: false,
        });
        self.material_editor = MaterialEditor::draft();
        self.step_revision = self.step_revision.wrapping_add(1);
        self.select(TreeSelection::Material);
        // A new draft always lands on the Mesh step even though the Inspector
        // shows the Material form to guide setup.
        self.workflow_step = WorkflowStep::Mesh;
        self.push_info(strings::msg_new_case_draft(
            &case_path.display().to_string(),
        ));
    }

    /// Request opening an Analysis Case at `case_path`, prompting if dirty.
    pub fn request_open_case(&mut self, case_path: impl Into<PathBuf>) {
        if self.reject_while_solving(strings::ACTION_OPEN_ANOTHER_CASE)
            || self.reject_while_loading(strings::ACTION_OPEN_ANOTHER_CASE)
        {
            return;
        }
        let case_path = case_path.into();
        if self.is_dirty() {
            if let Err(error) = project_io::reject_unsupported_config(&case_path) {
                self.push_error(error);
                return;
            }
            self.dirty_prompt = Some(PendingAction::Open { path: case_path });
        } else {
            self.open_case_at(case_path);
        }
    }

    /// Begin opening an Analysis Case; the Mesh is loaded by a background job
    /// and the current project stays intact until that job succeeds.
    pub fn open_case_at(&mut self, case_path: impl Into<PathBuf>) {
        let case_path = case_path.into();
        let config = match project_io::load_config(&case_path) {
            Ok(config) => config,
            Err(error) => {
                self.push_error(error);
                return;
            }
        };
        self.dirty_prompt = None;
        if let Some(pending) = self.pending_mesh_job.take() {
            self.jobs.cancel(pending.job_id);
        }
        self.pending_mesh_overwrite = None;
        self.mesh_task_state = None;
        self.open_mesh_stage = None;
        self.generate_dialog_open = false;
        self.generate_max_size_text.clear();
        self.target_pick = None;
        let input = config.mesh_path.clone();
        let gmsh_config = self.gmsh_config.clone();
        let job_id = self.jobs.submit_custom(move |control, emit| {
            emit(JobProgress::Stage(strings::MSG_LOADING_MESH_STAGE.into()));
            let mut progress = |event: ImportProgress| {
                emit_import_progress(&mut *emit, event);
            };
            let outcome = match mesh_import::load_mesh_for_open(
                &input,
                &gmsh_config,
                &|| control.is_cancelled(),
                &mut progress,
            ) {
                Ok(mesh) => {
                    let mut stage = |stage: &str| emit(JobProgress::Stage(stage.to_string()));
                    let prepared = mesh_prepare::prepare_mesh_view(mesh, &mut stage);
                    OpenMeshOutcome::Loaded(Box::new(prepared))
                }
                Err(GmshError::Cancelled) => OpenMeshOutcome::Cancelled,
                Err(error) => {
                    let message = strings::msg_failed_to_load_mesh(
                        &input.display().to_string(),
                        &error.to_string(),
                    );
                    OpenMeshOutcome::Failed { error, message }
                }
            };
            Box::new(outcome) as crate::jobs::JobPayload
        });
        self.open_mesh_stage = Some(strings::MSG_LOADING_MESH_STAGE.into());
        self.pending_open = Some(PendingOpen {
            job_id,
            case_path: case_path.clone(),
            config,
            start_step_revision: self.step_revision,
        });
        self.open_cancelling = false;
        self.push_info(strings::msg_opening_case(&case_path.display().to_string()));
    }

    /// Poll completed background jobs on the UI thread and apply their effects.
    pub fn poll_jobs(&mut self) {
        for event in self.jobs.poll() {
            self.handle_job_event(event);
        }
        self.poll_gpu_errors();
    }

    fn poll_gpu_errors(&mut self) {
        let current = self.viewport.gpu_error();
        if current == self.last_gpu_error {
            return;
        }
        if let Some(error) = &current {
            self.diagnostics.push(Diagnostic {
                severity: DiagnosticSeverity::Error,
                phase: DiagnosticPhase::General,
                code: Some(error.code().into()),
                message: error.message(),
                target: None,
                detail: None,
            });
        }
        self.last_gpu_error = current;
    }

    fn handle_job_event(&mut self, event: JobEvent) {
        if self
            .pending_open
            .as_ref()
            .is_some_and(|pending| pending.job_id == event.id)
        {
            self.handle_open_job_event(event);
            return;
        }
        if self
            .pending_mesh_job
            .as_ref()
            .is_some_and(|pending| pending.job_id == event.id)
        {
            self.handle_mesh_job_event(event);
            return;
        }
        if self
            .pending_solve_job
            .as_ref()
            .is_some_and(|pending| pending.job_id == event.id)
        {
            self.handle_solve_job_event(event);
        }
    }

    fn handle_open_job_event(&mut self, event: JobEvent) {
        let pending = self.pending_open.take().expect("matched pending open");
        match event.output {
            JobOutput::Progress(JobProgress::Stage(stage)) => {
                self.pending_open = Some(pending);
                self.open_mesh_stage = Some(stage.clone());
                self.push_info(strings::msg_mesh_load_stage(&stage));
            }
            JobOutput::Progress(JobProgress::Log(line)) => {
                self.pending_open = Some(pending);
                self.push_info(line);
            }
            JobOutput::Custom(payload) => {
                self.open_cancelling = false;
                self.open_mesh_stage = None;
                let outcome = match payload.downcast::<OpenMeshOutcome>() {
                    Ok(outcome) => *outcome,
                    Err(_) => {
                        self.push_error(strings::MSG_UNEXPECTED_MESH_LOAD_OUTPUT);
                        return;
                    }
                };
                match outcome {
                    OpenMeshOutcome::Loaded(prepared) => self.apply_opened_mesh(pending, *prepared),
                    OpenMeshOutcome::Cancelled => {
                        let message = strings::msg_mesh_load_cancelled(
                            &pending.config.mesh_path.display().to_string(),
                        );
                        self.push_gmsh_message(
                            DiagnosticSeverity::Warning,
                            "GMSH_CANCELLED",
                            message,
                        );
                    }
                    OpenMeshOutcome::Failed { error, message } => {
                        let mut diagnostic = diagnostics::gmsh_error_diagnostic(
                            "",
                            &error,
                            DiagnosticSeverity::Error,
                        );
                        diagnostic.message = message;
                        self.push_phase_diagnostic(diagnostic);
                    }
                }
            }
        }
    }

    fn apply_opened_mesh(&mut self, pending: PendingOpen, prepared: PreparedMesh) {
        let auto_advance = self.step_revision == pending.start_step_revision;
        let PreparedMesh {
            mesh,
            metrics,
            scene,
            warnings,
        } = prepared;
        let mut config = pending.config;
        let mut normalized_body_force = false;
        let mut normalized_loads = false;
        if mesh.dim == 2 && config.body_force[2] != 0.0 {
            config.body_force[2] = 0.0;
            normalized_body_force = true;
        }
        if mesh.dim == 2 {
            for bc in &mut config.dirichlet {
                let before = bc.components.len();
                bc.components.retain(|&component| component < mesh.dim);
                if bc.components.len() != before {
                    normalized_loads = true;
                }
            }
            for traction in &mut config.surface_tractions {
                if traction.traction[2] != 0.0 {
                    traction.traction[2] = 0.0;
                    normalized_loads = true;
                }
            }
            for force in &mut config.nodal_forces {
                if force.force[2] != 0.0 {
                    force.force[2] = 0.0;
                    normalized_loads = true;
                }
            }
        }
        let mesh_dim = mesh.dim;
        let node_count = mesh.nodes.len();
        let element_count = metrics.domain_element_count;
        let metrics = Some(metrics);
        let mesh_path = config.mesh_path.clone();
        self.material_editor = MaterialEditor::from_spec(&config.material);
        self.last_validation = None;
        self.result_display = ResultDisplayState::new(mesh_dim);
        self.clear_result_view();
        self.viewport.set_prepared_mesh(mesh_dim, scene);
        let group_descriptors = geometry_descriptor::describe_mesh_groups(&mesh);
        self.project = Some(ProjectState {
            case_path: pending.case_path.clone(),
            config,
            mesh: Some(mesh),
            metrics,
            group_descriptors,
            dirty: false,
            analysis_result: None,
            result_stale: false,
        });
        self.push_mesh_preparation_warnings(&warnings);
        if auto_advance {
            self.auto_advance_step(WorkflowStep::Setup);
            self.select(TreeSelection::Material);
        } else {
            self.select(TreeSelection::Mesh);
        }
        self.record_recent_case(&pending.case_path);
        self.push_info(strings::msg_opened_case(
            &pending.case_path.display().to_string(),
        ));
        self.push_info(strings::msg_mesh_loaded_from(
            &mesh_path.display().to_string(),
            node_count,
            element_count,
        ));
        if normalized_body_force {
            self.push_warning(strings::MSG_2D_BODY_FORCE_NORMALIZED);
        }
        if normalized_loads {
            self.push_warning(strings::MSG_2D_LOADS_NORMALIZED);
        }
    }

    fn handle_mesh_job_event(&mut self, event: JobEvent) {
        match event.output {
            JobOutput::Progress(JobProgress::Stage(stage)) => {
                let kind = self.mesh_task_state.as_ref().map(|state| state.kind);
                if let Some(state) = &mut self.mesh_task_state {
                    state.stage = stage.clone();
                }
                if let Some(kind) = kind {
                    let label = operation_label(kind);
                    self.push_info(strings::msg_mesh_job_stage(label, &stage));
                }
            }
            JobOutput::Progress(JobProgress::Log(line)) => {
                if let Some(state) = &mut self.mesh_task_state {
                    state.logs.push(line.clone());
                }
                self.push_info(line);
            }
            JobOutput::Custom(payload) => {
                let Some(pending) = self.pending_mesh_job.take() else {
                    return;
                };
                self.mesh_task_state = None;
                let operation = operation_label(pending.kind);
                let result = match payload.downcast::<Result<PreparedImportedMesh, GmshError>>() {
                    Ok(result) => *result,
                    Err(_) => {
                        self.push_error(strings::msg_mesh_job_unexpected_output(operation));
                        return;
                    }
                };
                match result {
                    Ok(imported) => self.apply_mesh_job_result(pending, imported),
                    Err(GmshError::Cancelled) => {
                        let message = strings::msg_mesh_job_cancelled(
                            operation,
                            &pending.input.display().to_string(),
                        );
                        self.push_gmsh_message(
                            DiagnosticSeverity::Warning,
                            "GMSH_CANCELLED",
                            message,
                        );
                    }
                    Err(error) => {
                        let diagnostic = diagnostics::gmsh_error_diagnostic(
                            &strings::msg_mesh_job_failed_prefix(operation),
                            &error,
                            DiagnosticSeverity::Error,
                        );
                        self.push_phase_diagnostic(diagnostic);
                    }
                }
            }
        }
    }

    fn apply_mesh_job_result(&mut self, pending: PendingMeshJob, imported: PreparedImportedMesh) {
        let auto_advance = self.step_revision == pending.start_step_revision;
        let PreparedImportedMesh {
            prepared,
            relative_mesh_path,
            converted,
        } = imported;
        let PreparedMesh {
            mesh,
            metrics,
            scene,
            warnings,
        } = prepared;
        let mesh_dim = mesh.dim;
        let node_count = mesh.nodes.len();
        let element_count = metrics.domain_element_count;
        let metrics = Some(metrics);
        let operation = operation_label(pending.kind);
        let Some(project) = self.project.as_mut() else {
            self.push_warning(strings::msg_mesh_job_finished_case_closed(operation));
            return;
        };
        if project.case_path != pending.case_path {
            self.push_warning(strings::msg_mesh_job_finished_case_changed(operation));
            return;
        }
        self.viewport.set_prepared_mesh(mesh_dim, scene);
        if !self.material_editor.defined()
            && let Some(&kind) = allowed_material_kinds(mesh_dim).first()
        {
            self.material_editor.kind = kind;
        }
        project.config.mesh_path = pending.target.clone();
        project.group_descriptors = geometry_descriptor::describe_mesh_groups(&mesh);
        project.mesh = Some(mesh);
        project.metrics = metrics;
        self.result_display.reset_for_dim(mesh_dim);
        self.push_mesh_preparation_warnings(&warnings);
        self.notify_model_changed();
        self.select(TreeSelection::Mesh);
        match pending.kind {
            MeshJobKind::Import => {
                if converted {
                    self.push_info(strings::msg_converted_mesh(
                        &pending.input.display().to_string(),
                    ));
                }
                self.push_info(strings::msg_imported_mesh(
                    &pending.input.display().to_string(),
                    &pending.target.display().to_string(),
                ));
            }
            MeshJobKind::Generate => {
                self.push_info(strings::msg_generated_mesh(
                    &pending.input.display().to_string(),
                    &relative_mesh_path.display().to_string(),
                    &pending.target.display().to_string(),
                ));
            }
        }
        self.push_info(strings::msg_mesh_loaded_counts(node_count, element_count));
        if auto_advance {
            match pending.start_success {
                Some(StartSuccessTarget::CadSetupMaterial) => {
                    self.auto_advance_step(WorkflowStep::Setup);
                    self.select(TreeSelection::Material);
                }
                Some(StartSuccessTarget::MeshStep) => {
                    self.auto_advance_step(WorkflowStep::Mesh);
                    self.select(TreeSelection::Mesh);
                }
                None => self.auto_advance_step(WorkflowStep::Setup),
            }
        }
    }

    pub fn set_youngs_modulus_text(&mut self, text: impl Into<String>) {
        if self.is_solving() {
            return;
        }
        self.material_editor.youngs_modulus_text = text.into();
        self.material_editor.defined = true;
        self.on_material_modified();
    }

    pub fn set_poisson_ratio_text(&mut self, text: impl Into<String>) {
        if self.is_solving() {
            return;
        }
        self.material_editor.poisson_ratio_text = text.into();
        self.material_editor.defined = true;
        self.on_material_modified();
    }

    pub fn set_material_kind(&mut self, kind: ElasticityKind) -> bool {
        if self.is_solving() {
            return false;
        }
        let Some(mesh_dim) = self.mesh_dim() else {
            self.push_error(strings::MSG_CANNOT_SELECT_ELASTICITY_BEFORE_MESH);
            return false;
        };
        if !allowed_material_kinds(mesh_dim).contains(&kind) {
            self.push_error(strings::msg_elasticity_incompatible(
                &format!("{kind:?}"),
                mesh_dim,
            ));
            return false;
        }
        self.material_editor.kind = kind;
        self.on_material_modified();
        true
    }

    pub(crate) fn on_material_modified(&mut self) {
        self.sync_material_to_config();
        self.notify_model_changed();
    }

    fn sync_material_to_config(&mut self) {
        let Some(mesh_dim) = self.mesh_dim() else {
            return;
        };
        let Some(spec) = self.material_editor.spec(Some(mesh_dim)) else {
            return;
        };
        if let Some(project) = &mut self.project {
            project.config.material = spec;
        }
    }

    pub fn set_body_force_component(&mut self, component: usize, value: f64) {
        if self.is_solving() || component >= 3 || !value.is_finite() {
            return;
        }
        let Some(mesh_dim) = self.mesh_dim() else {
            return;
        };
        let changed = {
            let Some(project) = &mut self.project else {
                return;
            };
            if mesh_dim == 2 && component == 2 {
                if project.config.body_force[2] == 0.0 {
                    false
                } else {
                    project.config.body_force[2] = 0.0;
                    true
                }
            } else if project.config.body_force[component] != value {
                project.config.body_force[component] = value;
                true
            } else {
                false
            }
        };
        if changed {
            self.notify_model_changed();
        }
    }

    fn prepare_config_for_save(
        &self,
        target: Option<PathBuf>,
    ) -> Result<(CaseConfig, PathBuf), String> {
        let Some(project) = &self.project else {
            return Err(strings::MSG_SAVE_NO_CASE.into());
        };
        let Some(mesh) = &project.mesh else {
            return Err(strings::MSG_SAVE_NEEDS_MESH.into());
        };
        if self.is_solving() {
            return Err(strings::MSG_SAVE_WHILE_SOLVING.into());
        }
        let Some(material) = self.material_editor.spec(Some(mesh.dim)) else {
            return Err(strings::MSG_SAVE_INVALID_MATERIAL.into());
        };
        if self.has_bc_parse_errors() {
            return Err(strings::MSG_SAVE_FIX_BC_ERRORS.into());
        }
        if self.has_non_finite_bc_load_values() {
            return Err(strings::MSG_SAVE_FIX_NONFINITE.into());
        }
        let mut config = project.config.clone();
        config.material = material;
        let case_path = target.unwrap_or_else(|| project.case_path.clone());
        Ok((config, case_path))
    }

    pub fn save(&mut self) -> Result<(), String> {
        let (config, case_path) = match self.prepare_config_for_save(None) {
            Ok(prepared) => prepared,
            Err(error) => {
                self.push_error(error.clone());
                return Err(error);
            }
        };
        if let Err(error) = project_io::save_config(&config, &case_path) {
            self.push_error(error.clone());
            return Err(error);
        }
        if let Some(project) = &mut self.project {
            project.config = config;
            project.dirty = false;
        }
        self.record_recent_case(&case_path);
        self.push_info(strings::msg_saved_case(&case_path.display().to_string()));
        Ok(())
    }

    pub fn save_as(&mut self, path: impl Into<PathBuf>) -> Result<(), String> {
        let path = path.into();
        let (config, target_path) = match self.prepare_config_for_save(Some(path.clone())) {
            Ok(prepared) => prepared,
            Err(error) => {
                self.push_error(error.clone());
                return Err(error);
            }
        };
        if let Err(error) = project_io::save_config(&config, &target_path) {
            self.push_error(error.clone());
            return Err(error);
        }
        if let Some(project) = &mut self.project {
            project.config = config;
            project.case_path = target_path.clone();
            project.dirty = false;
        }
        self.record_recent_case(&target_path);
        self.push_info(strings::msg_saved_case_as(
            &target_path.display().to_string(),
        ));
        Ok(())
    }

    pub fn request_close(&mut self) {
        if self.reject_while_solving(strings::ACTION_CLOSE)
            || self.reject_while_loading(strings::ACTION_CLOSE)
        {
            return;
        }
        if self.is_dirty() {
            self.dirty_prompt = Some(PendingAction::Close);
        } else {
            self.close_approved = true;
            self.should_close = true;
        }
    }

    pub fn resolve_dirty_prompt(&mut self, decision: DirtyDecision) {
        let Some(action) = self.dirty_prompt.take() else {
            return;
        };
        match decision {
            DirtyDecision::Cancel => {}
            DirtyDecision::Discard => self.apply_pending_action(action),
            DirtyDecision::Save => match self.save() {
                Ok(()) => self.apply_pending_action(action),
                Err(_) => self.dirty_prompt = Some(action),
            },
        }
    }

    fn apply_pending_action(&mut self, action: PendingAction) {
        match action {
            PendingAction::New { path } => self.new_case_at(path),
            PendingAction::Open { path } => self.open_case_at(path),
            PendingAction::Close => {
                self.close_approved = true;
                self.should_close = true;
            }
        }
    }

    pub(crate) fn push_info(&mut self, message: impl Into<String>) {
        self.push_diagnostic(DiagnosticSeverity::Info, message);
    }

    pub(crate) fn push_warning(&mut self, message: impl Into<String>) {
        self.push_diagnostic(DiagnosticSeverity::Warning, message);
    }

    pub(crate) fn push_error(&mut self, message: impl Into<String>) {
        self.push_diagnostic(DiagnosticSeverity::Error, message);
    }

    fn push_diagnostic(&mut self, severity: DiagnosticSeverity, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            severity,
            phase: DiagnosticPhase::General,
            code: None,
            message: message.into(),
            target: None,
            detail: None,
        });
    }

    pub(crate) fn push_phase_diagnostic(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub(crate) fn push_gmsh_error(&mut self, prefix: &str, error: &GmshError) {
        let diagnostic =
            diagnostics::gmsh_error_diagnostic(prefix, error, DiagnosticSeverity::Error);
        self.push_phase_diagnostic(diagnostic);
    }

    fn push_mesh_preparation_warnings(&mut self, warnings: &[String]) {
        for message in warnings {
            self.diagnostics.push(Diagnostic {
                severity: DiagnosticSeverity::Warning,
                phase: DiagnosticPhase::General,
                code: Some("LARGE_MESH".into()),
                message: message.clone(),
                target: None,
                detail: None,
            });
        }
    }

    pub(crate) fn push_gmsh_message(
        &mut self,
        severity: DiagnosticSeverity,
        code: &str,
        message: impl Into<String>,
    ) {
        self.diagnostics.push(Diagnostic {
            severity,
            phase: DiagnosticPhase::Gmsh,
            code: Some(code.to_string()),
            message: message.into(),
            target: None,
            detail: None,
        });
    }
}

fn emit_import_progress(emit: &mut dyn FnMut(JobProgress), event: ImportProgress) {
    match event {
        ImportProgress::Stage(stage) => emit(JobProgress::Stage(stage)),
        ImportProgress::Log(line) => emit(JobProgress::Log(line)),
    }
}

pub(crate) fn step_for_selection(selection: TreeSelection) -> WorkflowStep {
    match selection {
        TreeSelection::Mesh | TreeSelection::PhysicalGroup(_) | TreeSelection::Node(_) => {
            WorkflowStep::Mesh
        }
        TreeSelection::Material
        | TreeSelection::Dirichlet(_)
        | TreeSelection::SurfaceTraction(_)
        | TreeSelection::NodalForce(_)
        | TreeSelection::BodyForce => WorkflowStep::Setup,
        TreeSelection::Solve => WorkflowStep::Solve,
        TreeSelection::Results => WorkflowStep::Results,
    }
}

fn operation_label(kind: MeshJobKind) -> &'static str {
    match kind {
        MeshJobKind::Import => strings::OPERATION_IMPORT,
        MeshJobKind::Generate => strings::OPERATION_GENERATE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::InlineJobRunner;

    #[test]
    fn large_mesh_warnings_become_non_blocking_warning_diagnostics() {
        let mut state = AppState::with_job_runner_and_gmsh(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
        );
        state.push_mesh_preparation_warnings(&[
            "Large mesh: 500001 domain elements exceeds the 500000 soft limit; rendering continues"
                .to_string(),
        ]);
        assert_eq!(state.diagnostics.len(), 1);
        let diagnostic = &state.diagnostics[0];
        assert_eq!(diagnostic.severity, DiagnosticSeverity::Warning);
        assert_eq!(diagnostic.phase, DiagnosticPhase::General);
        assert_eq!(diagnostic.code.as_deref(), Some("LARGE_MESH"));
        assert!(diagnostic.message.contains("rendering continues"));
        assert!(diagnostic.target.is_none());
    }

    #[test]
    fn gpu_buffer_errors_become_one_structured_diagnostic_per_failure() {
        let mut state = AppState::with_job_runner_and_gmsh(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
        );
        let error = GpuBufferError::BufferLimit {
            resource: "positions",
            required_bytes: 1024,
            limit_bytes: 512,
        };
        state.viewport.set_gpu_error_for_test(Some(error.clone()));
        state.poll_jobs();
        state.poll_jobs();
        let errors: Vec<_> = state
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code.as_deref() == Some("GPU_BUFFER_LIMIT"))
            .collect();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].severity, DiagnosticSeverity::Error);
        assert_eq!(errors[0].phase, DiagnosticPhase::General);
        assert!(errors[0].message.contains("positions"));
        assert!(errors[0].message.contains("1024"));

        state.viewport.set_gpu_error_for_test(None);
        state.poll_jobs();
        state.viewport.set_gpu_error_for_test(Some(error));
        state.poll_jobs();
        assert_eq!(
            state
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.code.as_deref() == Some("GPU_BUFFER_LIMIT"))
                .count(),
            2
        );
    }
}
