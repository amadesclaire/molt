//! Work off the UI thread: a small worker facility on the [`BuildOwner`].
//!
//! [`BuildOwner::spawn_async`] runs a `Send` job on a worker thread (one
//! thread, started on first use, plain `std::thread` and channels, no async
//! runtime) and keeps its completion, which may capture anything, on the
//! owner. The owner polls finished jobs at the start of every
//! [`pump`](BuildOwner::pump) and runs their completions there with an
//! [`EventCx`], so they can change state and the frame builds the result.
//!
//! A shell sleeping between frames learns about finished work through the
//! wake callback ([`BuildOwner::set_async_wake`]): the worker calls it, from
//! its own thread, after each job, and the shell schedules a frame. No
//! callback is set by default; without one the results wait for the next
//! frame something else requests. [`BuildOwner::has_pending_async_work`]
//! says whether jobs are still out.
//!
//! Tests drive this deterministically with
//! [`WidgetTester::run_async`](crate::testing::WidgetTester::run_async),
//! which waits for every job and pumps.

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use crate::context::EventCx;
use crate::owner::BuildOwner;

/// What a worker job hands back.
type JobOutput = Box<dyn Any + Send>;

/// A job for the worker.
type Job = Box<dyn FnOnce() -> JobOutput + Send>;

/// The completion of a job, run on the UI thread.
type Completion = Box<dyn FnOnce(&mut EventCx<'_>, JobOutput)>;

/// The wake callback a shell sets: called from the worker thread when a
/// job finished.
pub type AsyncWake = Arc<dyn Fn() + Send + Sync>;

/// The worker thread's end of things.
struct Worker {
    jobs: Sender<(u64, Job)>,
    results: Receiver<(u64, JobOutput)>,
}

/// The owner's async work: the worker, the completions waiting for their
/// jobs, and the wake callback.
#[derive(Default)]
pub(crate) struct AsyncWork {
    worker: Option<Worker>,
    next_id: u64,
    completions: HashMap<u64, Completion>,
    /// Shared with the worker thread, which calls it after each job.
    wake: Arc<Mutex<Option<AsyncWake>>>,
    /// Leave finished jobs alone in [`BuildOwner::pump`]. Set by the test
    /// harness, so that when a job lands does not depend on how fast the
    /// worker thread runs.
    pub(crate) hold_results: bool,
}

impl fmt::Debug for AsyncWork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AsyncWork")
            .field("started", &self.worker.is_some())
            .field("pending", &self.completions.len())
            .finish_non_exhaustive()
    }
}

impl AsyncWork {
    fn worker(&mut self) -> &Worker {
        let wake = Arc::clone(&self.wake);
        self.worker.get_or_insert_with(|| {
            let (jobs, job_rx) = mpsc::channel::<(u64, Job)>();
            let (result_tx, results) = mpsc::channel();
            // The thread ends when the owner (and its sender) is dropped.
            let spawned = thread::Builder::new().name("molt-async".into()).spawn(move || {
                while let Ok((id, job)) = job_rx.recv() {
                    if result_tx.send((id, job())).is_err() {
                        break;
                    }
                    let wake = wake.lock().unwrap_or_else(PoisonError::into_inner).clone();
                    if let Some(wake) = wake {
                        wake();
                    }
                }
            });
            // Without a thread the jobs never finish; nothing else to do.
            drop(spawned);
            Worker { jobs, results }
        })
    }
}

impl BuildOwner {
    /// Runs `job` on the worker thread and, once it finished, `done` with
    /// its result on this thread, at the start of a later
    /// [`pump`](Self::pump). See the [module docs](crate::async_work).
    pub fn spawn_async<T: Send + 'static>(
        &mut self,
        job: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut EventCx<'_>, T) + 'static,
    ) {
        let work = &mut self.async_work;
        let id = work.next_id;
        work.next_id += 1;
        work.completions.insert(
            id,
            Box::new(move |cx, output| {
                if let Ok(value) = output.downcast::<T>() {
                    done(cx, *value);
                }
            }),
        );
        let job: Job = Box::new(move || Box::new(job()) as JobOutput);
        if work.worker().jobs.send((id, job)).is_err() {
            work.completions.remove(&id);
        }
    }

    /// Whether jobs from [`spawn_async`](Self::spawn_async) have not
    /// completed yet (finished on the worker but not yet polled counts as
    /// pending).
    pub fn has_pending_async_work(&self) -> bool {
        !self.async_work.completions.is_empty()
    }

    /// Sets the callback the worker thread calls whenever a job finished,
    /// so a shell can request a frame (the results are taken at the start
    /// of the next [`pump`](Self::pump)). `None` (the default) removes it.
    pub fn set_async_wake(&mut self, wake: Option<AsyncWake>) {
        *self
            .async_work
            .wake
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = wake;
    }

    /// Runs the completions of finished jobs. With `wait`, blocks for up
    /// to `wait` for each job still out, until none is left (tests).
    /// Returns how many completions ran.
    pub(crate) fn poll_async(&mut self, wait: Option<Duration>) -> usize {
        if wait.is_none() && self.async_work.hold_results {
            return 0;
        }
        let mut ran = 0;
        loop {
            if self.async_work.completions.is_empty() {
                return ran;
            }
            let Some(worker) = &self.async_work.worker else {
                return ran;
            };
            let next = match wait {
                Some(timeout) => worker.results.recv_timeout(timeout).ok(),
                None => worker.results.try_recv().ok(),
            };
            let Some((id, output)) = next else {
                return ran;
            };
            if let Some(done) = self.async_work.completions.remove(&id) {
                done(&mut EventCx::new(self), output);
                ran += 1;
            }
        }
    }
}
