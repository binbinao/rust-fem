//! Background job plumbing for the desktop GUI.
//!
//! Jobs run off the UI thread and report progress/log lines plus a final
//! payload through a channel that the UI polls with [`Jobs::poll`]. Custom
//! jobs receive a [`JobControl`] cancellation token; Gmsh subprocesses poll it
//! and terminate their child process when cancelled.

use std::any::Any;
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

pub type JobPayload = Box<dyn Any + Send>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobProgress {
    Stage(String),
    Log(String),
}

pub type CustomJob = Box<dyn FnOnce(&JobControl, &mut dyn FnMut(JobProgress)) -> JobPayload + Send>;

pub enum JobOutput {
    Progress(JobProgress),
    Custom(JobPayload),
}

impl JobOutput {
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Custom(_))
    }
}

impl fmt::Debug for JobOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
    fn submit(
        &mut self,
        id: u64,
        job: CustomJob,
        events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    );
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
        job: CustomJob,
        events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    ) {
        let output = execute_job(id, job, &events, cancel);
        let _ = events.send(JobEvent { id, output });
    }
}

#[derive(Debug, Default)]
pub struct ThreadJobRunner;

impl JobRunner for ThreadJobRunner {
    fn submit(
        &mut self,
        id: u64,
        job: CustomJob,
        events: Sender<JobEvent>,
        cancel: Arc<AtomicBool>,
    ) {
        std::thread::spawn(move || {
            let output = execute_job(id, job, &events, cancel);
            let _ = events.send(JobEvent { id, output });
        });
    }
}

fn execute_job(
    id: u64,
    job: CustomJob,
    events: &Sender<JobEvent>,
    cancel: Arc<AtomicBool>,
) -> JobOutput {
    let control = JobControl { cancelled: cancel };
    let mut progress = |progress| {
        let _ = events.send(JobEvent {
            id,
            output: JobOutput::Progress(progress),
        });
    };
    JobOutput::Custom(job(&control, &mut progress))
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

    pub(crate) fn submit_custom<F>(&mut self, run: F) -> u64
    where
        F: FnOnce(&JobControl, &mut dyn FnMut(JobProgress)) -> JobPayload + Send + 'static,
    {
        let id = self.next_id;
        self.next_id += 1;
        self.in_flight.insert(id);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels.insert(id, Arc::clone(&cancel));
        self.runner
            .submit(id, Box::new(run), self.tx.clone(), cancel);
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

    fn wait_terminal(jobs: &mut Jobs, id: u64, timeout: Duration) -> (Vec<JobEvent>, JobPayload) {
        let started = std::time::Instant::now();
        let mut events = Vec::new();
        loop {
            let remaining = timeout.saturating_sub(started.elapsed());
            let event = jobs
                .wait_event(remaining)
                .expect("job should emit terminal event before timeout");
            assert_eq!(event.id, id);
            match event.output {
                JobOutput::Custom(payload) => return (events, payload),
                JobOutput::Progress(progress) => events.push(JobEvent {
                    id,
                    output: JobOutput::Progress(progress),
                }),
            }
        }
    }

    #[test]
    fn inline_runner_emits_progress_before_terminal_payload() {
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
    fn thread_runner_reports_custom_success_and_failure() {
        let mut jobs = Jobs::new();
        let id = jobs.submit_custom(|control, emit| {
            assert!(!control.is_cancelled());
            emit(JobProgress::Stage("loading".into()));
            Box::new(Ok::<usize, String>(7))
        });
        let (events, payload) = wait_terminal(&mut jobs, id, Duration::from_secs(10));
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0].output,
            JobOutput::Progress(JobProgress::Stage(stage)) if stage == "loading"
        ));
        assert_eq!(
            payload.downcast_ref::<Result<usize, String>>(),
            Some(&Ok(7))
        );
        assert!(!jobs.is_busy());

        let id = jobs.submit_custom(|_, emit| {
            emit(JobProgress::Log("failing".into()));
            Box::new(Err::<usize, String>("failed to load".into()))
        });
        let (events, payload) = wait_terminal(&mut jobs, id, Duration::from_secs(10));
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0].output,
            JobOutput::Progress(JobProgress::Log(line)) if line == "failing"
        ));
        assert_eq!(
            payload.downcast_ref::<Result<usize, String>>(),
            Some(&Err("failed to load".to_string()))
        );
        assert!(!jobs.is_busy());
    }

    #[test]
    fn real_thread_mesh_preparation_reports_stage_text_while_blocked() {
        use std::sync::{Arc, Barrier};

        let release = Arc::new(Barrier::new(2));
        let worker_release = Arc::clone(&release);
        let mut jobs = Jobs::new();
        let id = jobs.submit_custom(move |_control, emit| {
            emit(JobProgress::Stage("Loading mesh…".into()));
            emit(JobProgress::Stage("Building picking index…".into()));
            worker_release.wait();
            Box::new(())
        });
        let first = jobs
            .wait_event(Duration::from_secs(10))
            .expect("worker should report loading stage");
        assert_eq!(first.id, id);
        assert!(matches!(
            &first.output,
            JobOutput::Progress(JobProgress::Stage(stage)) if stage == "Loading mesh…"
        ));
        let second = jobs
            .wait_event(Duration::from_secs(10))
            .expect("worker should report picking index stage");
        assert_eq!(second.id, id);
        assert!(matches!(
            &second.output,
            JobOutput::Progress(JobProgress::Stage(stage)) if stage == "Building picking index…"
        ));
        assert!(jobs.is_busy(), "worker is blocked on the test barrier");

        release.wait();
        let (events, _payload) = wait_terminal(&mut jobs, id, Duration::from_secs(10));
        assert!(events.is_empty());
        assert!(!jobs.is_busy());
    }

    #[test]
    fn real_thread_job_reports_progress_while_blocked_then_terminal_without_sleep() {
        use std::sync::{Arc, Barrier};

        let release = Arc::new(Barrier::new(2));
        let worker_release = Arc::clone(&release);
        let mut jobs = Jobs::new();
        let id = jobs.submit_custom(move |_control, emit| {
            emit(JobProgress::Stage("Solving linear system…".into()));
            worker_release.wait();
            Box::new(Ok::<usize, String>(11))
        });

        let progress = jobs
            .wait_event(Duration::from_secs(10))
            .expect("worker should report the solve stage before timeout");
        assert_eq!(progress.id, id);
        assert!(matches!(
            &progress.output,
            JobOutput::Progress(JobProgress::Stage(stage)) if stage == "Solving linear system…"
        ));
        assert!(jobs.is_busy(), "worker is blocked on the test barrier");

        release.wait();
        let (events, payload) = wait_terminal(&mut jobs, id, Duration::from_secs(10));
        assert!(events.is_empty());
        assert_eq!(
            payload.downcast_ref::<Result<usize, String>>(),
            Some(&Ok(11))
        );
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
