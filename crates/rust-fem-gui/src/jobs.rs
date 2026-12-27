//! Background job plumbing for the desktop GUI.
//!
//! Jobs run off the UI thread and report progress/log lines plus a final
//! payload through a channel that the UI polls with [`Jobs::poll`]. Custom
//! jobs receive a [`JobControl`] cancellation token; Gmsh subprocesses poll it
//! and terminate their child process when cancelled.

use std::any::Any;
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use rust_fem::mesh::Mesh;

use crate::project_io;

pub type JobPayload = Box<dyn Any + Send>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobProgress {
    Stage(String),
    Log(String),
}

pub type CustomJob = Box<dyn FnOnce(&JobControl, &mut dyn FnMut(JobProgress)) -> JobPayload + Send>;

pub enum JobKind {
    LoadMesh { path: PathBuf },
    Custom(CustomJob),
}

pub enum JobOutput {
    MeshLoaded {
        path: PathBuf,
        result: Result<Mesh, String>,
    },
    Progress(JobProgress),
    Custom(JobPayload),
}

impl JobOutput {
    pub fn is_terminal(&self) -> bool {
        !matches!(self, Self::Progress(_))
    }
}

impl fmt::Debug for JobOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MeshLoaded { path, result } => formatter
                .debug_struct("MeshLoaded")
                .field("path", path)
                .field("result", result)
                .finish(),
            Self::Progress(progress) => formatter.debug_tuple("Progress").field(progress).finish(),
            Self::Custom(_) => formatter.write_str("Custom(..)"),
        }
    }
}

#[derive(Debug)]
pub struct JobEvent {
    pub id: u64,
    pub output: JobOutput,
}

#[derive(Debug)]
pub struct JobControl {
    cancelled: Arc<AtomicBool>,
}

impl JobControl {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

pub trait JobRunner {
    fn submit(&mut self, id: u64, kind: JobKind, events: Sender<JobEvent>, cancel: Arc<AtomicBool>);
}

/// Deterministic runner that executes jobs inline on the caller's thread.
///
/// Used by headless tests; events are still delivered through the channel so
/// the normal `Jobs::poll` state machine is exercised.
pub struct InlineJobRunner;

impl JobRunner for InlineJobRunner {
    fn submit(
        &mut self,
        id: u64,
        kind: JobKind,
        events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    ) {
        let output = execute_job(id, kind, &events, cancel);
        let _ = events.send(JobEvent { id, output });
    }
}

#[derive(Debug, Default)]
pub struct ThreadJobRunner;

impl JobRunner for ThreadJobRunner {
    fn submit(
        &mut self,
        id: u64,
        kind: JobKind,
        events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    ) {
        std::thread::spawn(move || {
            let output = execute_job(id, kind, &events, cancel);
            let _ = events.send(JobEvent { id, output });
        });
    }
}

/// Execute a job synchronously on the caller's thread.
///
/// The threaded runner runs this on a worker thread; tests can inject a
/// deterministic [`JobRunner`] that executes jobs inline.
fn execute_job(
    id: u64,
    kind: JobKind,
    events: &Sender<JobEvent>,
    cancel: Arc<AtomicBool>,
) -> JobOutput {
    match kind {
        JobKind::LoadMesh { path } => {
            let result = project_io::load_mesh(&path);
            JobOutput::MeshLoaded { path, result }
        }
        JobKind::Custom(run) => {
            let control = JobControl { cancelled: cancel };
            let mut progress = |progress| {
                let _ = events.send(JobEvent {
                    id,
                    output: JobOutput::Progress(progress),
                });
            };
            JobOutput::Custom(run(&control, &mut progress))
        }
    }
}

pub struct Jobs {
    next_id: u64,
    tx: Sender<JobEvent>,
    rx: Receiver<JobEvent>,
    runner: Box<dyn JobRunner>,
    in_flight: BTreeSet<u64>,
    cancels: HashMap<u64, Arc<AtomicBool>>,
}

impl Default for Jobs {
    fn default() -> Self {
        Self::new()
    }
}

impl Jobs {
    pub fn new() -> Self {
        Self::with_runner(Box::new(ThreadJobRunner))
    }

    pub fn with_runner(runner: Box<dyn JobRunner>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            next_id: 0,
            tx,
            rx,
            runner,
            in_flight: BTreeSet::new(),
            cancels: HashMap::new(),
        }
    }

    fn next_job(&mut self) -> (u64, Arc<AtomicBool>) {
        let id = self.next_id;
        self.next_id += 1;
        self.in_flight.insert(id);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels.insert(id, Arc::clone(&cancel));
        (id, cancel)
    }

    pub fn submit_mesh_load(&mut self, path: PathBuf) -> u64 {
        let (id, cancel) = self.next_job();
        self.runner
            .submit(id, JobKind::LoadMesh { path }, self.tx.clone(), cancel);
        id
    }

    pub(crate) fn submit_custom<F>(&mut self, run: F) -> u64
    where
        F: FnOnce(&JobControl, &mut dyn FnMut(JobProgress)) -> JobPayload + Send + 'static,
    {
        let (id, cancel) = self.next_job();
        self.runner
            .submit(id, JobKind::Custom(Box::new(run)), self.tx.clone(), cancel);
        id
    }

