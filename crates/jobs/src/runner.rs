// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::HashMap;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use spotless_core::{Cancel, JOB_CODE_PANICKED, Job, JobId, JobOutcome, NewJob};
use spotless_storage::{Enqueued, Library, StorageError};

/// The longest an idle worker sleeps before it looks at the queue again, so a job that
/// became due without the runner hearing of it, or a change of the system clock, is not
/// missed for long.
const IDLE_WAIT: Duration = Duration::from_secs(60);
/// The pause after the queue could not be read, so a failing database is not asked again
/// in a tight loop.
const ERROR_WAIT: Duration = Duration::from_secs(1);
/// Recorded for a run whose task returned an outcome the queue refused.
const INVALID_OUTCOME: &str = "invalid_outcome";
/// The waits before writing a result again after the database refused it.
const FIRST_WRITE_RETRY: Duration = Duration::from_millis(100);
const LAST_WRITE_RETRY: Duration = Duration::from_secs(30);

/// The work of one kind of job.
pub trait Task: Send + Sync {
    /// The kind of the jobs this task runs.
    fn kind(&self) -> &str;

    /// Runs one job. The task should return soon after `context.cancel()` is set; whatever
    /// it returns then is not recorded. A panic fails the job.
    fn run(&self, context: &Context<'_>) -> JobOutcome;
}

/// What a task gets for one run.
pub struct Context<'a> {
    job: &'a Job,
    cancel: &'a Cancel,
    shared: &'a Shared,
}

impl Context<'_> {
    pub fn job(&self) -> &Job {
        self.job
    }

    pub fn cancel(&self) -> &Cancel {
        self.cancel
    }

    /// Adds a job, for example a child of this one, and wakes an idle worker for it.
    pub fn enqueue(&self, job: &NewJob) -> Result<Enqueued, StorageError> {
        self.shared.enqueue(job)
    }
}

struct State {
    stopping: bool,
    /// Raised by every change that can make a job claimable, so a worker that found
    /// nothing does not sleep through a change made after it looked.
    generation: u64,
    /// The jobs this runner is running. A job stays here until its run returned, so a job
    /// paused and resumed meanwhile is not run twice at once, and a job with its key waits.
    running: HashMap<JobId, Run>,
}

struct Run {
    cancel: Cancel,
    /// Kept here rather than read from the table, where a pruned job no longer is.
    key: Option<String>,
}

struct Shared {
    library: Arc<Library>,
    tasks: HashMap<String, Arc<dyn Task>>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self, mut state: MutexGuard<'_, State>) {
        state.generation = state.generation.wrapping_add(1);
        drop(state);
        self.changed.notify_all();
    }

    fn enqueue(&self, job: &NewJob) -> Result<Enqueued, StorageError> {
        let enqueued = self.library.enqueue_job(job)?;
        self.wake(self.lock());
        Ok(enqueued)
    }

    /// Changes the stored state of a job tree and stops the runs it took away. The state
    /// lock is held across both, so a job claimed at the same moment is either left alone
    /// by the change or already listed with its flag.
    fn stop_runs(
        &self,
        change: impl FnOnce(&Library) -> Result<Vec<JobId>, StorageError>,
    ) -> Result<(), StorageError> {
        let state = self.lock();
        for id in change(&self.library)? {
            if let Some(run) = state.running.get(&id) {
                run.cancel.cancel();
            }
        }
        Ok(())
    }
}

/// Runs queued jobs of the library on a fixed number of worker threads.
///
/// One runner serves a library. It keeps a job from running twice at once only among its
/// own runs, so a second runner for the same kinds could start a job whose earlier run has
/// not returned yet.
pub struct Runner {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl Runner {
    /// Starts `workers` threads (at least one) that run due jobs of the kinds of `tasks`.
    /// Jobs of other kinds stay queued. A later task of the same kind replaces an earlier
    /// one.
    pub fn start(
        library: Arc<Library>,
        tasks: Vec<Arc<dyn Task>>,
        workers: usize,
    ) -> io::Result<Self> {
        let tasks = tasks
            .into_iter()
            .map(|task| (task.kind().to_owned(), task))
            .collect();
        let shared = Arc::new(Shared {
            library,
            tasks,
            state: Mutex::new(State {
                stopping: false,
                generation: 0,
                running: HashMap::new(),
            }),
            changed: Condvar::new(),
        });
        let mut runner = Self {
            shared,
            workers: Vec::new(),
        };
        for index in 0..workers.max(1) {
            let shared = Arc::clone(&runner.shared);
            let worker = thread::Builder::new()
                .name(format!("job-worker-{index}"))
                .spawn(move || work(&shared))?;
            runner.workers.push(worker);
        }
        Ok(runner)
    }

    /// Adds a job and wakes an idle worker for it.
    pub fn enqueue(&self, job: &NewJob) -> Result<Enqueued, StorageError> {
        self.shared.enqueue(job)
    }

    /// Cancels the job and its active descendants and stops their runs.
    pub fn cancel(&self, id: JobId) -> Result<(), StorageError> {
        self.shared.stop_runs(|library| library.cancel_job(id))
    }

    /// Pauses the job and its queued and running descendants; their runs are stopped and
    /// not counted.
    pub fn pause(&self, id: JobId) -> Result<(), StorageError> {
        self.shared.stop_runs(|library| library.pause_job(id))
    }

