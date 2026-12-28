// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use spotless_core::{
    JOB_CODE_INTERRUPTED, Job, JobCounts, JobId, JobOutcome, JobState, MAX_JOB_DELAY,
    MAX_JOB_DEPTH, NewJob,
};
use spotless_storage::{Library, RecoveredJobs, StorageError};

const KINDS: &[&str] = &["test"];
const HOUR: Duration = Duration::from_secs(3600);

fn root_in(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("library")
}

fn create() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    (dir, library)
}

fn raw(root: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(root.join("library.db")).unwrap()
}

fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

fn add(library: &Library, new: NewJob) -> Job {
    library.enqueue_job(&new).unwrap().job
}

fn plain(library: &Library) -> Job {
    add(library, NewJob::new("test", "{}"))
}

fn child(library: &Library, parent: &Job) -> Job {
    add(
        library,
        NewJob {
            parent: Some(parent.id),
            ..NewJob::new("test", "{}")
        },
    )
}

fn claim(library: &Library) -> Option<Job> {
    library.claim_job(KINDS, &[], &[]).unwrap()
}

fn get(library: &Library, id: JobId) -> Job {
    library.job(id).unwrap().unwrap()
}

fn state(library: &Library, id: JobId) -> JobState {
    get(library, id).state
}

fn retry(after: Option<Duration>) -> JobOutcome {
    JobOutcome::Retry {
        after,
        code: "busy".to_owned(),
    }
}

fn failed() -> JobOutcome {
    JobOutcome::Failed {
        code: "broken".to_owned(),
    }
}

/// Runs the next due job to `outcome`.
fn run(library: &Library, outcome: &JobOutcome) -> Job {
    let job = claim(library).expect("a job is due");
    assert!(library.finish_job(job.id, job.lease, outcome).unwrap());
    job
}

#[test]
fn an_active_job_holds_its_key_until_it_finishes() {
    let (_dir, library) = create();
    let keyed = || NewJob {
        idempotency_key: Some("source:1".to_owned()),
        ..NewJob::new("test", "{}")
    };
    let first = library.enqueue_job(&keyed()).unwrap();
    assert!(first.created);
    assert_eq!(first.job.state, JobState::Queued);
    let again = library.enqueue_job(&keyed()).unwrap();
    assert!(!again.created);
    assert_eq!(again.job.id, first.job.id);

    let running = claim(&library).unwrap();
    let while_running = library.enqueue_job(&keyed()).unwrap();
    assert_eq!(
        (while_running.job.id, while_running.created),
        (running.id, false)
    );
    assert_eq!(while_running.job.state, JobState::Running);

    assert!(
        library
            .finish_job(running.id, running.lease, &JobOutcome::Done)
            .unwrap()
    );
    let after_done = library.enqueue_job(&keyed()).unwrap();
    assert!(after_done.created);
    assert_ne!(after_done.job.id, first.job.id);

    library.cancel_job(after_done.job.id).unwrap();
    assert!(library.enqueue_job(&keyed()).unwrap().created);
}

#[test]
fn a_key_is_held_within_one_parent_so_cancelling_one_tree_leaves_another_alone() {
    let (_dir, library) = create();
    let first = plain(&library);
    let second = plain(&library);
    let keyed = |parent: &Job| NewJob {
        parent: Some(parent.id),
        idempotency_key: Some("track:42".to_owned()),
        ..NewJob::new("test", "{}")
    };
    let of_first = library.enqueue_job(&keyed(&first)).unwrap();
    let of_second = library.enqueue_job(&keyed(&second)).unwrap();
    assert!(of_first.created && of_second.created);
    assert_eq!(of_second.job.parent, Some(second.id));
    let again = library.enqueue_job(&keyed(&first)).unwrap();
    assert_eq!((again.job.id, again.created), (of_first.job.id, false));

    library.cancel_job(first.id).unwrap();
    assert_eq!(state(&library, of_first.job.id), JobState::Cancelled);
    assert_eq!(state(&library, of_second.job.id), JobState::Queued);
}