    /// Request cancellation of a running job; the worker decides when and how
    /// to stop (Gmsh subprocess jobs kill their child process).
    pub fn cancel(&mut self, id: u64) {
        if let Some(cancel) = self.cancels.get(&id) {
            cancel.store(true, Ordering::Release);
        }
    }

    pub fn poll(&mut self) -> Vec<JobEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            if event.output.is_terminal() {
                self.in_flight.remove(&event.id);
                self.cancels.remove(&event.id);
            }
            events.push(event);
        }
        events
    }

    pub fn is_busy(&self) -> bool {
        !self.in_flight.is_empty()
    }

    #[cfg(test)]
    fn wait_event(&mut self, timeout: std::time::Duration) -> Option<JobEvent> {
        let event = self.rx.recv_timeout(timeout).ok()?;
        if event.output.is_terminal() {
            self.in_flight.remove(&event.id);
            self.cancels.remove(&event.id);
        }
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn temp_file(tag: &str, content: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "rust-fem-jobs-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn inline_runner_events_are_drained_by_poll() {
        let mut jobs = Jobs::with_runner(Box::new(InlineJobRunner));
        let id = jobs.submit_mesh_load(PathBuf::from("missing.msh"));
        assert!(jobs.is_busy());

        let events = jobs.poll();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, id);
        assert!(matches!(
            &events[0].output,
            JobOutput::MeshLoaded { result: Err(_), .. }
        ));
        assert!(!jobs.is_busy());
    }

    #[test]
    fn thread_runner_reports_mesh_load_success_and_failure() {
        let mesh_path = temp_file(
            "lame",
            include_str!("../../../tests/fixtures/lame_cylinder.msh"),
        );
        let mut jobs = Jobs::new();
        let id = jobs.submit_mesh_load(mesh_path.clone());
        let event = jobs
            .wait_event(Duration::from_secs(10))
            .expect("mesh load job should finish");
        assert_eq!(event.id, id);
        match event.output {
            JobOutput::MeshLoaded {
                path,
                result: Ok(mesh),
            } => {
                assert_eq!(path, mesh_path);
                assert!(!mesh.nodes.is_empty());
            }
            other => panic!("unexpected job output: {other:?}"),
        }
        assert!(!jobs.is_busy());
        let _ = std::fs::remove_file(&mesh_path);

        let missing =
            std::env::temp_dir().join(format!("rust-fem-jobs-missing-{}.msh", std::process::id()));
        let mut jobs = Jobs::new();
        let id = jobs.submit_mesh_load(missing);
        let event = jobs
            .wait_event(Duration::from_secs(10))
            .expect("mesh load failure should report");
        assert_eq!(event.id, id);
        match event.output {
            JobOutput::MeshLoaded {
                result: Err(message),
                ..
            } => assert!(message.contains("failed to load Mesh")),
            other => panic!("unexpected job output: {other:?}"),
        }
        assert!(!jobs.is_busy());
    }

    #[test]
    fn custom_job_emits_progress_before_terminal_payload() {
        let mut jobs = Jobs::with_runner(Box::new(InlineJobRunner));
        let id = jobs.submit_custom(|control, emit| {
            assert!(!control.is_cancelled());
            emit(JobProgress::Stage("working".into()));
            emit(JobProgress::Log("line one".into()));
            Box::new(42usize)
        });
        let events = jobs.poll();
        assert_eq!(events.len(), 3);
        assert!(matches!(
            &events[0].output,
            JobOutput::Progress(JobProgress::Stage(stage)) if stage == "working"
        ));
        assert!(matches!(
            &events[1].output,
            JobOutput::Progress(JobProgress::Log(line)) if line == "line one"
        ));
        match &events[2].output {
            JobOutput::Custom(payload) => {
                assert!(events[2].output.is_terminal());
                assert_eq!(payload.downcast_ref::<usize>(), Some(&42));
            }
            other => panic!("expected custom terminal output, got {other:?}"),
        }
        assert_eq!(events[2].id, id);
        assert!(!jobs.is_busy());
    }

    #[test]
    fn cancellation_flag_is_observed_by_running_custom_job() {
        let mut jobs = Jobs::new();
        let id = jobs.submit_custom(|control, emit| {
            emit(JobProgress::Stage("started".into()));
            loop {
                if control.is_cancelled() {
                    return Box::new(true);
                }
                std::thread::yield_now();
            }
        });

        let started = jobs
            .wait_event(Duration::from_secs(10))
            .expect("worker should emit started stage");
        assert_eq!(started.id, id);
        assert!(!started.output.is_terminal());
        assert!(jobs.is_busy());

        jobs.cancel(id);
        let finished = jobs
            .wait_event(Duration::from_secs(10))
            .expect("worker should finish after cancellation");
        assert_eq!(finished.id, id);
        match finished.output {
            JobOutput::Custom(payload) => {
                assert_eq!(payload.downcast_ref::<bool>(), Some(&true));
            }
            other => panic!("expected custom terminal output, got {other:?}"),
        }
        assert!(!jobs.is_busy());
    }
}
