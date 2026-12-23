//! Notices that the computer was asleep (spec §4). A connection that
//! waited in IDLE is dead after a sleep, but nothing says so until its next
//! command, up to 29 minutes later: mail would stay out in silence.

use std::time::Duration;

use pulse_core::ports::Clock;

/// How often the clock is looked at, and how far it may run ahead before
/// that counts as a sleep. A set clock or a starved process counts too: one
/// sync too many does no harm.
pub(crate) const TICK: Duration = Duration::from_secs(30);

/// Waits until the computer woke from a sleep: until much more time passed
/// than the wait took. Timers stand still during a sleep and `clock` does
/// not, so a wait that ends late by it was slept through.
pub(crate) async fn woken(clock: &dyn Clock) {
    loop {
        let before = clock.now();
        tokio::time::sleep(TICK).await;
        if clock.now().duration_since(before) > TICK * 2 {
            return;
        }
    }
}