#[test]
fn invalid_jobs_and_children_of_unknown_parents_are_refused() {
    let (_dir, library) = create();
    assert!(matches!(
        library.enqueue_job(&NewJob::new("Bad Kind", "{}")),
        Err(StorageError::Invalid(_))
    ));
    let orphan = NewJob {
        parent: Some(JobId::generate()),
        ..NewJob::new("test", "{}")
    };
    assert!(matches!(
        library.enqueue_job(&orphan),
        Err(StorageError::NotFound("active parent job"))
    ));
    assert!(library.jobs(None, 10, 0).unwrap().is_empty());
    assert!(matches!(
        library.cancel_job(JobId::generate()),
        Err(StorageError::NotFound("job"))
    ));
    let job = plain(&library);
    let claimed = claim(&library).unwrap();
    let bad_code = JobOutcome::Failed {
        code: "No Code".to_owned(),
    };
    assert!(matches!(
        library.finish_job(job.id, claimed.lease, &bad_code),
        Err(StorageError::Invalid(_))
    ));
    assert_eq!(state(&library, job.id), JobState::Running);
}

#[test]
fn the_database_refuses_an_oversized_payload_written_past_the_library() {
    let (dir, library) = create();
    drop(library);
    let inserted = raw(&root_in(&dir)).execute(
        "INSERT INTO jobs (id, kind, payload, state, attempts, max_attempts, lease, \
         next_run_at_ms, created_at_ms, updated_at_ms) \
         VALUES ('x', 'test', ?1, 'queued', 0, 1, 0, 0, 0, 0)",
        ["\u{0436}".repeat(32 * 1024 + 1)],
    );
    assert!(inserted.is_err(), "the payload limit counts bytes");
}

#[test]
fn claims_take_the_longest_due_job_of_the_given_kinds() {
    let (_dir, library) = create();
    let first = plain(&library);
    let second = plain(&library);
    let other = add(&library, NewJob::new("other", "{}"));
    let later = add(
        &library,
        NewJob {
            delay: HOUR,
            ..NewJob::new("test", "{}")
        },
    );

    let claimed = claim(&library).unwrap();
    assert_eq!(claimed.id, first.id);
    assert_eq!(
        (claimed.state, claimed.attempts, claimed.lease),
        (JobState::Running, 1, 1)
    );
    assert_eq!(get(&library, first.id), claimed);
    assert_eq!(claim(&library).unwrap().id, second.id);
    assert_eq!(claim(&library), None);

    let wait = library.next_job_due(KINDS, &[], &[]).unwrap().unwrap();
    assert!(
        wait > HOUR - Duration::from_secs(60) && wait <= HOUR,
        "{wait:?}"
    );
    assert_eq!(
        library.next_job_due(&["other"], &[], &[]).unwrap(),
        Some(Duration::ZERO)
    );
    assert_eq!(library.next_job_due(&["none"], &[], &[]).unwrap(), None);
    assert_eq!(library.next_job_due(&[], &[], &[]).unwrap(), None);
    assert_eq!(library.claim_job(&[], &[], &[]).unwrap(), None);
    assert_eq!(
        library
            .claim_job(&["test", "other"], &[], &[])
            .unwrap()
            .unwrap()
            .id,
        other.id
    );

    let excluded = plain(&library);
    assert_eq!(library.claim_job(KINDS, &[excluded.id], &[]).unwrap(), None);
    let wait = library
        .next_job_due(KINDS, &[excluded.id], &[])
        .unwrap()
        .unwrap();
    assert!(wait > Duration::ZERO, "only the delayed job is left");
    assert_eq!(claim(&library).unwrap().id, excluded.id);
    assert_eq!(state(&library, later.id), JobState::Queued);
}

#[test]
fn a_retry_waits_and_the_last_attempt_fails() {
    let (_dir, library) = create();
    let job = add(
        &library,
        NewJob {
            max_attempts: 2,
            ..NewJob::new("test", "{}")
        },
    );
    let before = now_ms();
    run(&library, &retry(Some(HOUR)));
    let waiting = get(&library, job.id);
    assert_eq!(waiting.state, JobState::Queued);
    assert_eq!(waiting.error_code.as_deref(), Some("busy"));
    assert_eq!(waiting.attempts, 1);
    let hour = i64::try_from(HOUR.as_millis()).unwrap();
    assert!(waiting.next_run_at_ms >= before + hour && waiting.next_run_at_ms <= now_ms() + hour);
    assert_eq!(claim(&library), None);

    library.pause_job(job.id).unwrap();
    library.resume_job(job.id).unwrap();
    assert_eq!(
        claim(&library),
        None,
        "resuming keeps the time it waits for"
    );

    drop(library);
    let (_dir, library) = create();
    let job = add(
        &library,
        NewJob {
            max_attempts: 2,
            ..NewJob::new("test", "{}")
        },
    );
    run(&library, &retry(Some(Duration::ZERO)));
    run(&library, &retry(None));
    let failed = get(&library, job.id);
    assert_eq!(
        (failed.state, failed.attempts, failed.error_code.as_deref()),
        (JobState::Failed, 2, Some("busy"))
    );
}

