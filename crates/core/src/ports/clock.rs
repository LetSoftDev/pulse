//! The source of "now".

use std::time::{SystemTime, UNIX_EPOCH};

use crate::Timestamp;

/// Gives the current time. Inject [`SystemClock`] in production and
/// `testing::FixedClock` in tests.
pub trait Clock: Send + Sync {
    /// The current time.
    fn now(&self) -> Timestamp;
}

/// The operating system clock.
///
/// The one place the core reads the clock itself: an adapter kept here
/// until the runtime crate exists (see the crate README).
// TODO(M2): move to `pulse-runtime`.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        // A clock set before 1970 maps to 0: the core has no use for
        // negative "now" and must not fail on a misconfigured machine.
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
            });
        Timestamp::from_millis(millis)
    }
}
