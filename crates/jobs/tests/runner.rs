// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use spotless_core::{JOB_CODE_PANICKED, Job, JobId, JobOutcome, JobState, NewJob};
use spotless_jobs::{Context, Runner, Task};
use spotless_storage::Library;

type Body = dyn Fn(&Context<'_>) -> JobOutcome + Send + Sync;

struct FnTask {
    kind: &'static str,
    body: Box<Body>,
}

impl Task for FnTask {
    fn kind(&self) -> &str {
        self.kind
    }

    fn run(&self, context: &Context<'_>) -> JobOutcome {
        (self.body)(context)
    }
}

fn task(
    kind: &'static str,
    body: impl Fn(&Context<'_>) -> JobOutcome + Send + Sync + 'static,
) -> Arc<dyn Task> {
    Arc::new(FnTask {
        kind,
        body: Box::new(body),
    })
}

fn root_in(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("library")
}

fn create() -> (tempfile::TempDir, Arc<Library>) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    (dir, Arc::new(library))
}

fn enqueue(library: &Library, kind: &str) -> Job {
    library.enqueue_job(&NewJob::new(kind, "{}")).unwrap().job
}

fn job(library: &Library, id: JobId) -> Job {
    library.job(id).unwrap().unwrap()
}

/// Waits until `done` holds, at most `limit`.
fn eventually(limit: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if done() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    done()
}

fn settled(library: &Library, id: JobId, state: JobState) -> bool {
    eventually(Duration::from_secs(10), || job(library, id).state == state)
}

/// Waits for the cancellation flag, as a task whose work takes long would.
fn until_cancelled(context: &Context<'_>) {
    while !context.cancel().is_cancelled() {
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn due_jobs_run_on_no_more_workers_than_were_started() {
    let (_dir, library) = create();
    let ids: Vec<JobId> = (0..8).map(|_| enqueue(&library, "test").id).collect();
    let current = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let (now, peak) = (Arc::clone(&current), Arc::clone(&most));
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", move |_| {
            let running = now.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(running, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(50));
            now.fetch_sub(1, Ordering::SeqCst);
            JobOutcome::Done
        })],
        3,
    )
    .unwrap();
    for id in ids {
        assert!(settled(&library, id, JobState::Done));
    }
    let most = most.load(Ordering::SeqCst);
    assert!((2..=3).contains(&most), "{most} jobs ran at once");
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn an_enqueued_job_wakes_an_idle_worker() {
    let (_dir, library) = create();
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", |_| JobOutcome::Done)],
        1,
    )
    .unwrap();
    // The worker has found the queue empty and sleeps for up to a minute.
    thread::sleep(Duration::from_millis(100));
    let added = runner.enqueue(&NewJob::new("test", "{}")).unwrap();
    assert!(eventually(Duration::from_secs(2), || job(
        &library,
        added.job.id
    )
    .state
        == JobState::Done));
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn a_retried_job_runs_again_until_its_attempts_are_used() {
    let (_dir, library) = create();
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    let id = library
        .enqueue_job(&NewJob {
            max_attempts: 3,
            ..NewJob::new("test", "{}")
        })
        .unwrap()
        .job
        .id;
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            JobOutcome::Retry {
                after: Some(Duration::ZERO),
                code: "busy".to_owned(),
            }
        })],
        2,
    )
    .unwrap();
    assert!(settled(&library, id, JobState::Failed));
    let failed = job(&library, id);
    assert_eq!(
        (failed.attempts, failed.error_code.as_deref()),
        (3, Some("busy"))
    );
    assert_eq!(runs.load(Ordering::SeqCst), 3);
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn cancelling_stops_a_run_and_drops_its_result() {
    let (_dir, library) = create();
    let id = enqueue(&library, "test").id;
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", |context| {
            until_cancelled(context);
            JobOutcome::Done
        })],
        1,
    )
    .unwrap();
    assert!(settled(&library, id, JobState::Running));
    runner.cancel(id).unwrap();
    assert!(settled(&library, id, JobState::Cancelled));
    // The run has returned `Done` by now; the job stays cancelled.
    thread::sleep(Duration::from_millis(50));
    assert_eq!(job(&library, id).state, JobState::Cancelled);
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn a_panicking_task_fails_its_job_and_the_worker_goes_on() {
    let (_dir, library) = create();
    let broken = library
        .enqueue_job(&NewJob::new("test", "panic"))
        .unwrap()
        .job
        .id;
    let fine = enqueue(&library, "test").id;
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", |context| {
            assert_ne!(context.job().payload, "panic", "planned panic");
            JobOutcome::Done
        })],
        1,
    )
    .unwrap();
    assert!(settled(&library, fine, JobState::Done));
    let failed = job(&library, broken);
    assert_eq!(
        (failed.state, failed.error_code.as_deref()),
        (JobState::Failed, Some(JOB_CODE_PANICKED))
    );
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn an_outcome_the_queue_refuses_fails_the_job() {
    let (_dir, library) = create();
    let id = enqueue(&library, "test").id;
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", |_| JobOutcome::Failed {
            code: "Not A Code".to_owned(),
        })],
        1,
    )
    .unwrap();
    assert!(settled(&library, id, JobState::Failed));
    assert_eq!(
        job(&library, id).error_code.as_deref(),
        Some("invalid_outcome")
    );
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn shutdown_returns_running_jobs_to_the_queue_uncounted() {
    let (_dir, library) = create();
    let id = enqueue(&library, "test").id;
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", |context| {
            until_cancelled(context);
            JobOutcome::Failed {
                code: "stopped".to_owned(),
            }
        })],
        2,
    )
    .unwrap();
    assert!(settled(&library, id, JobState::Running));
    assert!(runner.shutdown(Duration::from_secs(5)));
    let stopped = job(&library, id);
    assert_eq!((stopped.state, stopped.attempts), (JobState::Queued, 0));
}

