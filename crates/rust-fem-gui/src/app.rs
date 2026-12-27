//! Application state and command surface for the desktop Pre/Post Processor.
//!
//! `AppState` owns the single open Analysis Case (when present), UI selection,
//! Material editing buffers, diagnostics, pending prompts, and background jobs.
//! The `ui` module renders this state; headless tests drive it through the same
//! commands without opening native dialogs.

use std::path::{Path, PathBuf};

use rust_fem::io::{CaseConfig, MaterialSpec};
use rust_fem::material::{ElasticityKind, LinearElastic};
use rust_fem::mesh::Mesh;

use crate::gmsh::{GmshConfig, GmshError};
use crate::jobs::{JobEvent, JobOutput, JobProgress, JobRunner, Jobs, ThreadJobRunner};
use crate::mesh_import::{self, ImportProgress, ImportedMesh};
use crate::mesh_metrics::{self, MeshMetrics};
use crate::project_io;
use crate::viewport::{Highlight, Viewport, ViewportEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeSelection {
    Mesh,
    Material,
    BodyForce,
    PhysicalGroup(usize),
    Node(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: DiagnosticSeverity,
    pub message: String,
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
                .then(|| "Young's modulus is required".to_string())
        } else {
            match e_text.parse::<f64>() {
                Err(_) => e_errors("Young's modulus must be a number"),
                Ok(value) => match LinearElastic::new(value, 0.0, self.kind) {
                    Ok(_) => None,
                    Err(_) => Some(format!(
                        "Young's modulus must be finite and positive, got {value}"
                    )),
                },
            }
        };

        let poisson_ratio = if nu_text.is_empty() {
            self.defined
                .then(|| "Poisson's ratio is required".to_string())
        } else {
            match nu_text.parse::<f64>() {
                Err(_) => e_errors("Poisson's ratio must be a number"),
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
                Some(format!(
                    "ElasticityKind {:?} is incompatible with a 2D Mesh",
                    self.kind
                ))
            }
            Some(3) if self.kind != ElasticityKind::ThreeDimensional => Some(format!(
                "ElasticityKind {:?} is incompatible with a 3D Mesh",
                self.kind
            )),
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
            youngs_modulus,
            poisson_ratio,
            kind: self.kind,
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
    pub(crate) dirty: bool,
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
}

struct PendingOpen {
    job_id: u64,
    case_path: PathBuf,
    config: CaseConfig,
}

enum OpenMeshOutcome {
    Loaded(Mesh),
    Cancelled,
    Failed(String),
}

/// Overwrite confirmation for an imported Mesh whose file name already exists
/// in the Analysis Case directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMeshOverwrite {
    pub input: PathBuf,
    pub target: PathBuf,
    project_dir: PathBuf,
}

/// Non-blocking import progress shown while a background import job runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportState {
    stage: String,
    logs: Vec<String>,
    cancelling: bool,
}

