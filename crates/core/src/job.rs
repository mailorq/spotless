// SPDX-License-Identifier: GPL-3.0-or-later
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use crate::{DomainError, JobId};

pub const MAX_JOB_PAYLOAD_BYTES: usize = 64 * 1024;
pub const MAX_JOB_KEY_BYTES: usize = 512;
pub const MAX_JOB_ATTEMPTS: u32 = 100;
/// Levels of children below a job without a parent.
pub const MAX_JOB_DEPTH: usize = 8;
/// The longest a job can be put off, when it is enqueued or tried again.
pub const MAX_JOB_DELAY: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const MAX_JOB_CODE_BYTES: usize = 64;
const DEFAULT_JOB_ATTEMPTS: u32 = 5;

/// Recorded by the queue for a job whose run was cut short by the end of the process once
/// too often.
pub const JOB_CODE_INTERRUPTED: &str = "interrupted";
/// Recorded by the runner for a job whose task panicked.
pub const JOB_CODE_PANICKED: &str = "panicked";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JobState {
    Queued,
    Running,
    Paused,
    Failed,
    Done,
    Cancelled,
}

impl JobState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Failed => "failed",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }

    /// Whether work is still ahead of the job: it holds its idempotency key and can be
    /// paused or cancelled.
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Paused)
    }
}

impl fmt::Display for JobState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for JobState {
    type Err = DomainError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        [
            Self::Queued,
            Self::Running,
            Self::Paused,
            Self::Failed,
            Self::Done,
            Self::Cancelled,
        ]
        .into_iter()
        .find(|state| state.as_str() == value)
        .ok_or(DomainError::field("job state", "unknown"))
    }
}

/// A unit of background work that survives a restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: JobId,
    pub parent: Option<JobId>,
    pub kind: String,
    pub payload: String,
    pub idempotency_key: Option<String>,
    pub state: JobState,
    /// Runs started, the current one included. Trying a failed job again starts from zero.
    pub attempts: u32,
    pub max_attempts: u32,
    /// Raised by every claim. A result is recorded only for the lease the job was claimed
    /// with, so a run that outlived a cancellation cannot overwrite a later run.
    pub lease: u64,
    pub next_run_at_ms: i64,
    /// The code of the last failure, kept while the job waits to be tried again.
    pub error_code: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewJob {
    /// Names the task that runs the job.
    pub kind: String,
    /// Opaque to the queue; the task of the kind reads it.
    pub payload: String,
    /// While a job with the same key and the same parent is active, enqueueing returns it
    /// instead of a new job.
    pub idempotency_key: Option<String>,
    /// A child of an active job. Cancelling, pausing and resuming a job applies to its
    /// children too.
    pub parent: Option<JobId>,
    pub max_attempts: u32,
    /// How long after enqueueing the job becomes due.
    pub delay: Duration,
}

impl NewJob {
    pub fn new(kind: impl Into<String>, payload: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            payload: payload.into(),
            idempotency_key: None,
            parent: None,
            max_attempts: DEFAULT_JOB_ATTEMPTS,
            delay: Duration::ZERO,
        }
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        check_job_code("kind", &self.kind)?;
        if self.payload.len() > MAX_JOB_PAYLOAD_BYTES {
            return Err(DomainError::field("payload", "too long"));
        }
        if let Some(key) = &self.idempotency_key
            && (key.is_empty() || key.len() > MAX_JOB_KEY_BYTES)
        {
            return Err(DomainError::field("idempotency key", "empty or too long"));
        }
        if !(1..=MAX_JOB_ATTEMPTS).contains(&self.max_attempts) {
            return Err(DomainError::field("max attempts", "out of range"));
        }
        if self.delay > MAX_JOB_DELAY {
            return Err(DomainError::field("delay", "too long"));
        }
        Ok(())
    }
}

/// How many jobs are in each state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobCounts {
    pub queued: u32,
    pub running: u32,
    pub paused: u32,
    pub failed: u32,
    pub done: u32,
    pub cancelled: u32,
}

