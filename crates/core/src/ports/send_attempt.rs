//! One submission of a message, as the transport and whoever watches it
//! share it: how far it got, and whether it may still be stopped (ADR
//! 0004, "stopping a send").

use tokio::sync::watch;

/// How far an attempt is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The server cannot have the message yet.
    Open,
    /// Stopped: the message must not be completed.
    Stopped,
    /// The end of the message is being sent: too late to stop.
    Committed,
}

#[derive(Clone, Copy, Debug)]
struct State {
    sent: u64,
    phase: Phase,
}

/// One submission in flight.
///
/// Stopping and completing exclude each other: either [`Self::stop`]
/// returns `true` and the transport never sends the end of the message, or
/// [`Self::commit`] returns `true` and the message may be delivered.
#[derive(Debug)]
pub struct SendAttempt {
    total: u64,
    state: watch::Sender<State>,
}

impl SendAttempt {
    /// An attempt at sending `total` bytes.
    #[must_use]
    pub fn new(total: u64) -> Self {
        Self {
            total,
            state: watch::Sender::new(State {
                sent: 0,
                phase: Phase::Open,
            }),
        }
    }

    /// For the transport: `sent` bytes of the message are on their way.
    /// The whole is reported by [`Self::commit`] only, so an attempt that
    /// reads as complete can no longer be stopped.
    pub fn advance(&self, sent: u64) {
        let sent = sent.min(self.total.saturating_sub(1));
        self.state.send_if_modified(|state| {
            let moved = state.phase == Phase::Open && sent > state.sent;
            if moved {
                state.sent = sent;
            }
            moved
        });
    }

    /// For the transport, right before the first byte that could make the
    /// server accept the message. `false`: the attempt was stopped, that
    /// byte must not be sent.
    #[must_use]
    pub fn commit(&self) -> bool {
        self.leave_open(State {
            sent: self.total,
            phase: Phase::Committed,
        }) == Phase::Committed
    }

    /// Stops the attempt. `false`: too late, the server may have the
    /// message.
    pub fn stop(&self) -> bool {
        let sent = self.state.borrow().sent;
        self.leave_open(State {
            sent,
            phase: Phase::Stopped,
        }) == Phase::Stopped
    }

    /// Whether [`Self::stop`] came in time.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.state.borrow().phase == Phase::Stopped
    }

    /// Waits until the attempt is stopped; for ever if it never is.
    pub async fn stopped(&self) {
        let mut state = self.state.subscribe();
        // `self` holds the sender, so the wait cannot end with an error.
        let _ = state.wait_for(|state| state.phase == Phase::Stopped).await;
    }

    /// Waits until more than `seen` bytes are sent and returns the new
    /// count.
    pub async fn moved_past(&self, seen: u64) -> u64 {
        let mut state = self.state.subscribe();
        let moved = state.wait_for(|state| state.sent > seen).await;
        moved.map_or(seen, |state| state.sent)
    }

    /// The size given to [`Self::new`].
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.total
    }

    /// Moves an open attempt to `next`; returns the phase it is in then.
    fn leave_open(&self, next: State) -> Phase {
        let mut phase = next.phase;
        self.state.send_if_modified(|state| {
            let open = state.phase == Phase::Open;
            if open {
                *state = next;
            }
            phase = state.phase;
            open
        });
        phase
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_attempt_cannot_be_completed() {
        let attempt = SendAttempt::new(10);
        assert!(attempt.stop());
        assert!(!attempt.commit());
        assert!(attempt.is_stopped());
        assert!(attempt.stop(), "stopping again changes nothing");
    }

    #[test]
    fn a_completed_attempt_cannot_be_stopped() {
        let attempt = SendAttempt::new(10);
        assert!(attempt.commit());
        assert!(!attempt.stop());
        assert!(!attempt.is_stopped());
    }

    #[tokio::test]
    async fn only_completing_reports_the_whole() {
        let attempt = SendAttempt::new(10);
        attempt.advance(4);
        assert_eq!(attempt.moved_past(0).await, 4);
        attempt.advance(12);
        assert_eq!(attempt.moved_past(4).await, 9);
        assert!(attempt.commit());
        assert_eq!(attempt.moved_past(9).await, 10);
    }
}
