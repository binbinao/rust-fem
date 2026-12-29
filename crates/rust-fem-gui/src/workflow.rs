//! Workflow Step and Step Blocker vocabulary for the Phase 5 shell.
//!
//! The four steps are a non-blocking navigation and status model derived from
//! existing `AppState`/`ProjectState` values; no model state is duplicated here.

use crate::app::TreeSelection;
use crate::ui::strings;

/// Fixed Primary Workflow steps shown in the App Bar stepper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkflowStep {
    Mesh,
    Setup,
    Solve,
    Results,
}

impl WorkflowStep {
    pub const ALL: [Self; 4] = [Self::Mesh, Self::Setup, Self::Solve, Self::Results];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mesh => "Mesh",
            Self::Setup => "Setup",
            Self::Solve => "Solve",
            Self::Results => "Results",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Mesh => 0,
            Self::Setup => 1,
            Self::Solve => 2,
            Self::Results => 3,
        }
    }

    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}

/// Derived status of one Workflow Step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Pending,
    Active,
    Ready,
    Running,
    Complete,
    Blocked,
    Stale,
}

impl StepStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => strings::STATUS_PENDING,
            Self::Active => strings::STATUS_ACTIVE,
            Self::Ready => strings::STATUS_READY,
            Self::Running => strings::STATUS_RUNNING,
            Self::Complete => strings::STATUS_COMPLETE,
            Self::Blocked => strings::STATUS_BLOCKED,
            Self::Stale => strings::STATUS_STALE,
        }
    }
}

/// Machine-readable category of a Step Blocker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepBlockerKind {
    NoProject,
    MeshMissing,
    MeshJobRunning,
    SolveRunning,
    MaterialUndefined,
    MaterialInvalid,
    BcLoadInputError,
    ValidationFailed,
    ResultStale,
    ResultMissing,
}

impl StepBlockerKind {
    pub fn is_running(self) -> bool {
        matches!(self, Self::MeshJobRunning | Self::SolveRunning)
    }
}

/// Action offered by a Context Banner to resolve a Step Blocker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockerAction {
    OpenAnalysisCase,
    GoToStep(WorkflowStep),
    FocusSelection(TreeSelection),
}

/// A prioritized, actionable reason a Workflow Step cannot progress yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepBlocker {
    pub step: WorkflowStep,
    pub kind: StepBlockerKind,
    pub message: String,
    pub action_label: &'static str,
    pub action: BlockerAction,
}

impl StepBlocker {
    /// Step the resolving action navigates to.
    pub fn target_step(&self) -> WorkflowStep {
        match self.action {
            BlockerAction::OpenAnalysisCase => self.step,
            BlockerAction::GoToStep(step) => step,
            BlockerAction::FocusSelection(selection) => crate::app::step_for_selection(selection),
        }
    }

    /// Model Outline item the resolving action focuses, when applicable.
    pub fn target_selection(&self) -> Option<TreeSelection> {
        match self.action {
            BlockerAction::FocusSelection(selection) => Some(selection),
            _ => None,
        }
    }
}