#[test]
fn a_retry_without_a_delay_backs_off_and_a_long_one_is_capped() {
    let (_dir, library) = create();
    let soon = plain(&library);
    let before = now_ms();
    run(&library, &retry(None));
    let next = get(&library, soon.id).next_run_at_ms;
    assert!(
        next >= before && next <= now_ms() + 5_000,
        "{}",
        next - before
    );

    let far = plain(&library);
    let before = now_ms();
    run(&library, &retry(Some(Duration::MAX)));
    let cap = i64::try_from(MAX_JOB_DELAY.as_millis()).unwrap();
    let next = get(&library, far.id).next_run_at_ms;
    assert!(next >= before + cap && next <= now_ms() + cap);
}

#[test]
fn a_result_counts_only_for_the_current_run() {
    let (_dir, library) = create();
    let cancelled = plain(&library);
    let run_one = claim(&library).unwrap();
    assert_eq!(
        library.cancel_job(cancelled.id).unwrap(),
        vec![cancelled.id]
    );
    assert!(
        !library
            .finish_job(run_one.id, run_one.lease, &JobOutcome::Done)
            .unwrap()
    );
    assert!(!library.release_job(run_one.id, run_one.lease).unwrap());
    assert_eq!(state(&library, cancelled.id), JobState::Cancelled);

    let paused = plain(&library);
    let old = claim(&library).unwrap();
    assert_eq!(library.pause_job(paused.id).unwrap(), vec![paused.id]);
    let held = get(&library, paused.id);
    assert_eq!((held.state, held.attempts), (JobState::Paused, 0));
    assert_eq!(library.resume_job(paused.id).unwrap(), 1);
    let new = claim(&library).unwrap();
    assert_eq!((new.lease, new.attempts), (2, 1));
    assert!(!library.finish_job(paused.id, old.lease, &failed()).unwrap());
    assert!(!library.finish_job(paused.id, u64::MAX, &failed()).unwrap());
    assert!(
        library
            .finish_job(paused.id, new.lease, &JobOutcome::Done)
            .unwrap()
    );
    assert!(
        !library.finish_job(paused.id, new.lease, &failed()).unwrap(),
        "a finished run takes no second result"
    );
    assert_eq!(state(&library, paused.id), JobState::Done);
}

#[test]
fn a_released_run_goes_back_to_the_queue_uncounted() {
    let (_dir, library) = create();
    let job = plain(&library);
    let claimed = claim(&library).unwrap();
    assert!(library.release_job(job.id, claimed.lease).unwrap());
    let released = get(&library, job.id);
    assert_eq!((released.state, released.attempts), (JobState::Queued, 0));
    assert_eq!(claim(&library).unwrap().lease, 2);
}

#[test]
fn cancelling_reaches_every_active_descendant_and_closes_the_parent() {
    let (_dir, library) = create();
    let parent = plain(&library);
    let queued = child(&library, &parent);
    let grandchild = child(&library, &queued);
    let of_kind = |kind: &str| {
        add(
            &library,
            NewJob {
                parent: Some(parent.id),
                ..NewJob::new(kind, "{}")
            },
        )
    };
    let done = of_kind("quick");
    let running = of_kind("slow");
    let quick = library.claim_job(&["quick"], &[], &[]).unwrap().unwrap();
    library
        .finish_job(done.id, quick.lease, &JobOutcome::Done)
        .unwrap();
    library.claim_job(&["slow"], &[], &[]).unwrap().unwrap();

    assert_eq!(library.cancel_job(parent.id).unwrap(), vec![running.id]);
    for job in [&parent, &queued, &grandchild, &running] {
        assert_eq!(state(&library, job.id), JobState::Cancelled, "{job:?}");
    }
    assert_eq!(state(&library, done.id), JobState::Done);
    assert_eq!(
        library.child_job_counts(parent.id).unwrap(),
        JobCounts {
            cancelled: 2,
            done: 1,
            ..JobCounts::default()
        }
    );
    let late = NewJob {
        parent: Some(parent.id),
        ..NewJob::new("test", "{}")
    };
    assert!(matches!(
        library.enqueue_job(&late),
        Err(StorageError::NotFound("active parent job"))
    ));
    assert_eq!(library.cancel_job(parent.id).unwrap(), Vec::<JobId>::new());
}