impl ImportState {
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

struct PendingImport {
    job_id: u64,
    case_path: PathBuf,
    input: PathBuf,
    target: PathBuf,
}

pub struct AppState {
    pub(crate) project: Option<ProjectState>,
    pub(crate) selection: TreeSelection,
    pub(crate) material_editor: MaterialEditor,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) diagnostics_expanded: bool,
    pub(crate) dirty_prompt: Option<PendingAction>,
    viewport: Viewport,
    jobs: Jobs,
    gmsh_config: GmshConfig,
    pending_open: Option<PendingOpen>,
    pending_import: Option<PendingImport>,
    pending_mesh_overwrite: Option<PendingMeshOverwrite>,
    import_state: Option<ImportState>,
    open_cancelling: bool,
    close_approved: bool,
    should_close: bool,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        Self::with_job_runner_and_gmsh(Box::new(ThreadJobRunner), GmshConfig::from_env())
    }

    pub fn with_job_runner(runner: Box<dyn JobRunner>) -> Self {
        Self::with_job_runner_and_gmsh(runner, GmshConfig::from_env())
    }

    pub fn with_job_runner_and_gmsh(runner: Box<dyn JobRunner>, gmsh_config: GmshConfig) -> Self {
        Self {
            project: None,
            selection: TreeSelection::Mesh,
            material_editor: MaterialEditor::draft(),
            diagnostics: Vec::new(),
            diagnostics_expanded: true,
            dirty_prompt: None,
            viewport: Viewport::new(),
            jobs: Jobs::with_runner(runner),
            gmsh_config,
            pending_open: None,
            pending_import: None,
            pending_mesh_overwrite: None,
            import_state: None,
            open_cancelling: false,
            close_approved: false,
            should_close: false,
        }
    }

    pub fn project(&self) -> Option<&ProjectState> {
        self.project.as_ref()
    }

    pub fn selection(&self) -> TreeSelection {
        self.selection
    }

    pub fn select(&mut self, selection: TreeSelection) {
        self.selection = selection;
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

    pub fn import_state(&self) -> Option<&ImportState> {
        self.import_state.as_ref()
    }

    pub fn mesh_overwrite_prompt(&self) -> Option<&PendingMeshOverwrite> {
        self.pending_mesh_overwrite.as_ref()
    }

    pub fn is_importing_mesh(&self) -> bool {
        self.pending_import.is_some()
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
            self.push_info("Cancelling Mesh load…");
        }
    }

    pub fn viewport_highlight(&self) -> Highlight {
        match self.selection {
            TreeSelection::PhysicalGroup(index) => Highlight::PhysicalGroup(index),
            TreeSelection::Node(index) => Highlight::Node(index),
            TreeSelection::Mesh | TreeSelection::Material | TreeSelection::BodyForce => {
                Highlight::None
            }
        }
    }

    /// Pick in the viewport and apply the resulting selection to AppState.
    pub fn pick_viewport(
        &mut self,
        screen: [f64; 2],
        viewport_size: [f64; 2],
    ) -> Option<ViewportEvent> {
        let event = self.viewport.pick(screen, viewport_size)?;
        self.apply_viewport_event(event);
        Some(event)
    }

    /// Apply a viewport selection event; invalid indices are ignored.
    pub fn apply_viewport_event(&mut self, event: ViewportEvent) {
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
                self.selection = TreeSelection::PhysicalGroup(index);
            }
            ViewportEvent::SelectNode(index) if index < node_count => {
                self.selection = TreeSelection::Node(index);
            }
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
    }

    fn reject_while_loading(&mut self, action: &str) -> bool {
        if self.is_loading_mesh() {
            self.push_error(format!("Cannot {action} while a Mesh is loading"));
            true
        } else if self.is_importing_mesh() {
            self.push_error(format!(
                "Cannot {action} while a Mesh import is in progress"
            ));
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
        let input = input.into();
        if self.is_loading_mesh() {
            self.push_error("Cannot import a Mesh while a Mesh is loading");
            return;
        }
        if self.is_importing_mesh() {
            self.push_error("Cannot import a Mesh while a Mesh import is in progress");
            return;
        }
        if self.project.is_none() {
            self.push_error("Cannot import a Mesh: open or create an Analysis Case first");
            return;
        }
        if !input.is_file() {
            self.push_error(format!(
                "{}",
                GmshError::Io(format!(
                    "Mesh file '{}' does not exist or is not a regular file",
                    input.display()
                ))
            ));
            return;
        }
        let Some(file_name) = input.file_name().map(ToOwned::to_owned) else {
            self.push_error("Cannot import a Mesh: input path has no file name");
            return;
        };
        let project_dir = self.project_dir();
        let target = project_dir.join(&file_name);
        if target.exists() && !mesh_import::same_file(&input, &target) {
            self.pending_mesh_overwrite = Some(PendingMeshOverwrite {
                input,
                target,
                project_dir,
            });
            return;
        }
        let allow_overwrite = target.exists();
        self.start_import_mesh(input, project_dir, allow_overwrite);
    }

    /// Resolve the overwrite confirmation for `request_import_mesh`.
    pub fn resolve_mesh_overwrite(&mut self, overwrite: bool) {
        let Some(pending) = self.pending_mesh_overwrite.take() else {
            return;
        };
        if !overwrite {
            self.push_info(format!(
                "Mesh import cancelled: '{}' already exists",
                pending.target.display()
            ));
            return;
        }
        self.start_import_mesh(pending.input, pending.project_dir, true);
    }

    fn project_dir(&self) -> PathBuf {
        self.project
            .as_ref()
            .and_then(|project| project.case_path.parent())
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    }

    fn start_import_mesh(&mut self, input: PathBuf, project_dir: PathBuf, allow_overwrite: bool) {
        let Some(project) = self.project.as_ref() else {
            self.push_error("Cannot import a Mesh: open or create an Analysis Case first");
            return;
        };
        let case_path = project.case_path.clone();
        let Some(file_name) = input.file_name().map(ToOwned::to_owned) else {
            self.push_error("Cannot import a Mesh: input path has no file name");
            return;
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
            );
            Box::new(result) as crate::jobs::JobPayload
        });
        self.pending_import = Some(PendingImport {
            job_id,
            case_path,
            input: input.clone(),
            target,
        });
        self.import_state = Some(ImportState {
            stage: "Starting Mesh import…".into(),
            logs: Vec::new(),
            cancelling: false,
        });
        self.push_info(format!("Importing Mesh: {}", input.display()));
    }

    /// Request cancellation of the running Gmsh import job.
    pub fn cancel_import_mesh(&mut self) {
        let Some(pending) = &self.pending_import else {
            return;
        };
        self.jobs.cancel(pending.job_id);
        if !self
            .import_state
            .as_ref()
            .is_some_and(|state| state.cancelling)
        {
            if let Some(state) = &mut self.import_state {
                state.stage = "Cancelling Mesh import…".into();
                state.cancelling = true;
            }
            self.push_info("Cancelling Mesh import…");
        }
    }

    /// Request creation of a draft Analysis Case at `case_path`.
    ///
    /// If the current project is dirty, this opens the unsaved-changes prompt
    /// instead of applying the action immediately.
    pub fn request_new_case(&mut self, case_path: impl Into<PathBuf>) {
        if self.reject_while_loading("create a new Analysis Case") {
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
        self.dirty_prompt = None;
        self.pending_open = None;
        if let Some(pending) = self.pending_import.take() {
            self.jobs.cancel(pending.job_id);
        }
        self.pending_mesh_overwrite = None;
        self.import_state = None;
        self.open_cancelling = false;
        self.viewport.clear_mesh();
        self.project = Some(ProjectState {
            case_path: case_path.clone(),
            config: CaseConfig {
                mesh_path: PathBuf::new(),
                material: MaterialSpec {
                    youngs_modulus: 0.0,
                    poisson_ratio: 0.0,
                    kind: ElasticityKind::PlaneStress,
                },
                dirichlet: Vec::new(),
                surface_tractions: Vec::new(),
                nodal_forces: Vec::new(),
                body_force: [0.0; 3],
                output_vtu: None,
                output_json: None,
            },
            mesh: None,
            metrics: None,
            dirty: true,
        });
        self.material_editor = MaterialEditor::draft();
        self.selection = TreeSelection::Material;
        self.push_info(format!("New Analysis Case draft: {}", case_path.display()));
    }

    /// Request opening an Analysis Case at `case_path`, prompting if dirty.
    pub fn request_open_case(&mut self, case_path: impl Into<PathBuf>) {
        if self.reject_while_loading("open another Analysis Case") {
            return;
        }
        let case_path = case_path.into();
        if self.is_dirty() {
            self.dirty_prompt = Some(PendingAction::Open { path: case_path });
        } else {
            self.open_case_at(case_path);
        }
    }

    /// Begin opening an Analysis Case; the Mesh is loaded by a background job
    /// and the current project stays intact until that job succeeds.
    pub fn open_case_at(&mut self, case_path: impl Into<PathBuf>) {
        let case_path = case_path.into();
        self.dirty_prompt = None;
        self.pending_mesh_overwrite = None;
        let config = match project_io::load_config(&case_path) {
            Ok(config) => config,
            Err(error) => {
                self.push_error(error);
                return;
            }
        };
        let input = config.mesh_path.clone();
        let gmsh_config = self.gmsh_config.clone();
        let job_id = self.jobs.submit_custom(move |control, emit| {
            let mut progress = |event: ImportProgress| {
                emit_import_progress(&mut *emit, event);
            };
            let outcome = match mesh_import::load_mesh_for_open(
                &input,
                &gmsh_config,
                &|| control.is_cancelled(),
                &mut progress,
            ) {
                Ok(mesh) => OpenMeshOutcome::Loaded(mesh),
                Err(GmshError::Cancelled) => OpenMeshOutcome::Cancelled,
                Err(error) => OpenMeshOutcome::Failed(format!(
                    "failed to load Mesh '{}': {error}",
                    input.display()
                )),
            };
            Box::new(outcome) as crate::jobs::JobPayload
        });
        self.pending_open = Some(PendingOpen {
            job_id,
            case_path: case_path.clone(),
            config,
        });
        self.open_cancelling = false;
        self.push_info(format!("Opening Analysis Case: {}", case_path.display()));
    }

    /// Poll completed background jobs on the UI thread and apply their effects.
    pub fn poll_jobs(&mut self) {
        for event in self.jobs.poll() {
            self.handle_job_event(event);
        }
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
            .pending_import
            .as_ref()
            .is_some_and(|pending| pending.job_id == event.id)
        {
            self.handle_import_job_event(event);
        }
    }

    fn handle_open_job_event(&mut self, event: JobEvent) {
        let pending = self.pending_open.take().expect("matched pending open");
        match event.output {
            JobOutput::Progress(JobProgress::Stage(stage)) => {
                self.pending_open = Some(pending);
                self.push_info(format!("Mesh load stage: {stage}"));
            }
            JobOutput::Progress(JobProgress::Log(line)) => {
                self.pending_open = Some(pending);
                self.push_info(line);
            }
            JobOutput::Custom(payload) => {
                self.open_cancelling = false;
                let outcome = match payload.downcast::<OpenMeshOutcome>() {
                    Ok(outcome) => *outcome,
                    Err(_) => {
                        self.push_error("Internal error: unexpected Mesh load job output");
                        return;
                    }
                };
                match outcome {
                    OpenMeshOutcome::Loaded(mesh) => self.apply_opened_mesh(pending, mesh),
                    OpenMeshOutcome::Cancelled => {
                        self.push_warning(format!(
                            "Mesh load cancelled: {}",
                            pending.config.mesh_path.display()
                        ));
                    }
                    OpenMeshOutcome::Failed(error) => self.push_error(error),
                }
            }
        }
    }

    fn apply_opened_mesh(&mut self, pending: PendingOpen, mesh: Mesh) {
        let mut config = pending.config;
        let mut normalized_body_force = false;
        if mesh.dim == 2 && config.body_force[2] != 0.0 {
            config.body_force[2] = 0.0;
            normalized_body_force = true;
        }
        let node_count = mesh.nodes.len();
        let element_count = mesh.domain_cells().len();
        let metrics = Some(mesh_metrics::mesh_metrics(&mesh));
        let mesh_path = config.mesh_path.clone();
        self.material_editor = MaterialEditor::from_spec(&config.material);
        self.viewport.set_mesh(&mesh);
        self.project = Some(ProjectState {
            case_path: pending.case_path.clone(),
            config,
            mesh: Some(mesh),
            metrics,
            dirty: false,
        });
        self.selection = TreeSelection::Mesh;
        self.push_info(format!(
            "Opened Analysis Case: {}",
            pending.case_path.display()
        ));
        self.push_info(format!(
            "Mesh loaded from {}: {node_count} nodes, {element_count} domain elements",
            mesh_path.display()
        ));
        if normalized_body_force {
            self.push_warning("2D Mesh: body force z component hidden and forced to 0");
        }
    }

    fn handle_import_job_event(&mut self, event: JobEvent) {
        match event.output {
            JobOutput::Progress(JobProgress::Stage(stage)) => {
                if let Some(state) = &mut self.import_state {
                    state.stage = stage.clone();
                }
                self.push_info(format!("Mesh import stage: {stage}"));
            }
            JobOutput::Progress(JobProgress::Log(line)) => {
                if let Some(state) = &mut self.import_state {
                    state.logs.push(line.clone());
                }
                self.push_info(line);
            }
            JobOutput::Custom(payload) => {
                let Some(pending) = self.pending_import.take() else {
                    return;
                };
                self.import_state = None;
                let result = match payload.downcast::<Result<ImportedMesh, GmshError>>() {
                    Ok(result) => *result,
                    Err(_) => {
                        self.push_error("Mesh import failed: unexpected job output");
                        return;
                    }
                };
                match result {
                    Ok(imported) => self.apply_imported_mesh(pending, imported),
                    Err(GmshError::Cancelled) => {
                        self.push_warning(format!(
                            "Mesh import cancelled: {}",
                            pending.input.display()
                        ));
                    }
                    Err(error) => {
                        self.push_error(format!("Mesh import failed: {error}"));
                    }
                }
            }
        }
    }

    fn apply_imported_mesh(&mut self, pending: PendingImport, imported: ImportedMesh) {
        let mesh = imported.mesh;
        let mesh_dim = mesh.dim;
        let node_count = mesh.nodes.len();
        let element_count = mesh.domain_cells().len();
        let metrics = Some(mesh_metrics::mesh_metrics(&mesh));
        let Some(project) = self.project.as_mut() else {
            self.push_warning("Mesh import finished after the Analysis Case was closed");
            return;
        };
        if project.case_path != pending.case_path {
            self.push_warning("Mesh import finished after the Analysis Case changed");
            return;
        }
        self.viewport.set_mesh(&mesh);
        if !self.material_editor.defined()
            && let Some(&kind) = allowed_material_kinds(mesh_dim).first()
        {
            self.material_editor.kind = kind;
        }
        project.config.mesh_path = pending.target.clone();
        project.mesh = Some(mesh);
        project.metrics = metrics;
        project.dirty = true;
        self.selection = TreeSelection::Mesh;
        self.push_info(format!(
            "Mesh loaded: {node_count} nodes / {element_count} elements — run Check Model"
        ));
        if imported.converted {
            self.push_info(format!(
                "Converted Mesh '{}' to Gmsh 2.2 ASCII",
                pending.input.display()
            ));
        }
        self.push_info(format!(
            "Imported Mesh '{}' saved to {}",
            imported.relative_mesh_path.display(),
            pending.target.display()
        ));
    }

    pub fn set_youngs_modulus_text(&mut self, text: impl Into<String>) {
        self.material_editor.youngs_modulus_text = text.into();
        self.material_editor.defined = true;
        self.on_material_modified();
    }

    pub fn set_poisson_ratio_text(&mut self, text: impl Into<String>) {
        self.material_editor.poisson_ratio_text = text.into();
        self.material_editor.defined = true;
        self.on_material_modified();
    }

    pub fn set_material_kind(&mut self, kind: ElasticityKind) -> bool {
        let Some(mesh_dim) = self.mesh_dim() else {
            self.push_error("Cannot select ElasticityKind before a Mesh is loaded");
            return false;
        };
        if !allowed_material_kinds(mesh_dim).contains(&kind) {
            self.push_error(format!(
                "ElasticityKind {:?} is incompatible with a {mesh_dim}D Mesh",
                kind
            ));
            return false;
        }
        self.material_editor.kind = kind;
        self.on_material_modified();
        true
    }

    pub(crate) fn on_material_modified(&mut self) {
        self.sync_material_to_config();
        if let Some(project) = &mut self.project {
            project.dirty = true;
        }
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
        if component >= 3 {
            return;
        }
        let Some(mesh_dim) = self.mesh_dim() else {
            return;
        };
        let Some(project) = &mut self.project else {
            return;
        };
        if mesh_dim == 2 && component == 2 {
            project.config.body_force[2] = 0.0;
            return;
        }
        if project.config.body_force[component] != value {
            project.config.body_force[component] = value;
            project.dirty = true;
        }
    }

    fn prepare_config_for_save(
        &self,
        target: Option<PathBuf>,
    ) -> Result<(CaseConfig, PathBuf), String> {
        let Some(project) = &self.project else {
            return Err("Cannot save: no Analysis Case is open".into());
        };
        let Some(mesh) = &project.mesh else {
            return Err("Cannot save: a Mesh is required".into());
        };
        let Some(material) = self.material_editor.spec(Some(mesh.dim)) else {
            return Err("Cannot save: Material is undefined or invalid".into());
        };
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
        self.push_info(format!("Saved Analysis Case: {}", case_path.display()));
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
        self.push_info(format!("Saved Analysis Case As: {}", target_path.display()));
        Ok(())
    }

    pub fn request_close(&mut self) {
        if self.reject_while_loading("close") {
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
            message: message.into(),
        });
    }
}

fn emit_import_progress(emit: &mut dyn FnMut(JobProgress), event: ImportProgress) {
    match event {
        ImportProgress::Stage(stage) => emit(JobProgress::Stage(stage)),
        ImportProgress::Log(line) => emit(JobProgress::Log(line)),
    }
}
