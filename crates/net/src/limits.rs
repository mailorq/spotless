// SPDX-License-Identifier: GPL-3.0-or-later
use std::num::NonZeroU32;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use reqwest::header::{HeaderMap, RETRY_AFTER};
use spotless_core::jittered_backoff;
use tokio::sync::Semaphore;

/// How hard one host is asked. A semaphore bounds how many requests run at once and a token
/// bucket how many start in a minute: the first alone lets a fast host be asked without pause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostLimits {
    pub concurrent: usize,
    pub per_minute: NonZeroU32,
}

impl Default for HostLimits {
    /// One request at a time, one a second: what MusicBrainz asks of every client.
    fn default() -> Self {
        Self {
            concurrent: 1,
            per_minute: NonZeroU32::new(60).unwrap_or(NonZeroU32::MIN),
        }
    }
}

/// When a failed request is tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Tries of one request, the first included.
    pub attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
    /// The longest `Retry-After` waited for; a longer one ends the request as rate limited,
    /// so the caller can try much later instead of holding a request open.
    pub max_wait: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 4,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(30),
            max_wait: Duration::from_secs(60),
        }
    }
}

pub(crate) struct Gate {
    pub(crate) slots: Semaphore,
    pub(crate) rate: DefaultDirectRateLimiter,
    /// No request to the host starts before this moment. Set when the host answered 429
    /// or 503, so the wait it asked for holds for every request to it, not only the one
    /// that was told.
    paused_until: Mutex<Option<Instant>>,
}

impl Gate {
    pub(crate) fn new(limits: HostLimits) -> Self {
        // Spread evenly over the minute with no burst, so a restart cannot fire a whole
        // minute's worth at once.
        let period = Duration::from_secs(60) / limits.per_minute.get();
        let quota = Quota::with_period(period)
            .unwrap_or_else(|| Quota::per_second(NonZeroU32::MIN))
            .allow_burst(NonZeroU32::MIN);
        Self {
            slots: Semaphore::new(limits.concurrent.max(1)),
            rate: RateLimiter::direct(quota),
            paused_until: Mutex::new(None),
        }
    }

    /// Holds requests to the host for `wait` from now; a longer pause already set stays.
    pub(crate) fn pause(&self, wait: Duration) {
        let Some(until) = Instant::now().checked_add(wait) else {
            return;
        };
        let mut paused = self
            .paused_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if paused.is_none_or(|current| current < until) {
            *paused = Some(until);
        }
    }

    /// How long requests to the host are still held.
    pub(crate) fn pause_left(&self) -> Option<Duration> {
        let paused = *self
            .paused_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        paused
            .and_then(|until| until.checked_duration_since(Instant::now()))
            .filter(|left| !left.is_zero())
    }
}

/// Exponential backoff with full jitter, within the bounds of `policy`.
pub(crate) fn backoff(policy: &RetryPolicy, attempt: u32) -> Duration {
    jittered_backoff(policy.base_delay, policy.max_delay, attempt)
}

/// The longest wait read from `Retry-After`. A longer one is taken as this, so callers can
/// add it to a clock reading without overflow.
pub(crate) const LONGEST_RETRY_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// The wait a `Retry-After` header asks for, in seconds or as an HTTP date. A malformed
/// value is ignored, as if the header were absent.
pub(crate) fn retry_after(headers: &HeaderMap, now: SystemTime) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    let wait = if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        // A number of seconds beyond `u64` is still valid and asks for a very long wait.
        Duration::from_secs(value.parse().unwrap_or(u64::MAX))
    } else {
        let at = httpdate::parse_http_date(value).ok()?;
        at.duration_since(now).unwrap_or(Duration::ZERO)
    };
    Some(wait.min(LONGEST_RETRY_AFTER))
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    fn headers(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn retry_after_is_read_in_seconds_and_as_a_date() {
        let now = httpdate::parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT").unwrap();
        assert_eq!(
            retry_after(&headers("120"), now),
            Some(Duration::from_secs(120))
        );
        assert_eq!(
            retry_after(&headers("Sun, 06 Nov 1994 08:51:37 GMT"), now),
            Some(Duration::from_secs(120))
        );
        assert_eq!(
            retry_after(&headers("Sun, 06 Nov 1994 08:00:00 GMT"), now),
            Some(Duration::ZERO)
        );
        assert_eq!(retry_after(&headers("soon"), now), None);
        assert_eq!(retry_after(&HeaderMap::new(), now), None);
    }

    #[test]
    fn a_retry_after_beyond_any_clock_is_a_long_wait_and_a_malformed_one_none() {
        let now = SystemTime::UNIX_EPOCH;
        for long in ["99999999999999999999", "18446744073709551615", "86401"] {
            assert_eq!(
                retry_after(&headers(long), now),
                Some(LONGEST_RETRY_AFTER),
                "{long}"
            );
        }
        assert_eq!(
            retry_after(&headers("Fri, 31 Dec 9999 23:59:59 GMT"), now),
            Some(LONGEST_RETRY_AFTER)
        );
        for malformed in ["1.5", "-1", "120, 60", "+5", ""] {
            assert_eq!(retry_after(&headers(malformed), now), None, "{malformed}");
        }
    }
}
