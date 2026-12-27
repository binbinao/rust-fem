//! Background job plumbing for the desktop GUI.
//!
//! Jobs run off the UI thread and report back through a channel that the UI
//! polls with [`Jobs::poll`].

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use rust_fem::mesh::Mesh;

use crate::project_io;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobKind {
    LoadMesh { path: PathBuf },
}

#[derive(Debug)]
pub enum JobOutput {
    MeshLoaded {
        path: PathBuf,
        result: Result<Mesh, String>,
    },
}

#[derive(Debug)]
pub struct JobEvent {
    pub id: u64,
    pub output: JobOutput,
}

pub trait JobRunner {
    fn submit(&mut self, id: u64, kind: JobKind, events: Sender<JobEvent>);
}

/// Deterministic runner that executes jobs inline on the caller's thread.
///
/// Used by headless tests; events are still delivered through the channel so
/// the normal `Jobs::poll` state machine is exercised.
pub struct InlineJobRunner;

impl JobRunner for InlineJobRunner {
    fn submit(&mut self, id: u64, kind: JobKind, events: Sender<JobEvent>) {
        let output = execute_job(kind);
        let _ = events.send(JobEvent { id, output });
    }
}

#[derive(Debug, Default)]
pub struct ThreadJobRunner;

impl JobRunner for ThreadJobRunner {
    fn submit(&mut self, id: u64, kind: JobKind, events: Sender<JobEvent>) {
        std::thread::spawn(move || {
            let output = execute_job(kind);
            let _ = events.send(JobEvent { id, output });
        });
    }
}

/// Execute a job synchronously on the caller's thread.
///
/// The threaded runner runs this on a worker thread; tests can inject a
/// deterministic [`JobRunner`] that executes jobs inline.
fn execute_job(kind: JobKind) -> JobOutput {
    match kind {
        JobKind::LoadMesh { path } => {
            let result = project_io::load_mesh(&path);
            JobOutput::MeshLoaded { path, result }
        }
    }
}

pub struct Jobs {
    next_id: u64,
    tx: Sender<JobEvent>,
    rx: Receiver<JobEvent>,
    runner: Box<dyn JobRunner>,
    in_flight: BTreeSet<u64>,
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
        }
    }

    pub fn submit_mesh_load(&mut self, path: PathBuf) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.in_flight.insert(id);
        self.runner
            .submit(id, JobKind::LoadMesh { path }, self.tx.clone());
        id
    }

    pub fn poll(&mut self) -> Vec<JobEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            self.in_flight.remove(&event.id);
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
        self.in_flight.remove(&event.id);
        Some(event)
    }
}

#[cfg(test)]
mod tests {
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
            .wait_event(std::time::Duration::from_secs(10))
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
            .wait_event(std::time::Duration::from_secs(10))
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
}