#[test]
fn a_paused_tree_takes_new_children_paused_and_resumes_together() {
    let (_dir, library) = create();
    let parent = plain(&library);
    let queued = child(&library, &parent);
    let running = add(
        &library,
        NewJob {
            parent: Some(parent.id),
            ..NewJob::new("slow", "{}")
        },
    );
    let claimed = library.claim_job(&["slow"], &[], &[]).unwrap().unwrap();

    assert_eq!(library.pause_job(parent.id).unwrap(), vec![running.id]);
    let late = child(&library, &parent);
    assert_eq!(late.state, JobState::Paused);
    for job in [&parent, &queued, &running, &late] {
        assert_eq!(state(&library, job.id), JobState::Paused);
    }
    assert_eq!(get(&library, running.id).attempts, 0);
    assert_eq!(
        library.claim_job(&["test", "slow"], &[], &[]).unwrap(),
        None
    );
    assert!(
        !library
            .finish_job(running.id, claimed.lease, &JobOutcome::Done)
            .unwrap()
    );

    assert_eq!(library.resume_job(parent.id).unwrap(), 4);
    assert_eq!(library.resume_job(parent.id).unwrap(), 0);
    assert_eq!(
        library.child_job_counts(parent.id).unwrap(),
        JobCounts {
            queued: 3,
            ..JobCounts::default()
        }
    );
    assert_eq!(claim(&library).unwrap().id, parent.id);
}

#[test]
fn retrying_requeues_failed_jobs_unless_another_holds_their_key() {
    let (_dir, library) = create();
    let keyed = || NewJob {
        idempotency_key: Some("k".to_owned()),
        ..NewJob::new("test", "{}")
    };
    let job = add(&library, keyed());
    run(&library, &failed());
    assert_eq!(library.retry_job(job.id).unwrap(), 1);
    let again = get(&library, job.id);
    assert_eq!(
        (again.state, again.attempts, again.error_code),
        (JobState::Queued, 0, None)
    );
    assert_eq!(library.retry_job(job.id).unwrap(), 0);

    run(&library, &failed());
    let newer = library.enqueue_job(&keyed()).unwrap();
    assert!(newer.created);
    assert_eq!(library.retry_job(job.id).unwrap(), 0);
    assert_eq!(state(&library, job.id), JobState::Failed);

    library.cancel_job(newer.job.id).unwrap();
    let parent = plain(&library);
    let broken = child(&library, &parent);
    let fine = child(&library, &parent);
    run(&library, &JobOutcome::Done);
    run(&library, &failed());
    run(&library, &JobOutcome::Done);
    assert_eq!(state(&library, broken.id), JobState::Failed);
    assert_eq!(state(&library, fine.id), JobState::Done);
    assert_eq!(library.retry_job(parent.id).unwrap(), 1);
    assert_eq!(state(&library, broken.id), JobState::Queued);
}

/// Adds a child of `kind` to `parent` and runs it to a failure.
fn failed_child(library: &Library, parent: &Job, kind: &str, key: Option<&str>) -> Job {
    let job = add(
        library,
        NewJob {
            parent: Some(parent.id),
            idempotency_key: key.map(str::to_owned),
            ..NewJob::new(kind, "{}")
        },
    );
    let claimed = library.claim_job(&[kind], &[], &[]).unwrap().unwrap();
    assert_eq!(claimed.id, job.id);
    assert!(
        library
            .finish_job(job.id, claimed.lease, &failed())
            .unwrap()
    );
    job
}

#[test]
fn retrying_a_tree_requeues_one_of_the_failed_jobs_that_share_a_key() {
    let (_dir, library) = create();
    let parent = plain(&library);
    let older = failed_child(&library, &parent, "item", Some("track:1"));
    let newer = failed_child(&library, &parent, "item", Some("track:1"));
    let unkeyed = failed_child(&library, &parent, "item", None);
    assert_eq!(library.retry_job(parent.id).unwrap(), 2);
    assert_eq!(state(&library, older.id), JobState::Failed);
    assert_eq!(state(&library, newer.id), JobState::Queued);
    assert_eq!(state(&library, unkeyed.id), JobState::Queued);
}

