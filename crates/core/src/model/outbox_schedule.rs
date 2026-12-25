//! *Send later* (ADR 0022): an outbox job whose time the user chose.

use std::time::Duration;

use super::outbox_state::MISS;
use super::{InvalidTransition, OutboxJob, OutboxState};
use crate::Timestamp;

impl OutboxJob {
    /// How long after its time a scheduled message still goes out by
    /// itself. "Good morning, see you today" three days late is worse than
    /// nothing: later than this the user decides.
    pub const LATE_LIMIT: Duration = Duration::from_secs(12 * 60 * 60);

    /// The [`last_error`](Self::last_error) of a job that missed its time.
    const MISSED: &'static str = "its time has passed";

    /// The job, for a message the user wants to go out at `at`, if they
    /// chose a time.
    #[must_use]
    pub const fn scheduled_at(mut self, at: Option<Timestamp>) -> Self {
        self.send_at = at;
        self
    }

    /// When the message goes out, while the time the user chose is ahead.
    #[must_use]
    pub fn waits_until(&self, now: Timestamp) -> Option<Timestamp> {
        self.send_at
            .filter(|at| self.state == OutboxState::Queued && *at > now)
    }

    /// Whether the time the user chose is so long ago that only they can
    /// tell if the message should still go out: Pulse was closed, the
    /// computer asleep or offline.
    #[must_use]
    pub fn is_too_late(&self, now: Timestamp) -> bool {
        self.state == OutboxState::Queued
            && self
                .send_at
                .is_some_and(|at| at.plus(Self::LATE_LIMIT) < now)
    }

    /// Gives up on a job that [is too late](Self::is_too_late): it waits
    /// for the user.
    pub fn miss(&mut self) -> Result<(), InvalidTransition> {
        self.require(&MISS)?;
        self.state = OutboxState::Failed;
        self.next_attempt_at = None;
        self.last_error = Some(Self::MISSED.into());
        Ok(())
    }

    /// Whether it failed because it [missed its time](Self::miss).
    #[must_use]
    pub fn has_missed_its_time(&self) -> bool {
        self.state == OutboxState::Failed && self.last_error.as_deref() == Some(Self::MISSED)
    }

    /// The date its message has in the chat from now on, if it is not the
    /// one it was written at: a scheduled message moves to its time once
    /// that has come. Until then it stands where it was written, or the
    /// chat would lead the list with a date in the future.
    #[must_use]
    pub fn message_date(&self) -> Option<Timestamp> {
        self.send_at.filter(|_| self.state != OutboxState::Queued)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProviderKind, SendOutcome};
    use crate::{AccountId, BlobId, ConversationId, MessageId};

    const HOUR: i64 = 60 * 60 * 1_000;

    fn at(hours: i64) -> Timestamp {
        Timestamp::from_millis(hours * HOUR)
    }

    /// Written at hour 0, to go out at hour 10.
    fn job() -> OutboxJob {
        OutboxJob::new(
            AccountId::new(),
            ConversationId::new(),
            MessageId::new(),
            "out-1@pulse.example".into(),
            BlobId::new(),
            at(0),
        )
        .due_at(at(10))
        .scheduled_at(Some(at(10)))
    }

    #[test]
    fn it_waits_for_its_time_and_not_for_an_undo() {
        let job = job();
        assert_eq!(job.waits_until(at(9)), Some(at(10)));
        assert_eq!(job.waits_until(at(10)), None);
        assert!(!job.is_held(at(9)), "closing Pulse must not send it");
        assert!(job.is_due(at(10)) && !job.is_due(at(9)));
        assert!(job.can_cancel());
    }

    #[test]
    fn twelve_hours_late_is_too_late() {
        let mut job = job();
        assert!(!job.is_too_late(at(22)));
        assert!(job.is_too_late(at(22).plus(Duration::from_millis(1))));
        job.miss().unwrap();
        assert_eq!(job.state, OutboxState::Failed);
        assert!(job.has_missed_its_time());
        assert_eq!(job.next_attempt_at, None);
        assert!(job.can_cancel());

        job.retry_by_user(at(100)).unwrap();
        assert!(!job.has_missed_its_time());
        assert!(!job.is_too_late(at(200)), "the user said: now");
    }

    /// Waiting for the network counts as well: the message is as late.
    #[test]
    fn an_attempt_without_a_network_does_not_stop_the_clock() {
        let mut job = job();
        job.start_sending().unwrap();
        job.release(at(11), "offline".into()).unwrap();
        assert!(!job.is_too_late(at(11)));
        assert!(job.is_too_late(at(23)));
    }

    #[test]
    fn another_failure_is_not_a_missed_time() {
        let mut job = job();
        job.start_sending().unwrap();
        let refused = SendOutcome::Permanent("no such user".into());
        job.record_outcome(refused, at(10), ProviderKind::Generic)
            .unwrap();
        assert!(!job.has_missed_its_time());
        assert!(job.miss().is_err(), "only a queued job can miss its time");
    }

    #[test]
    fn its_message_moves_to_its_time_once_that_has_come() {
        let mut job = job();
        assert_eq!(job.message_date(), None);
        job.start_sending().unwrap();
        assert_eq!(job.message_date(), Some(at(10)));
    }
}