#[test]
fn shutdown_reports_a_task_that_does_not_stop() {
    let (_dir, library) = create();
    let id = enqueue(&library, "test").id;
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", |_| {
            thread::sleep(Duration::from_millis(500));
            JobOutcome::Done
        })],
        1,
    )
    .unwrap();
    assert!(settled(&library, id, JobState::Running));
    assert!(!runner.shutdown(Duration::from_millis(50)));
    // The detached run still records its result.
    assert!(settled(&library, id, JobState::Done));
}

#[test]
fn jobs_of_other_kinds_stay_queued() {
    let (_dir, library) = create();
    let other = enqueue(&library, "other").id;
    let mine = enqueue(&library, "test").id;
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", |_| JobOutcome::Done)],
        1,
    )
    .unwrap();
    assert!(settled(&library, mine, JobState::Done));
    assert_eq!(job(&library, other).state, JobState::Queued);
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn a_task_adds_children_that_run() {
    let (_dir, library) = create();
    let parent = enqueue(&library, "list").id;
    let runner = Runner::start(
        Arc::clone(&library),
        vec![
            task("list", |context| {
                for index in 0..3 {
                    let child = NewJob {
                        parent: Some(context.job().id),
                        ..NewJob::new("item", index.to_string())
                    };
                    context.enqueue(&child).unwrap();
                }
                JobOutcome::Done
            }),
            task("item", |_| JobOutcome::Done),
        ],
        1,
    )
    .unwrap();
    assert!(eventually(Duration::from_secs(5), || {
        library.child_job_counts(parent).unwrap().done == 3
    }));
    assert_eq!(job(&library, parent).state, JobState::Done);
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn a_paused_run_is_not_counted_and_never_overlaps_its_resumed_run() {
    let (_dir, library) = create();
    let id = enqueue(&library, "test").id;
    let runs = Arc::new(AtomicUsize::new(0));
    let overlapping = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let (counted, active, peak) = (
        Arc::clone(&runs),
        Arc::clone(&overlapping),
        Arc::clone(&most),
    );
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", move |context| {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            let first = counted.fetch_add(1, Ordering::SeqCst) == 0;
            if first {
                until_cancelled(context);
                // A run takes a while to wind down after it was told to stop.
                thread::sleep(Duration::from_millis(200));
            }
            active.fetch_sub(1, Ordering::SeqCst);
            JobOutcome::Done
        })],
        2,
    )
    .unwrap();
    assert!(settled(&library, id, JobState::Running));
    runner.pause(id).unwrap();
    assert_eq!(job(&library, id).state, JobState::Paused);
    assert_eq!(runner.resume(id).unwrap(), 1);
    assert!(settled(&library, id, JobState::Done));
    assert_eq!(runs.load(Ordering::SeqCst), 2);
    assert_eq!(most.load(Ordering::SeqCst), 1);
    assert_eq!(job(&library, id).attempts, 1);
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn a_job_with_the_key_of_a_cancelled_run_waits_until_that_run_returned() {
    let (_dir, library) = create();
    let keyed = || NewJob {
        idempotency_key: Some("source:1".to_owned()),
        ..NewJob::new("test", "{}")
    };
    let first = library.enqueue_job(&keyed()).unwrap().job.id;
    let overlapping = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let (active, peak) = (Arc::clone(&overlapping), Arc::clone(&most));
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", move |context| {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            if context.job().id == first {
                until_cancelled(context);
                thread::sleep(Duration::from_millis(200));
            }
            active.fetch_sub(1, Ordering::SeqCst);
            JobOutcome::Done
        })],
        2,
    )
    .unwrap();
    assert!(settled(&library, first, JobState::Running));
    runner.cancel(first).unwrap();
    let second = runner.enqueue(&keyed()).unwrap();
    assert!(second.created);
    assert!(settled(&library, second.job.id, JobState::Done));
    assert_eq!(most.load(Ordering::SeqCst), 1);
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn a_result_the_database_refused_is_written_once_it_takes_writes_again() {
    let (dir, library) = create();
    let id = enqueue(&library, "test").id;
    let go = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let release = Arc::clone(&go);
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", move |_| {
            while !release.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(2));
            }
            JobOutcome::Done
        })],
        1,
    )
    .unwrap();
    assert!(settled(&library, id, JobState::Running));
    // Another program holds the write lock longer than the library waits for it.
    let blocker = rusqlite::Connection::open(root_in(&dir).join("library.db")).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    go.store(true, Ordering::SeqCst);
    thread::sleep(Duration::from_secs(6));
    blocker.execute_batch("ROLLBACK").unwrap();
    drop(blocker);
    assert!(settled(&library, id, JobState::Done));
    assert!(runner.shutdown(Duration::from_secs(5)));
}

#[test]
fn a_job_cut_short_by_a_crash_runs_after_the_library_is_opened_again() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    let id = enqueue(&library, "test").id;
    assert_eq!(
        library.claim_job(&["test"], &[], &[]).unwrap().unwrap().id,
        id
    );
    drop(library);

    let library = Arc::new(Library::open(root_in(&dir)).unwrap());
    assert_eq!(library.open_report().interrupted_jobs.requeued, 1);
    let runner = Runner::start(
        Arc::clone(&library),
        vec![task("test", |_| JobOutcome::Done)],
        1,
    )
    .unwrap();
    assert!(settled(&library, id, JobState::Done));
    assert_eq!(job(&library, id).attempts, 2);
    assert!(runner.shutdown(Duration::from_secs(5)));
}