#[test]
fn retrying_brings_back_no_work_under_a_cancelled_job_and_holds_it_under_a_paused_one() {
    let (_dir, library) = create();
    let cancelled = plain(&library);
    let under_cancelled = failed_child(&library, &cancelled, "item", None);
    library.cancel_job(cancelled.id).unwrap();
    assert_eq!(library.retry_job(cancelled.id).unwrap(), 0);
    assert_eq!(library.retry_job(under_cancelled.id).unwrap(), 0);
    assert_eq!(state(&library, under_cancelled.id), JobState::Failed);

    let paused = plain(&library);
    let of_kind = |parent: &Job, kind: &str| {
        add(
            &library,
            NewJob {
                parent: Some(parent.id),
                ..NewJob::new(kind, "{}")
            },
        )
    };
    let middle = of_kind(&paused, "item");
    let under_paused = of_kind(&middle, "leaf");
    for kind in ["item", "leaf"] {
        let claimed = library.claim_job(&[kind], &[], &[]).unwrap().unwrap();
        assert!(
            library
                .finish_job(claimed.id, claimed.lease, &failed())
                .unwrap()
        );
    }
    library.pause_job(paused.id).unwrap();
    assert_eq!(library.retry_job(under_paused.id).unwrap(), 1);
    assert_eq!(state(&library, under_paused.id), JobState::Paused);
    assert_eq!(library.retry_job(paused.id).unwrap(), 1);
    assert_eq!(state(&library, middle.id), JobState::Paused);
    assert_eq!(
        library
            .claim_job(&["test", "item", "leaf"], &[], &[])
            .unwrap(),
        None
    );
    assert_eq!(library.resume_job(paused.id).unwrap(), 3);
}

#[test]
fn reopening_requeues_interrupted_runs_apart_and_fails_exhausted_ones() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    let limited = |max_attempts| NewJob {
        max_attempts,
        ..NewJob::new("test", "{}")
    };
    let first = add(&library, limited(3));
    let second = add(&library, limited(3));
    let last_try = add(&library, limited(1));
    let waiting = plain(&library);
    for _ in 0..3 {
        claim(&library).unwrap();
    }
    drop(library);

    let before = now_ms();
    let library = Library::open(root_in(&dir)).unwrap();
    assert_eq!(
        library.open_report().interrupted_jobs,
        RecoveredJobs {
            requeued: 2,
            failed: 1
        }
    );
    let exhausted = get(&library, last_try.id);
    assert_eq!(
        (exhausted.state, exhausted.error_code.as_deref()),
        (JobState::Failed, Some(JOB_CODE_INTERRUPTED))
    );
    let first = get(&library, first.id);
    let second = get(&library, second.id);
    assert_eq!((first.state, first.attempts), (JobState::Queued, 1));
    assert!(first.next_run_at_ms >= before + 2_000);
    assert!(second.next_run_at_ms >= first.next_run_at_ms + 2_000);
    assert_eq!(claim(&library).unwrap().id, waiting.id);
    assert_eq!(claim(&library), None);
    drop(library);

    let library = Library::open(root_in(&dir)).unwrap();
    assert_eq!(
        library.open_report().interrupted_jobs,
        RecoveredJobs {
            requeued: 1,
            failed: 0
        }
    );
}

#[test]
fn pruning_removes_old_finished_trees_and_keeps_active_or_recent_ones() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    let old = plain(&library);
    let old_child = child(&library, &old);
    let busy = plain(&library);
    let busy_child = child(&library, &busy);
    let fresh = plain(&library);
    let fresh_child = child(&library, &fresh);
    let recent = plain(&library);
    for _ in 0..7 {
        run(&library, &JobOutcome::Done);
    }
    drop(library);
    let old_ids = [old.id, old_child.id, busy.id, fresh.id, recent.id];
    let raw = raw(&root_in(&dir));
    for id in old_ids {
        raw.execute(
            "UPDATE jobs SET updated_at_ms = 0 WHERE id = ?1",
            [id.to_string()],
        )
        .unwrap();
    }
    raw.execute(
        "UPDATE jobs SET state = 'queued' WHERE id = ?1",
        [busy_child.id.to_string()],
    )
    .unwrap();
    raw.execute(
        "UPDATE jobs SET updated_at_ms = ?2 WHERE id = ?1",
        rusqlite::params![recent.id.to_string(), now_ms()],
    )
    .unwrap();
    drop(raw);

    let library = Library::open(root_in(&dir)).unwrap();
    assert_eq!(library.prune_jobs(HOUR).unwrap(), 1);
    assert_eq!(library.job(old.id).unwrap(), None);
    assert_eq!(library.job(old_child.id).unwrap(), None);
    for kept in [busy.id, busy_child.id, fresh.id, fresh_child.id, recent.id] {
        assert!(library.job(kept).unwrap().is_some());
    }
    assert_eq!(library.prune_jobs(HOUR).unwrap(), 0);
}

