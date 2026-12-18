//! The operating system clock.

use std::time::{SystemTime, UNIX_EPOCH};

use pulse_core::Timestamp;
use pulse_core::ports::Clock;

/// The operating system clock: the production [`Clock`]. The core never
/// reads the clock itself; services get this through the port.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_reads_the_os_clock() {
        let before = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let now = SystemClock.now().as_millis();
        let after = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        assert!(i128::from(now) >= before.as_millis() as i128, "{now}");
        assert!(i128::from(now) <= after.as_millis() as i128, "{now}");
    }
}