    /// Queues the paused jobs of the tree again. Returns how many.
    pub fn resume(&self, id: JobId) -> Result<usize, StorageError> {
        let resumed = self.shared.library.resume_job(id)?;
        self.shared.wake(self.shared.lock());
        Ok(resumed)
    }

    /// Queues the failed jobs of the tree again with fresh attempts. Returns how many.
    pub fn retry(&self, id: JobId) -> Result<usize, StorageError> {
        let retried = self.shared.library.retry_job(id)?;
        self.shared.wake(self.shared.lock());
        Ok(retried)
    }

    /// Stops the workers. Running jobs are told to stop and go back to the queue uncounted,
    /// unless they finish first. Waits up to `grace` for the workers and returns whether
    /// all of them ended; those that did not end keep running detached until their task
    /// returns.
    pub fn shutdown(mut self, grace: Duration) -> bool {
        self.stop();
        let deadline = Instant::now().checked_add(grace);
        let mut all_ended = true;
        for worker in std::mem::take(&mut self.workers) {
            while !worker.is_finished() && deadline.is_none_or(|deadline| Instant::now() < deadline)
            {
                thread::sleep(Duration::from_millis(10));
            }
            if worker.is_finished() {
                let _ = worker.join();
            } else {
                all_ended = false;
            }
        }
        all_ended
    }

    fn stop(&self) {
        let mut state = self.shared.lock();
        state.stopping = true;
        for run in state.running.values() {
            run.cancel.cancel();
        }
        self.shared.wake(state);
    }
}

impl Drop for Runner {
    /// Stops the workers without waiting for them.
    fn drop(&mut self) {
        self.stop();
    }
}

fn work(shared: &Shared) {
    let kinds: Vec<&str> = shared.tasks.keys().map(String::as_str).collect();
    loop {
        let mut state = shared.lock();
        if state.stopping {
            return;
        }
        let generation = state.generation;
        let exclude: Vec<JobId> = state.running.keys().copied().collect();
        let held: Vec<String> = state
            .running
            .values()
            .filter_map(|run| run.key.clone())
            .collect();
        let keys: Vec<&str> = held.iter().map(String::as_str).collect();
        // Claimed under the state lock, so a cancellation finds the run listed.
        let claimed = shared.library.claim_job(&kinds, &exclude, &keys);
        let wait = match claimed {
            Ok(Some(job)) => {
                let cancel = Cancel::new();
                let listed = Run {
                    cancel: cancel.clone(),
                    key: job.idempotency_key.clone(),
                };
                state.running.insert(job.id, listed);
                drop(state);
                run(shared, &job, &cancel);
                continue;
            }
            Ok(None) => {
                drop(state);
                match shared.library.next_job_due(&kinds, &exclude, &keys) {
                    Ok(Some(wait)) => wait.min(IDLE_WAIT),
                    Ok(None) => IDLE_WAIT,
                    Err(_) => ERROR_WAIT,
                }
            }
            Err(_) => {
                drop(state);
                ERROR_WAIT
            }
        };
        let state = shared.lock();
        if state.stopping || state.generation != generation || wait.is_zero() {
            continue;
        }
        let _ = shared
            .changed
            .wait_timeout(state, wait)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

fn run(shared: &Shared, job: &Job, cancel: &Cancel) {
    let outcome = match shared.tasks.get(&job.kind) {
        Some(task) => {
            let context = Context {
                job,
                cancel,
                shared,
            };
            catch_unwind(AssertUnwindSafe(|| task.run(&context))).unwrap_or_else(|_| {
                JobOutcome::Failed {
                    code: JOB_CODE_PANICKED.to_owned(),
                }
            })
        }
        // Claims take only the kinds of the tasks.
        None => JobOutcome::Failed {
            code: INVALID_OUTCOME.to_owned(),
        },
    };
    // Read as the task returned: a flag the shutdown sets later does not make a finished
    // run look cut short.
    let cut_short = cancel.is_cancelled();
    let mut delay = FIRST_WRITE_RETRY;
    // The job stays listed as running here until its result is written, so it is not
    // claimed again meanwhile; on a full disk or a locked database the write is tried again
    // until it succeeds or the runner stops, and the next open queues it anew.
    while record(shared, job, cut_short, &outcome).is_err() {
        let state = shared.lock();
        let (state, _) = shared
            .changed
            .wait_timeout_while(state, delay, |state| !state.stopping)
            .unwrap_or_else(PoisonError::into_inner);
        if state.stopping {
            break;
        }
        delay = (delay * 2).min(LAST_WRITE_RETRY);
    }
    let mut state = shared.lock();
    state.running.remove(&job.id);
    shared.wake(state);
}

/// Writes how a run ended. A run cut short by the shutdown goes back to the queue
/// uncounted; a run that finished anyway keeps its result. A run cut short by a
/// cancellation or a pause has already left the running state, so neither call changes it.
fn record(
    shared: &Shared,
    job: &Job,
    cut_short: bool,
    outcome: &JobOutcome,
) -> Result<(), StorageError> {
    if cut_short && shared.lock().stopping && *outcome != JobOutcome::Done {
        return shared.library.release_job(job.id, job.lease).map(drop);
    }
    match shared.library.finish_job(job.id, job.lease, outcome) {
        Err(StorageError::Invalid(_)) => {
            let refused = JobOutcome::Failed {
                code: INVALID_OUTCOME.to_owned(),
            };
            shared
                .library
                .finish_job(job.id, job.lease, &refused)
                .map(drop)
        }
        result => result.map(drop),
    }
}