#[test]
fn listing_shows_roots_newest_first_and_children_in_order() {
    let (_dir, library) = create();
    let older = plain(&library);
    let first = child(&library, &older);
    let second = child(&library, &older);
    let newer = plain(&library);
    let roots: Vec<JobId> = library
        .jobs(None, 10, 0)
        .unwrap()
        .iter()
        .map(|job| job.id)
        .collect();
    assert_eq!(roots, [newer.id, older.id]);
    let children: Vec<JobId> = library
        .jobs(Some(older.id), 10, 0)
        .unwrap()
        .iter()
        .map(|job| job.id)
        .collect();
    assert_eq!(children, [first.id, second.id]);
    assert_eq!(library.jobs(Some(older.id), 1, 1).unwrap()[0].id, second.id);
}

#[test]
fn a_parent_cycle_planted_in_the_database_ends_every_walk() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    let a = plain(&library);
    let b = child(&library, &a);
    drop(library);
    raw(&root_in(&dir))
        .execute(
            "UPDATE jobs SET parent_id = ?2 WHERE id = ?1",
            [a.id.to_string(), b.id.to_string()],
        )
        .unwrap();
    let library = Library::open(root_in(&dir)).unwrap();
    assert_eq!(library.pause_job(a.id).unwrap(), Vec::<JobId>::new());
    // In a cycle each job is below a paused one.
    assert_eq!(library.resume_job(b.id).unwrap(), 0);
    assert_eq!(library.retry_job(b.id).unwrap(), 0);
    assert_eq!(library.cancel_job(b.id).unwrap(), Vec::<JobId>::new());
    assert_eq!(state(&library, a.id), JobState::Cancelled);
    assert_eq!(library.prune_jobs(Duration::ZERO).unwrap(), 0);
}

#[test]
fn a_library_from_before_jobs_is_migrated_after_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    drop(Library::create(root_in(&dir)).unwrap());
    raw(&root_in(&dir))
        .execute_batch(
            "DROP INDEX tracks_album_cover; DROP INDEX tracks_cover; ALTER TABLE tracks DROP COLUMN cover_hash; \
             ALTER TABLE playlists DROP COLUMN cover_hash; \
             DROP INDEX jobs_active_key; DROP INDEX jobs_roots; DROP INDEX jobs_parent; \
             DROP INDEX jobs_waiting_changed; DROP INDEX jobs_due; DROP TABLE jobs; \
             PRAGMA user_version = 1;",
        )
        .unwrap();
    let library = Library::open(root_in(&dir)).unwrap();
    let backup = library.open_report().migration_backup.clone().unwrap();
    assert!(backup.ends_with("library-v1.db"), "{}", backup.display());
    assert_eq!(plain(&library).state, JobState::Queued);
}

const PLANT: &str = "INSERT INTO jobs (id, parent_id, kind, payload, state, attempts, max_attempts, \
                     lease, next_run_at_ms, error_code, created_at_ms, updated_at_ms) \
                     VALUES (?1, ?2, ?3, ?4, 'queued', ?5, 3, ?6, 0, ?7, 0, 0)";

#[test]
fn values_a_job_cannot_hold_are_refused_by_the_schema_and_planted_ones_close_the_library() {
    let dir = tempfile::tempdir().unwrap();
    drop(Library::create(root_in(&dir)).unwrap());
    let raw = raw(&root_in(&dir));
    let id = JobId::generate().to_string();
    let plant = |id: &str,
                 parent: Option<&str>,
                 kind: &str,
                 attempts: i64,
                 lease: i64,
                 code: Option<&str>| {
        raw.execute(
            PLANT,
            rusqlite::params![id, parent, kind, "{}", attempts, lease, code],
        )
    };
    let invalid = [
        plant("x", None, "test", 0, 0, None),
        plant(&id.to_uppercase(), None, "test", 0, 0, None),
        plant(&id, Some("not-a-uuid"), "test", 0, 0, None),
        plant(&id, None, "Bad Kind", 0, 0, None),
        plant(&id, None, "test", 4, 0, None),
        plant(&id, None, "test", 5_000_000_000, 0, None),
        plant(&id, None, "test", 0, i64::MAX, None),
        plant(&id, None, "test", 0, -1, None),
        plant(&id, None, "test", 0, 0, Some("Not a code")),
    ];
    for (index, result) in invalid.iter().enumerate() {
        assert!(result.is_err(), "row {index} was stored");
    }
    raw.execute_batch("PRAGMA ignore_check_constraints = ON;")
        .unwrap();
    plant(&id, None, "test", 5_000_000_000, 0, None).unwrap();
    drop(raw);
    assert!(matches!(
        Library::open(root_in(&dir)),
        Err(StorageError::DatabaseCorrupt)
    ));
}

