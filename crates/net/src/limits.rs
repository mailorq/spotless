// SPDX-License-Identifier: GPL-3.0-or-later
use std::hash::{BuildHasher, RandomState};
use std::num::NonZeroU32;
use std::time::{Duration, SystemTime};

use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use reqwest::header::{HeaderMap, RETRY_AFTER};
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
        }
    }
}

/// Exponential backoff with full jitter: a random delay up to `base * 2^attempt`, at most
/// `max_delay`, so clients that failed together do not come back together.
pub(crate) fn backoff(policy: &RetryPolicy, attempt: u32) -> Duration {
    let ceiling = policy
        .base_delay
        .saturating_mul(2u32.saturating_pow(attempt))
        .min(policy.max_delay);
    ceiling.mul_f64(random_fraction())
}

/// A fraction in [0, 1). Each `RandomState` is keyed anew, which is enough for jitter.
fn random_fraction() -> f64 {
    let bits = RandomState::new().hash_one(0u8) >> 11;
    bits as f64 / (1u64 << 53) as f64
}

/// The wait a `Retry-After` header asks for, in seconds or as an HTTP date.
pub(crate) fn retry_after(headers: &HeaderMap, now: SystemTime) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let at = httpdate::parse_http_date(value).ok()?;
    Some(at.duration_since(now).unwrap_or(Duration::ZERO))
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
    fn backoff_grows_up_to_its_limit_and_varies() {
        let policy = RetryPolicy {
            attempts: 10,
            base_delay: Duration::from_millis(100),
            max_delay: Duration::from_secs(2),
            max_wait: Duration::ZERO,
        };
        for attempt in 0..10 {
            let ceiling = (Duration::from_millis(100) * 2u32.pow(attempt)).min(policy.max_delay);
            for _ in 0..50 {
                assert!(backoff(&policy, attempt) <= ceiling);
            }
        }
        let delays: std::collections::HashSet<Duration> =
            (0..50).map(|_| backoff(&policy, 5)).collect();
        assert!(delays.len() > 10, "the delays do not vary");
        assert!(backoff(&policy, u32::MAX) <= policy.max_delay);
    }
}
