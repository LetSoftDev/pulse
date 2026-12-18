//! Retry delays: exponential with jitter (spec §4).

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

/// Exponential backoff with "equal jitter": the n-th delay is half of
/// `first · 2ⁿ⁻¹` (capped at `max`) plus a random-looking part of the other
/// half. The jitter comes from a hash of `seed` and n rather than an RNG,
/// so tests are deterministic while different accounts (seeds) still
/// spread out.
#[derive(Debug)]
pub(crate) struct Backoff {
    first: Duration,
    max: Duration,
    failures: u32,
    seed: u64,
}

impl Backoff {
    pub(crate) fn new(first: Duration, max: Duration, seed: impl Hash) -> Self {
        let mut hasher = DefaultHasher::new();
        seed.hash(&mut hasher);
        Self {
            first,
            max,
            failures: 0,
            seed: hasher.finish(),
        }
    }

    /// The delay after one more failure.
    pub(crate) fn next_delay(&mut self) -> Duration {
        self.failures = self.failures.saturating_add(1);
        let doublings = self.failures.saturating_sub(1).min(20);
        let full = self.first.saturating_mul(1 << doublings).min(self.max);
        let half = full / 2;
        let fraction = splitmix64(self.seed ^ u64::from(self.failures)) % 1_000;
        half + half.mul_f64(fraction as f64 / 1_000.0)
    }

    /// After a success: the next failure starts from `first` again.
    pub(crate) fn reset(&mut self) {
        self.failures = 0;
    }
}

/// A well-mixed 64-bit hash (SplitMix64's finaliser).
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_double_within_jitter_and_stop_at_the_cap() {
        let mut backoff = Backoff::new(Duration::from_secs(4), Duration::from_secs(60), "a");
        let delays: Vec<Duration> = (0..8).map(|_| backoff.next_delay()).collect();
        for (n, delay) in delays.iter().enumerate() {
            let full = Duration::from_secs(4 * (1 << n)).min(Duration::from_secs(60));
            assert!(*delay >= full / 2 && *delay <= full, "{n}: {delay:?}");
        }
        backoff.reset();
        assert!(backoff.next_delay() <= Duration::from_secs(4));
    }

    #[test]
    fn jitter_is_deterministic_per_seed_and_differs_between_seeds() {
        let run = |seed: &str| {
            let mut backoff = Backoff::new(Duration::from_secs(10), Duration::from_secs(600), seed);
            (0..5).map(|_| backoff.next_delay()).collect::<Vec<_>>()
        };
        assert_eq!(run("anna"), run("anna"));
        assert_ne!(run("anna"), run("ben"));
    }
}
