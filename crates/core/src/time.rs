//! Points in time used across the domain.

use std::time::Duration;

/// A point in time, as milliseconds since the Unix epoch (UTC).
///
/// The core never reads the system clock itself; it gets "now" from the
/// [`Clock`](crate::ports::Clock) port so tests are deterministic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    /// Creates a timestamp from milliseconds since the Unix epoch.
    #[must_use]
    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub const fn as_millis(self) -> i64 {
        self.0
    }

    /// This timestamp moved forward by `duration`, saturating on overflow.
    #[must_use]
    pub fn plus(self, duration: Duration) -> Self {
        let millis = i64::try_from(duration.as_millis()).unwrap_or(i64::MAX);
        Self(self.0.saturating_add(millis))
    }

    /// The time from `earlier` to this timestamp; zero if `earlier` is
    /// not earlier (a clock that went back).
    #[must_use]
    pub fn duration_since(self, earlier: Self) -> Duration {
        let millis = self.0.saturating_sub(earlier.0);
        Duration::from_millis(u64::try_from(millis).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_since_is_never_negative() {
        let earlier = Timestamp::from_millis(1_000);
        let later = Timestamp::from_millis(4_000);
        assert_eq!(later.duration_since(earlier), Duration::from_secs(3));
        assert_eq!(earlier.duration_since(later), Duration::ZERO);
    }

    #[test]
    fn plus_adds_milliseconds() {
        let start = Timestamp::from_millis(1_000);
        assert_eq!(start.plus(Duration::from_secs(2)).as_millis(), 3_000);
    }

    #[test]
    fn plus_saturates_instead_of_overflowing() {
        let end = Timestamp::from_millis(i64::MAX - 1).plus(Duration::from_secs(10));
        assert_eq!(end.as_millis(), i64::MAX);
    }
}