#[test]
fn a_job_at_the_edge_of_its_ranges_is_still_claimed_and_listed() {
    let dir = tempfile::tempdir().unwrap();
    drop(Library::create(root_in(&dir)).unwrap());
    let id: JobId = JobId::generate();
    raw(&root_in(&dir))
        .execute(
            "INSERT INTO jobs (id, kind, payload, state, attempts, max_attempts, lease, \
             next_run_at_ms, created_at_ms, updated_at_ms) \
             VALUES (?1, 'test', CAST(X'7BFF7D' AS TEXT), 'queued', 3, 3, ?2, 0, 0, 0)",
            rusqlite::params![id.to_string(), (1_i64 << 53) - 1],
        )
        .unwrap();
    let library = Library::open(root_in(&dir)).unwrap();
    assert_eq!(library.jobs(None, 10, 0).unwrap().len(), 1);
    let claimed = claim(&library).unwrap();
    assert_eq!(claimed.id, id);
    assert_eq!((claimed.attempts, claimed.lease), (3, 0));
    assert_eq!(claimed.payload, "{\u{FFFD}}");
    assert!(
        library
            .finish_job(id, claimed.lease, &retry(Some(Duration::ZERO)))
            .unwrap()
    );
    assert_eq!(state(&library, id), JobState::Failed);
}

#[test]
fn a_tree_cannot_grow_deeper_than_the_limit_and_one_at_the_limit_is_pruned() {
    let (_dir, library) = create();
    let root = plain(&library);
    let mut deepest = root.clone();
    for _ in 0..MAX_JOB_DEPTH {
        deepest = child(&library, &deepest);
    }
    let too_deep = NewJob {
        parent: Some(deepest.id),
        ..NewJob::new("test", "{}")
    };
    assert!(matches!(
        library.enqueue_job(&too_deep),
        Err(StorageError::Invalid(_))
    ));
    library.cancel_job(root.id).unwrap();
    // Pruning keeps jobs changed within the age, here the current millisecond.
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(library.prune_jobs(Duration::ZERO).unwrap(), 1);
    assert_eq!(library.job(deepest.id).unwrap(), None);
}

#[test]
fn a_job_waits_while_a_run_with_its_key_may_still_be_winding_down() {
    let (_dir, library) = create();
    let keyed = || NewJob {
        idempotency_key: Some("source:1".to_owned()),
        ..NewJob::new("test", "{}")
    };
    let first = add(&library, keyed());
    claim(&library).unwrap();
    library.cancel_job(first.id).unwrap();
    let second = library.enqueue_job(&keyed()).unwrap();
    assert!(second.created);
    assert_eq!(
        library
            .claim_job(KINDS, &[first.id], &["source:1"])
            .unwrap(),
        None
    );
    assert_eq!(
        library
            .next_job_due(KINDS, &[first.id], &["source:1"])
            .unwrap(),
        None
    );
    let unkeyed = plain(&library);
    assert_eq!(
        library
            .claim_job(KINDS, &[first.id], &["source:1"])
            .unwrap()
            .unwrap()
            .id,
        unkeyed.id
    );
    assert_eq!(claim(&library).unwrap().id, second.job.id);
}

#[test]
fn jobs_scheduled_under_a_clock_that_went_back_keep_only_the_wait_they_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    let due = plain(&library);
    let waiting = plain(&library);
    drop(library);
    // Both were written while the clock ran an hour ahead: one due at once, one an hour
    // after that.
    let hour = i64::try_from(HOUR.as_millis()).unwrap();
    let ahead = now_ms() + hour;
    let raw = raw(&root_in(&dir));
    for (job, wait) in [(&due, 0), (&waiting, hour)] {
        raw.execute(
            "UPDATE jobs SET updated_at_ms = ?2, next_run_at_ms = ?2 + ?3 WHERE id = ?1",
            rusqlite::params![job.id.to_string(), ahead, wait],
        )
        .unwrap();
    }
    drop(raw);

    let library = Library::open(root_in(&dir)).unwrap();
    assert_eq!(claim(&library).unwrap().id, due.id);
    assert_eq!(claim(&library), None);
    let left = library.next_job_due(KINDS, &[], &[]).unwrap().unwrap();
    assert!(
        left > HOUR - Duration::from_secs(60) && left <= HOUR,
        "{left:?}"
    );
}

