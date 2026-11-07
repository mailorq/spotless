// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params, params_from_iter};
use spotless_core::{
    DomainError, JOB_CODE_INTERRUPTED, Job, JobCounts, JobId, JobOutcome, JobState, MAX_JOB_DELAY,
    MAX_JOB_DEPTH, NewJob, jittered_backoff,
};

use crate::db;
use crate::error::{Result, StorageError};
use crate::store::{conversion_error, parse_column};

/// Without a delay from the task, a failed run is tried again after a random delay up to
/// 5 s doubled per attempt, at most 10 minutes.
const RETRY_BASE: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(600);
/// Jobs whose run was cut short by the end of the process come back one at a time, this far
/// apart, so a restart does not start them all at once and a job that ends the process
/// cannot restart it in a tight loop.
const RESUME_SPACING: Duration = Duration::from_secs(2);

const COLUMNS: &str = "id, parent_id, kind, payload, idempotency_key, state, attempts, \
                       max_attempts, lease, next_run_at_ms, error_code, created_at_ms, \
                       updated_at_ms";
/// The job given as `?1` and its descendants. `UNION` rather than `UNION ALL` ends the
/// walk on a cycle, which only a database changed by someone else can hold.
const SUBTREE: &str = "WITH RECURSIVE tree(id) AS (SELECT ?1 \
                       UNION SELECT jobs.id FROM jobs JOIN tree ON jobs.parent_id = tree.id)";

/// The job a call to enqueue stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enqueued {
    pub job: Job,
    /// `false` when an active job with the same idempotency key was returned instead.
    pub created: bool,
}

/// What reopening the library did to jobs whose run was cut short.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecoveredJobs {
    pub requeued: usize,
    /// Jobs that had used all their attempts; they failed as interrupted.
    pub failed: usize,
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// Free text as stored. SQLite does not check that text is valid UTF-8, so invalid bytes
/// are replaced rather than making the row unreadable; the task sees a payload it cannot
/// parse and fails the job.
fn lossy_text(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<String>> {
    match row.get_ref(index)? {
        ValueRef::Null => Ok(None),
        value => Ok(Some(
            String::from_utf8_lossy(value.as_bytes()?).into_owned(),
        )),
    }
}

fn job_from_row(row: &Row<'_>) -> rusqlite::Result<Job> {
    let state: String = row.get(5)?;
    Ok(Job {
        id: parse_column(row, 0)?,
        parent: row
            .get::<_, Option<String>>(1)?
            .map(|text| text.parse().map_err(|error| conversion_error(1, error)))
            .transpose()?,
        kind: row.get(2)?,
        payload: lossy_text(row, 3)?.unwrap_or_default(),
        idempotency_key: lossy_text(row, 4)?,
        state: state.parse().map_err(|error| conversion_error(5, error))?,
        attempts: row.get(6)?,
        max_attempts: row.get(7)?,
        lease: {
            let lease: i64 = row.get(8)?;
            u64::try_from(lease).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(8, lease))?
        },
        next_run_at_ms: row.get(9)?,
        error_code: row.get(10)?,
        created_at_ms: row.get(11)?,
        updated_at_ms: row.get(12)?,
    })
}