impl JobCounts {
    pub fn add(&mut self, state: JobState, count: u32) {
        let slot = match state {
            JobState::Queued => &mut self.queued,
            JobState::Running => &mut self.running,
            JobState::Paused => &mut self.paused,
            JobState::Failed => &mut self.failed,
            JobState::Done => &mut self.done,
            JobState::Cancelled => &mut self.cancelled,
        };
        *slot = slot.saturating_add(count);
    }
}

/// What a run of a job came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobOutcome {
    Done,
    /// Try again after `after`, or after a growing random delay when it is `None`. A job
    /// that has used all its attempts fails with `code` instead.
    Retry {
        after: Option<Duration>,
        code: String,
    },
    Failed {
        code: String,
    },
}

impl JobOutcome {
    pub fn validate(&self) -> Result<(), DomainError> {
        match self {
            Self::Done => Ok(()),
            Self::Retry { code, .. } | Self::Failed { code } => check_job_code("code", code),
        }
    }
}

/// Kinds and error codes are short machine names: lowercase ASCII letters, digits and
/// `_ . : -`, so they can be shown, logged and matched without escaping.
pub fn check_job_code(field: &'static str, value: &str) -> Result<(), DomainError> {
    let valid = !value.is_empty()
        && value.len() <= MAX_JOB_CODE_BYTES
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_.:-".contains(&byte)
        });
    if valid {
        Ok(())
    } else {
        Err(DomainError::field(field, "not a short lowercase name"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_round_trip_and_only_unfinished_ones_are_active() {
        for state in [
            JobState::Queued,
            JobState::Running,
            JobState::Paused,
            JobState::Failed,
            JobState::Done,
            JobState::Cancelled,
        ] {
            assert_eq!(state.as_str().parse::<JobState>(), Ok(state));
            assert_eq!(
                state.is_active(),
                matches!(
                    state,
                    JobState::Queued | JobState::Running | JobState::Paused
                )
            );
        }
        assert!("Queued".parse::<JobState>().is_err());
    }

    #[test]
    fn new_jobs_are_validated() {
        assert_eq!(NewJob::new("import.track", "{}").validate(), Ok(()));
        let invalid = [
            NewJob::new("", "{}"),
            NewJob::new("Import", "{}"),
            NewJob::new("import track", "{}"),
            NewJob::new("x".repeat(65), "{}"),
            NewJob::new("a", "x".repeat(MAX_JOB_PAYLOAD_BYTES + 1)),
            NewJob {
                idempotency_key: Some(String::new()),
                ..NewJob::new("a", "")
            },
            NewJob {
                idempotency_key: Some("k".repeat(MAX_JOB_KEY_BYTES + 1)),
                ..NewJob::new("a", "")
            },
            NewJob {
                max_attempts: 0,
                ..NewJob::new("a", "")
            },
            NewJob {
                max_attempts: MAX_JOB_ATTEMPTS + 1,
                ..NewJob::new("a", "")
            },
            NewJob {
                delay: MAX_JOB_DELAY + Duration::from_millis(1),
                ..NewJob::new("a", "")
            },
        ];
        for job in invalid {
            assert!(job.validate().is_err(), "{job:?}");
        }
        let largest = NewJob {
            idempotency_key: Some("k".repeat(MAX_JOB_KEY_BYTES)),
            max_attempts: MAX_JOB_ATTEMPTS,
            delay: MAX_JOB_DELAY,
            ..NewJob::new("a-z_0.9:x", "x".repeat(MAX_JOB_PAYLOAD_BYTES))
        };
        assert_eq!(largest.validate(), Ok(()));
    }

    #[test]
    fn outcome_codes_are_short_names() {
        let retry = |code: &str| JobOutcome::Retry {
            after: None,
            code: code.to_owned(),
        };
        assert_eq!(retry("rate_limited").validate(), Ok(()));
        assert!(retry("Rate limited").validate().is_err());
        assert!(
            JobOutcome::Failed {
                code: "\u{202e}x".to_owned()
            }
            .validate()
            .is_err()
        );
        assert_eq!(JobOutcome::Done.validate(), Ok(()));
        assert_eq!(check_job_code("code", JOB_CODE_INTERRUPTED), Ok(()));
        assert_eq!(check_job_code("code", JOB_CODE_PANICKED), Ok(()));
    }
}