#[test]
fn values_that_slip_past_length_and_pattern_checks_are_refused_too() {
    let dir = tempfile::tempdir().unwrap();
    drop(Library::create(root_in(&dir)).unwrap());
    let raw = raw(&root_in(&dir));
    let id = JobId::generate().to_string();
    let insert = |id: &str, kind: &str, key: &str, code: &str| {
        raw.execute(
            &format!(
                "INSERT INTO jobs (id, kind, payload, idempotency_key, state, attempts, \
                 max_attempts, lease, next_run_at_ms, error_code, created_at_ms, updated_at_ms) \
                 VALUES ({id}, {kind}, '{{}}', {key}, 'queued', 0, 3, 0, 0, {code}, 0, 0)"
            ),
            [],
        )
    };
    let quoted = format!("'{id}'");
    let attempts = [
        (
            "'0000000--0000-0000-0000-000000000000'",
            "'test'",
            "NULL",
            "NULL",
        ),
        (&format!("'{}'", "-".repeat(36)), "'test'", "NULL", "NULL"),
        (&format!("'{id}' || char(0)"), "'test'", "NULL", "NULL"),
        (&quoted, "CAST(X'6100FF' AS TEXT)", "NULL", "NULL"),
        (&quoted, "'test'", "NULL", "CAST(X'7800FF' AS TEXT)"),
        (
            &quoted,
            "'test'",
            "'k' || char(0) || printf('%.600c', 'x')",
            "NULL",
        ),
    ];
    for (index, (id, kind, key, code)) in attempts.into_iter().enumerate() {
        assert!(
            insert(id, kind, key, code).is_err(),
            "row {index} was stored"
        );
    }
    insert(&quoted, "'test'", "'k'", "NULL").unwrap();
}

#[test]
fn paused_jobs_scheduled_under_a_clock_that_went_back_keep_only_their_wait_too() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    let paused = plain(&library);
    let paused_later = plain(&library);
    library.pause_job(paused.id).unwrap();
    library.pause_job(paused_later.id).unwrap();
    let queued_then_paused = plain(&library);
    drop(library);
    let day = 24 * i64::try_from(HOUR.as_millis()).unwrap();
    let ahead = now_ms() + day;
    let raw = raw(&root_in(&dir));
    for job in [&paused, &paused_later, &queued_then_paused] {
        raw.execute(
            "UPDATE jobs SET updated_at_ms = ?2, next_run_at_ms = ?2 WHERE id = ?1",
            rusqlite::params![job.id.to_string(), ahead],
        )
        .unwrap();
    }
    drop(raw);

    let library = Library::open(root_in(&dir)).unwrap();
    // Paused before any claim saw the clock, resumed at once.
    library.resume_job(paused.id).unwrap();
    // Paused while a claim found nothing else due.
    library.pause_job(queued_then_paused.id).unwrap();
    assert_eq!(claim(&library).unwrap().id, paused.id);
    assert_eq!(claim(&library), None);
    library.resume_job(paused_later.id).unwrap();
    library.resume_job(queued_then_paused.id).unwrap();
    let mut claimed = vec![claim(&library).unwrap().id, claim(&library).unwrap().id];
    claimed.sort();
    let mut expected = vec![paused_later.id, queued_then_paused.id];
    expected.sort();
    assert_eq!(claimed, expected);
}

#[test]
fn pruning_a_cancelled_job_does_not_free_the_key_of_its_unfinished_run() {
    let (_dir, library) = create();
    let keyed = || NewJob {
        idempotency_key: Some("source:1".to_owned()),
        ..NewJob::new("test", "{}")
    };
    let first = add(&library, keyed());
    claim(&library).unwrap();
    library.cancel_job(first.id).unwrap();
    // Pruning keeps jobs changed within the age, here the current millisecond.
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(library.prune_jobs(Duration::ZERO).unwrap(), 1);
    let second = library.enqueue_job(&keyed()).unwrap();
    assert!(second.created);
    assert_eq!(
        library
            .claim_job(KINDS, &[first.id], &["source:1"])
            .unwrap(),
        None
    );
}

#[test]
fn resuming_a_child_of_a_paused_job_leaves_it_paused_with_its_parent() {
    let (_dir, library) = create();
    let parent = plain(&library);
    let item = child(&library, &parent);
    library.pause_job(parent.id).unwrap();
    assert_eq!(library.resume_job(item.id).unwrap(), 0);
    assert_eq!(state(&library, item.id), JobState::Paused);
    assert_eq!(claim(&library), None);
    assert_eq!(library.resume_job(parent.id).unwrap(), 2);
}