fn placeholders(first: usize, count: usize) -> String {
    (first..first + count)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn enqueue(transaction: &Transaction<'_>, new: &NewJob) -> Result<Enqueued> {
    new.validate()?;
    if let Some(key) = &new.idempotency_key {
        let active = transaction
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM jobs WHERE idempotency_key = ?1 \
                     AND parent_id IS ?2 AND state IN ('queued', 'running', 'paused')"
                ),
                params![key, new.parent.map(|parent| parent.to_string())],
                job_from_row,
            )
            .optional()?;
        if let Some(job) = active {
            return Ok(Enqueued {
                job,
                created: false,
            });
        }
    }
    // A child joins only an active parent, so a parent cancelled while its task was still
    // adding children cannot gain new work afterwards.
    let state = match new.parent {
        None => JobState::Queued,
        Some(parent) => {
            let found: Option<String> = transaction
                .query_row(
                    "SELECT state FROM jobs WHERE id = ?1",
                    [parent.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            let state = match found.map(|state| state.parse::<JobState>()).transpose()? {
                Some(JobState::Paused) => JobState::Paused,
                Some(state) if state.is_active() => JobState::Queued,
                _ => return Err(StorageError::NotFound("active parent job")),
            };
            // Deleting a tree removes its levels through nested cascades, which SQLite
            // bounds; a shallow tree stays far below that bound.
            if ancestors(transaction, parent)? >= MAX_JOB_DEPTH {
                return Err(DomainError::InvalidField {
                    field: "parent",
                    reason: "nested too deeply",
                }
                .into());
            }
            state
        }
    };
    let now = db::now_ms();
    let job = Job {
        id: JobId::generate(),
        parent: new.parent,
        kind: new.kind.clone(),
        payload: new.payload.clone(),
        idempotency_key: new.idempotency_key.clone(),
        state,
        attempts: 0,
        max_attempts: new.max_attempts,
        lease: 0,
        next_run_at_ms: now.saturating_add(millis(new.delay)),
        error_code: None,
        created_at_ms: now,
        updated_at_ms: now,
    };
    transaction.execute(
        &format!(
            "INSERT INTO jobs ({COLUMNS}) VALUES ({})",
            placeholders(1, 13)
        ),
        params![
            job.id.to_string(),
            job.parent.map(|parent| parent.to_string()),
            job.kind,
            job.payload,
            job.idempotency_key,
            job.state.as_str(),
            job.attempts,
            job.max_attempts,
            0_i64,
            job.next_run_at_ms,
            job.error_code,
            job.created_at_ms,
            job.updated_at_ms,
        ],
    )?;
    Ok(Enqueued { job, created: true })
}

/// The query for the best job of one kind a runner may take, by the time it is due and then
/// by age. `?1` is the kind; with `due`, `?2` is the time. The excluded jobs follow, then the
/// excluded idempotency keys.
fn runnable_of_kind(columns: &str, due: bool, excluded: usize, keys: usize) -> String {
    let first = if due { 3 } else { 2 };
    let jobs = placeholders(first, excluded);
    let keys = placeholders(first + excluded, keys);
    let due = if due { "AND next_run_at_ms <= ?2" } else { "" };
    format!(
        "SELECT {columns} FROM jobs WHERE state = 'queued' AND kind = ?1 {due} \
         AND id NOT IN ({jobs}) \
         AND (idempotency_key IS NULL OR idempotency_key NOT IN ({keys})) \
         ORDER BY next_run_at_ms, created_at_ms, id LIMIT 1"
    )
}

fn runnable_parameters(
    kind: &str,
    now: Option<i64>,
    exclude: &[JobId],
    keys: &[&str],
) -> Vec<Value> {
    let mut parameters = vec![Value::Text(kind.to_owned())];
    parameters.extend(now.map(Value::Integer));
    parameters.extend(exclude.iter().map(|id| Value::Text(id.to_string())));
    parameters.extend(keys.iter().map(|key| Value::Text((*key).to_owned())));
    parameters
}

/// Takes the job of one of `kinds` that has been due longest, other than those in
/// `exclude` and those whose idempotency key is in `keys`, sets it running and raises its
/// attempts and lease. Each kind is looked up on its own, so jobs of other kinds cost
/// nothing.
pub(crate) fn claim(
    transaction: &Transaction<'_>,
    kinds: &[&str],
    exclude: &[JobId],
    keys: &[&str],
) -> Result<Option<Job>> {
    let now = db::now_ms();
    let mut best = best_due(transaction, kinds, exclude, keys, now)?;
    if best.is_none() && follow_clock_back(transaction, now)? {
        best = best_due(transaction, kinds, exclude, keys, now)?;
    }
    let Some(id) = best else {
        return Ok(None);
    };
    Ok(Some(transaction.query_row(
        &format!(
            "UPDATE jobs SET state = 'running', attempts = min(attempts + 1, max_attempts), \
             lease = (lease + 1) % 9007199254740992, updated_at_ms = ?2 WHERE id = ?1 \
             RETURNING {COLUMNS}"
        ),
        params![id, now],
        job_from_row,
    )?))
}

/// The identifier of the job a claim at `now` takes.
fn best_due(
    transaction: &Transaction<'_>,
    kinds: &[&str],
    exclude: &[JobId],
    keys: &[&str],
    now: i64,
) -> Result<Option<String>> {
    let mut candidates = transaction.prepare_cached(&runnable_of_kind(
        "next_run_at_ms, created_at_ms, id",
        true,
        exclude.len(),
        keys.len(),
    ))?;
    let mut best: Option<(i64, i64, String)> = None;
    for kind in kinds {
        let candidate = candidates
            .query_row(
                params_from_iter(runnable_parameters(kind, Some(now), exclude, keys)),
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if let Some(candidate) = candidate
            && best.as_ref().is_none_or(|best| candidate < *best)
        {
            best = Some(candidate);
        }
    }
    Ok(best.map(|(_, _, id)| id))
}

/// Waiting jobs changed later than `now` were scheduled under a clock that has since gone
/// back. Their times move back by as much, so each waits only what it asked for. Returns
/// whether any job moved.
fn follow_clock_back(transaction: &Transaction<'_>, now: i64) -> Result<bool> {
    let moved = transaction.execute(
        "UPDATE jobs SET next_run_at_ms = max(next_run_at_ms - (updated_at_ms - ?1), 0), \
         updated_at_ms = ?1 WHERE state IN ('queued', 'paused') AND updated_at_ms > ?1",
        [now],
    )?;
    Ok(moved > 0)
}

/// Stamps a job with the time `?2` and moves its due time back by as much as the clock went
/// back since its last change, as `follow_clock_back` does, so the stamp does not hide that.
const RESTAMP: &str = "next_run_at_ms = max(next_run_at_ms - max(updated_at_ms - ?2, 0), 0), \
                       updated_at_ms = ?2";

/// How long until the next job a runner may take is due; zero when one is due now.
pub(crate) fn next_due(
    connection: &Connection,
    kinds: &[&str],
    exclude: &[JobId],
    keys: &[&str],
) -> Result<Option<Duration>> {
    let mut next = connection.prepare_cached(&runnable_of_kind(
        "next_run_at_ms",
        false,
        exclude.len(),
        keys.len(),
    ))?;
    let mut earliest: Option<i64> = None;
    for kind in kinds {
        let at: Option<i64> = next
            .query_row(
                params_from_iter(runnable_parameters(kind, None, exclude, keys)),
                |row| row.get(0),
            )
            .optional()?;
        if let Some(at) = at {
            earliest = Some(earliest.map_or(at, |earliest| earliest.min(at)));
        }
    }
    let now = db::now_ms();
    Ok(
        earliest
            .map(|at| Duration::from_millis(u64::try_from(at.saturating_sub(now)).unwrap_or(0))),
    )
}

/// Records the outcome of the run with `lease`. Returns `false` when the job is no longer
/// in that run: it was cancelled, paused or claimed again since.
pub(crate) fn finish(
    transaction: &Transaction<'_>,
    id: JobId,
    lease: u64,
    outcome: &JobOutcome,
) -> Result<bool> {
    outcome.validate()?;
    // A lease beyond the range of the column was never handed out.
    let Ok(lease) = i64::try_from(lease) else {
        return Ok(false);
    };
    let now = db::now_ms();
    let key = id.to_string();
    let run: Option<(u32, u32)> = transaction
        .query_row(
            "SELECT attempts, max_attempts FROM jobs \
             WHERE id = ?1 AND lease = ?2 AND state = 'running'",
            params![key, lease],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((attempts, max_attempts)) = run else {
        return Ok(false);
    };
    match outcome {
        JobOutcome::Done => transaction.execute(
            "UPDATE jobs SET state = 'done', error_code = NULL, updated_at_ms = ?2 \
             WHERE id = ?1",
            params![key, now],
        )?,
        JobOutcome::Retry { after, code } if attempts < max_attempts => {
            let delay = after
                .unwrap_or_else(|| {
                    jittered_backoff(RETRY_BASE, RETRY_MAX, attempts.saturating_sub(1))
                })
                .min(MAX_JOB_DELAY);
            transaction.execute(
                "UPDATE jobs SET state = 'queued', next_run_at_ms = ?2, error_code = ?3, \
                 updated_at_ms = ?4 WHERE id = ?1",
                params![key, now.saturating_add(millis(delay)), code, now],
            )?
        }
        JobOutcome::Retry { code, .. } | JobOutcome::Failed { code } => transaction.execute(
            "UPDATE jobs SET state = 'failed', error_code = ?2, updated_at_ms = ?3 \
             WHERE id = ?1",
            params![key, code, now],
        )?,
    };
    Ok(true)
}

/// Puts the run with `lease` back in the queue without counting it, for a run stopped
/// because the runner shut down.
pub(crate) fn release(transaction: &Transaction<'_>, id: JobId, lease: u64) -> Result<bool> {
    let Ok(lease) = i64::try_from(lease) else {
        return Ok(false);
    };
    let changed = transaction.execute(
        "UPDATE jobs SET state = 'queued', attempts = max(attempts - 1, 0), \
         next_run_at_ms = ?3, updated_at_ms = ?3 \
         WHERE id = ?1 AND lease = ?2 AND state = 'running'",
        params![id.to_string(), lease, db::now_ms()],
    )?;
    Ok(changed == 1)
}

fn ensure_job(connection: &Connection, id: JobId) -> Result<()> {
    let found: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM jobs WHERE id = ?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    found.map(|_| ()).ok_or(StorageError::NotFound("job"))
}

fn running_in_subtree(connection: &Connection, id: JobId) -> Result<Vec<JobId>> {
    let mut statement = connection.prepare(&format!(
        "{SUBTREE} SELECT id FROM jobs WHERE id IN (SELECT id FROM tree) \
         AND state = 'running' ORDER BY id"
    ))?;
    let running = statement
        .query_map([id.to_string()], |row| parse_column(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(running)
}

/// Cancels the job and its active descendants. Returns the ones that were running, whose
/// runs have to be stopped.
pub(crate) fn cancel(transaction: &Transaction<'_>, id: JobId) -> Result<Vec<JobId>> {
    ensure_job(transaction, id)?;
    let running = running_in_subtree(transaction, id)?;
    transaction.execute(
        &format!(
            "{SUBTREE} UPDATE jobs SET state = 'cancelled', updated_at_ms = ?2 \
             WHERE id IN (SELECT id FROM tree) AND state IN ('queued', 'running', 'paused')"
        ),
        params![id.to_string(), db::now_ms()],
    )?;
    Ok(running)
}

/// Pauses the job and its queued and running descendants. A run cut short by the pause is
/// not counted. Returns the jobs that were running.
pub(crate) fn pause(transaction: &Transaction<'_>, id: JobId) -> Result<Vec<JobId>> {
    ensure_job(transaction, id)?;
    let running = running_in_subtree(transaction, id)?;
    transaction.execute(
        &format!(
            "{SUBTREE} UPDATE jobs SET state = 'paused', \
             attempts = CASE WHEN state = 'running' THEN max(attempts - 1, 0) ELSE attempts END, \
             {RESTAMP} WHERE id IN (SELECT id FROM tree) AND state IN ('queued', 'running')"
        ),
        params![id.to_string(), db::now_ms()],
    )?;
    Ok(running)
}

/// Queues the paused jobs among the job and its descendants again. Below a paused or
/// cancelled job nothing is resumed: a job runs again with its parent. Returns how many.
pub(crate) fn resume(transaction: &Transaction<'_>, id: JobId) -> Result<usize> {
    ensure_job(transaction, id)?;
    let (cancelled_above, paused_above) = stopped_ancestors(transaction, id)?;
    if cancelled_above || paused_above {
        return Ok(0);
    }
    Ok(transaction.execute(
        &format!(
            "{SUBTREE} UPDATE jobs SET state = 'queued', {RESTAMP} \
             WHERE id IN (SELECT id FROM tree) AND state = 'paused'"
        ),
        params![id.to_string(), db::now_ms()],
    )?)
}

/// Queues the failed jobs among the job and its descendants again with fresh attempts.
/// Nothing below a cancelled job runs again, and a job below a paused one comes back
/// paused. Of failed jobs that share a parent and an idempotency key only the newest comes
/// back, and none while an active job of that parent holds the key. Returns how many
/// jobs came back.
pub(crate) fn retry(transaction: &Transaction<'_>, id: JobId) -> Result<usize> {
    ensure_job(transaction, id)?;
    let (cancelled_above, paused_above) = stopped_ancestors(transaction, id)?;
    if cancelled_above {
        return Ok(0);
    }
    let rows: Vec<(String, Option<String>, String, Option<String>)> = transaction
        .prepare(&format!(
            "{SUBTREE} SELECT id, parent_id, state, idempotency_key FROM jobs \
             WHERE id IN (SELECT id FROM tree) ORDER BY created_at_ms, id"
        ))?
        .query_map([id.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let nodes: Vec<TreeNode> = rows
        .into_iter()
        .enumerate()
        .map(|(age, (id, parent, state, key))| TreeNode {
            age,
            id,
            parent,
            state,
            key,
        })
        .collect();
    let mut children: HashMap<&str, Vec<&TreeNode>> = HashMap::new();
    for node in &nodes {
        if let Some(parent) = &node.parent {
            children.entry(parent.as_str()).or_default().push(node);
        }
    }
    // Walked from the job down; the visited set ends a cycle planted in the database.
    let root = id.to_string();
    let mut visited = HashSet::new();
    let mut pending: Vec<(&TreeNode, bool)> = nodes
        .iter()
        .filter(|node| node.id == root)
        .map(|node| (node, paused_above))
        .collect();
    let mut chosen: Vec<(&TreeNode, bool)> = Vec::new();
    let mut newest_per_key: HashMap<(Option<&str>, &str), usize> = HashMap::new();
    while let Some((node, paused)) = pending.pop() {
        if !visited.insert(node.id.as_str()) {
            continue;
        }
        if node.state == JobState::Failed.as_str() {
            match &node.key {
                None => chosen.push((node, paused)),
                Some(key) => {
                    let group = (node.parent.as_deref(), key.as_str());
                    match newest_per_key.get(&group) {
                        Some(&index) => {
                            if node.age > chosen[index].0.age {
                                chosen[index] = (node, paused);
                            }
                        }
                        None => {
                            newest_per_key.insert(group, chosen.len());
                            chosen.push((node, paused));
                        }
                    }
                }
            }
        }
        if node.state == JobState::Cancelled.as_str() {
            continue;
        }
        let paused = paused || node.state == JobState::Paused.as_str();
        for child in children.get(node.id.as_str()).into_iter().flatten() {
            pending.push((child, paused));
        }
    }
    let now = db::now_ms();
    let mut held = transaction.prepare(
        "SELECT 1 FROM jobs WHERE idempotency_key = ?1 AND parent_id IS ?2 \
         AND state IN ('queued', 'running', 'paused')",
    )?;
    let mut requeue = transaction.prepare(
        "UPDATE jobs SET state = ?2, attempts = 0, error_code = NULL, next_run_at_ms = ?3, \
         updated_at_ms = ?3 WHERE id = ?1 AND state = 'failed'",
    )?;
    let mut retried = 0;
    for (node, paused) in chosen {
        if let Some(key) = &node.key
            && held
                .query_row(params![key, node.parent], |_| Ok(()))
                .optional()?
                .is_some()
        {
            continue;
        }
        let state = if paused {
            JobState::Paused
        } else {
            JobState::Queued
        };
        retried += requeue.execute(params![node.id, state.as_str(), now])?;
    }
    Ok(retried)
}

/// How many jobs are above `id`, counted up to one past the depth limit.
fn ancestors(connection: &Connection, id: JobId) -> Result<usize> {
    let mut parent_of = connection.prepare_cached("SELECT parent_id FROM jobs WHERE id = ?1")?;
    let mut current = id.to_string();
    let mut count = 0;
    while count <= MAX_JOB_DEPTH {
        let parent: Option<String> = parent_of
            .query_row([&current], |row| row.get(0))
            .optional()?
            .flatten();
        let Some(parent) = parent else {
            break;
        };
        count += 1;
        current = parent;
    }
    Ok(count)
}

struct TreeNode {
    /// The place of the job in the order the tree was created.
    age: usize,
    id: String,
    parent: Option<String>,
    state: String,
    key: Option<String>,
}

/// Whether a job above `id` is cancelled, and whether one is paused.
fn stopped_ancestors(connection: &Connection, id: JobId) -> Result<(bool, bool)> {
    let mut statement = connection.prepare_cached("SELECT parent_id FROM jobs WHERE id = ?1")?;
    let mut state_of = connection.prepare_cached("SELECT state FROM jobs WHERE id = ?1")?;
    let mut seen = HashSet::new();
    let (mut cancelled, mut paused) = (false, false);
    let mut current = id.to_string();
    loop {
        let parent: Option<String> = statement
            .query_row([&current], |row| row.get(0))
            .optional()?
            .flatten();
        let Some(parent) = parent else {
            return Ok((cancelled, paused));
        };
        if !seen.insert(parent.clone()) {
            return Ok((cancelled, paused));
        }
        let state: Option<String> = state_of.query_row([&parent], |row| row.get(0)).optional()?;
        cancelled |= state.as_deref() == Some(JobState::Cancelled.as_str());
        paused |= state.as_deref() == Some(JobState::Paused.as_str());
        current = parent;
    }
}

/// Returns the jobs left running by a process that ended without stopping them to the
/// queue. Their interrupted run stays counted, so a job that keeps ending the process runs
/// out of attempts and fails.
pub(crate) fn recover(transaction: &Transaction<'_>) -> Result<RecoveredJobs> {
    let now = db::now_ms();
    let failed = transaction.execute(
        "UPDATE jobs SET state = 'failed', error_code = ?1, updated_at_ms = ?2 \
         WHERE state = 'running' AND attempts >= max_attempts",
        params![JOB_CODE_INTERRUPTED, now],
    )?;
    let interrupted: Vec<String> = transaction
        .prepare(
            "SELECT id FROM jobs WHERE state = 'running' ORDER BY next_run_at_ms, created_at_ms, id",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut requeue = transaction.prepare(
        "UPDATE jobs SET state = 'queued', next_run_at_ms = ?2, updated_at_ms = ?3 WHERE id = ?1",
    )?;
    let mut at = now;
    for id in &interrupted {
        at = at.saturating_add(millis(RESUME_SPACING));
        requeue.execute(params![id, at, now])?;
    }
    Ok(RecoveredJobs {
        requeued: interrupted.len(),
        failed,
    })
}

/// Removes jobs without a parent that finished before `before_ms`, together with their
/// descendants, unless one of them is still active or changed since.
pub(crate) fn prune(transaction: &Transaction<'_>, before_ms: i64) -> Result<usize> {
    Ok(transaction.execute(
        "WITH RECURSIVE kept(id, parent_id) AS ( \
             SELECT id, parent_id FROM jobs \
             WHERE state IN ('queued', 'running', 'paused') OR updated_at_ms >= ?1 \
             UNION SELECT jobs.id, jobs.parent_id FROM jobs JOIN kept ON jobs.id = kept.parent_id) \
         DELETE FROM jobs WHERE parent_id IS NULL AND id NOT IN (SELECT id FROM kept)",
        [before_ms],
    )?)
}

pub(crate) fn get(connection: &Connection, id: JobId) -> Result<Option<Job>> {
    Ok(connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM jobs WHERE id = ?1"),
            [id.to_string()],
            job_from_row,
        )
        .optional()?)
}

/// Jobs without a parent, newest first, or the children of `parent` in the order they were
/// added.
pub(crate) fn list(
    connection: &Connection,
    parent: Option<JobId>,
    limit: u32,
    offset: u32,
) -> Result<Vec<Job>> {
    let jobs = match parent {
        None => connection
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM jobs WHERE parent_id IS NULL \
                 ORDER BY created_at_ms DESC, id DESC LIMIT ?1 OFFSET ?2"
            ))?
            .query_map(params![limit, offset], job_from_row)?
            .collect::<rusqlite::Result<_>>()?,
        Some(parent) => connection
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM jobs WHERE parent_id = ?1 \
                 ORDER BY created_at_ms, id LIMIT ?2 OFFSET ?3"
            ))?
            .query_map(params![parent.to_string(), limit, offset], job_from_row)?
            .collect::<rusqlite::Result<_>>()?,
    };
    Ok(jobs)
}

/// The states of the children of `parent`.
pub(crate) fn child_counts(connection: &Connection, parent: JobId) -> Result<JobCounts> {
    ensure_job(connection, parent)?;
    let mut statement = connection
        .prepare_cached("SELECT state, count(*) FROM jobs WHERE parent_id = ?1 GROUP BY state")?;
    let mut counts = JobCounts::default();
    let rows = statement.query_map([parent.to_string()], |row| {
        let state: String = row.get(0)?;
        let state = state
            .parse::<JobState>()
            .map_err(|error| conversion_error(0, error))?;
        Ok((state, row.get::<_, u32>(1)?))
    })?;
    for row in rows {
        let (state, count) = row?;
        counts.add(state, count);
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runner_reads_each_kind_in_index_order_without_sorting() {
        let connection = Connection::open_in_memory().unwrap();
        for sql in db::MIGRATIONS {
            connection.execute_batch(sql).unwrap();
        }
        let exclude = [JobId::generate(), JobId::generate()];
        let keys = ["source:1", "source:2"];
        for (columns, now) in [
            ("next_run_at_ms, created_at_ms, id", Some(0)),
            ("next_run_at_ms", None),
        ] {
            let sql = format!(
                "EXPLAIN QUERY PLAN {}",
                runnable_of_kind(columns, now.is_some(), exclude.len(), keys.len())
            );
            let plan: Vec<String> = connection
                .prepare(&sql)
                .unwrap()
                .query_map(
                    params_from_iter(runnable_parameters("test", now, &exclude, &keys)),
                    |row| row.get(3),
                )
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            let plan = plan.join("\n");
            assert!(plan.contains("INDEX jobs_due (kind=?"), "{plan}");
            assert!(!plan.contains("TEMP B-TREE"), "{plan}");
        }
    }
}
