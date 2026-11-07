// SPDX-License-Identifier: GPL-3.0-or-later
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

/// Exponential backoff with full jitter: a random delay up to `base * 2^attempt`, at most
/// `max`, so clients that failed together do not come back together.
pub fn jittered_backoff(base: Duration, max: Duration, attempt: u32) -> Duration {
    let ceiling = base.saturating_mul(2u32.saturating_pow(attempt)).min(max);
    ceiling.mul_f64(random_fraction())
}

/// A fraction in [0, 1). Each `RandomState` is keyed anew, which is enough for jitter.
fn random_fraction() -> f64 {
    let bits = RandomState::new().hash_one(0u8) >> 11;
    bits as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn backoff_grows_up_to_its_limit_and_varies() {
        let base = Duration::from_millis(100);
        let max = Duration::from_secs(2);
        for attempt in 0..10 {
            let ceiling = (base * 2u32.pow(attempt)).min(max);
            for _ in 0..50 {
                assert!(jittered_backoff(base, max, attempt) <= ceiling);
            }
        }
        let delays: HashSet<Duration> = (0..50).map(|_| jittered_backoff(base, max, 5)).collect();
        assert!(delays.len() > 10, "the delays do not vary");
        assert!(jittered_backoff(base, max, u32::MAX) <= max);
    }
}
