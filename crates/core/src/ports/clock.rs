//! The source of "now".

use crate::Timestamp;

/// Gives the current time: `pulse_runtime::SystemClock` in production,
/// `testing::FixedClock` in tests. The core never reads the clock itself.
pub trait Clock: Send + Sync {
    /// The current time.
    fn now(&self) -> Timestamp;
}
