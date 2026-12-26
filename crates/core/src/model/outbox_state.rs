//! The states of an outbox job and which moves between them the job's
//! operations make (spec §5). One table, read by the operations in
//! `outbox.rs` and by [`OutboxState::may_become`], which the stores check
//! in `save_job`.

string_enum! {
    /// Where an outbox job is in its life (spec §5).
    pub enum OutboxState {
        /// Waiting to be sent (now or at `next_attempt_at`).
        Queued => "queued",
        /// An SMTP attempt is running.
        Sending => "sending",
        /// The server accepted the message. Final.
        Accepted => "accepted",
        /// Gave up; the user may try again.
        Failed => "failed",
        /// The result of the last attempt is unknown. Never re-sent
        /// automatically.
        Uncertain => "uncertain",
    }
}

impl OutboxState {
    /// Whether some operation of [`OutboxJob`](super::OutboxJob) can move
    /// a job from `self` to `next`. Read from the same table the operations
    /// check, so the stores' `save_job` and the state machine cannot
    /// disagree.
    #[must_use]
    pub fn may_become(self, next: Self) -> bool {
        OPERATIONS
            .iter()
            .any(|operation| operation.from.contains(&self) && operation.to.contains(&next))
    }
}

/// One operation of the state machine: the states it may start from and the
/// states it may leave the job in.
pub(super) struct Operation {
    /// The verb used in [`InvalidTransition`](super::InvalidTransition)
    /// messages.
    pub(super) action: &'static str,
    /// The states the operation may start from.
    pub(super) from: &'static [OutboxState],
    /// The states the operation may leave the job in.
    to: &'static [OutboxState],
}

/// [`OutboxJob::start_sending`](super::OutboxJob::start_sending).
pub(super) const START_SENDING: Operation = Operation {
    action: "start sending",
    from: &[OutboxState::Queued],
    to: &[OutboxState::Sending],
};

/// [`OutboxJob::record_outcome`](super::OutboxJob::record_outcome).
pub(super) const RECORD_OUTCOME: Operation = Operation {
    action: "record a send outcome for",
    from: &[OutboxState::Sending],
    to: &[
        OutboxState::Accepted,
        OutboxState::Queued,
        OutboxState::Failed,
        OutboxState::Uncertain,
    ],
};

/// [`OutboxJob::recover_interrupted`](super::OutboxJob::recover_interrupted).
pub(super) const RECOVER: Operation = Operation {
    action: "recover",
    from: &[OutboxState::Sending],
    to: &[OutboxState::Uncertain],
};

/// [`OutboxJob::record_reconcile`](super::OutboxJob::record_reconcile).
pub(super) const RECONCILE: Operation = Operation {
    action: "reconcile",
    from: &[OutboxState::Uncertain],
    to: &[OutboxState::Accepted, OutboxState::Uncertain],
};

/// [`OutboxJob::release`](super::OutboxJob::release).
pub(super) const RELEASE: Operation = Operation {
    action: "release",
    from: &[OutboxState::Sending],
    to: &[OutboxState::Queued],
};

/// [`OutboxJob::miss`](super::OutboxJob::miss).
pub(super) const MISS: Operation = Operation {
    action: "miss the time of",
    from: &[OutboxState::Queued],
    to: &[OutboxState::Failed],
};

/// [`OutboxJob::stop_by_user`](super::OutboxJob::stop_by_user).
pub(super) const STOP: Operation = Operation {
    action: "stop",
    from: &[OutboxState::Queued],
    to: &[OutboxState::Failed],
};

/// [`OutboxJob::postpone`](super::OutboxJob::postpone) of a queued job.
pub(super) const POSTPONE_QUEUED: Operation = Operation {
    action: "postpone",
    from: &[OutboxState::Queued],
    to: &[OutboxState::Queued],
};

/// [`OutboxJob::postpone`](super::OutboxJob::postpone) of an uncertain
/// job (its next Sent check).
pub(super) const POSTPONE_UNCERTAIN: Operation = Operation {
    action: "postpone",
    from: &[OutboxState::Uncertain],
    to: &[OutboxState::Uncertain],
};

/// [`OutboxJob::retry_by_user`](super::OutboxJob::retry_by_user).
pub(super) const RETRY: Operation = Operation {
    action: "retry",
    from: &[OutboxState::Failed, OutboxState::Uncertain],
    to: &[OutboxState::Queued],
};

/// [`OutboxJob::confirm_by_user`](super::OutboxJob::confirm_by_user).
pub(super) const CONFIRM: Operation = Operation {
    action: "confirm",
    from: &[OutboxState::Uncertain],
    to: &[OutboxState::Accepted],
};

/// Every operation, for [`OutboxState::may_become`].
const OPERATIONS: [&Operation; 11] = [
    &START_SENDING,
    &RECORD_OUTCOME,
    &RELEASE,
    &RECOVER,
    &RECONCILE,
    &MISS,
    &STOP,
    &POSTPONE_QUEUED,
    &POSTPONE_UNCERTAIN,
    &RETRY,
    &CONFIRM,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{OutboxJob, ProviderKind, SendOutcome};
    use crate::{AccountId, BlobId, ConversationId, MessageId, Timestamp};

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_millis(seconds * 1_000)
    }

    /// A job in `state`, reached through the operations.
    fn job_in(state: OutboxState) -> OutboxJob {
        let mut job = OutboxJob::new(
            AccountId::new(),
            ConversationId::new(),
            MessageId::new(),
            "out-1@pulse.example".into(),
            BlobId::new(),
            at(0),
        );
        let outcome = match state {
            OutboxState::Queued => return job,
            OutboxState::Sending => None,
            OutboxState::Accepted => Some(SendOutcome::Accepted),
            OutboxState::Failed => Some(SendOutcome::Permanent("550".into())),
            OutboxState::Uncertain => Some(SendOutcome::Unknown("eof".into())),
        };
        job.start_sending().unwrap();
        if let Some(outcome) = outcome {
            job.record_outcome(outcome, at(0), ProviderKind::Gmail)
                .unwrap();
        }
        assert_eq!(job.state, state);
        job
    }

    /// Every `(before, after)` move that the `OutboxJob` methods make, each
    /// method called from every state it accepts, with every outcome.
    fn moves_the_operations_make() -> Vec<(OutboxState, OutboxState)> {
        use OutboxState::{Failed, Queued, Sending, Uncertain};
        let mut moves = Vec::new();
        let mut job = job_in(Queued);
        job.start_sending().unwrap();
        moves.push((Queued, job.state));
        for outcome in [
            SendOutcome::Accepted,
            SendOutcome::Transient("421".into()),
            SendOutcome::Permanent("550".into()),
            SendOutcome::Unknown("eof".into()),
        ] {
            let mut job = job_in(Sending);
            job.record_outcome(outcome, at(1), ProviderKind::Gmail)
                .unwrap();
            moves.push((Sending, job.state));
        }
        let mut last_try = job_in(Sending);
        last_try.attempts = OutboxJob::MAX_AUTO_ATTEMPTS - 1;
        let transient = SendOutcome::Transient("421".into());
        last_try
            .record_outcome(transient, at(1), ProviderKind::Generic)
            .unwrap();
        moves.push((Sending, last_try.state));
        let mut job = job_in(Sending);
        job.release(at(9), "offline".into()).unwrap();
        moves.push((Sending, job.state));
        let mut job = job_in(Sending);
        job.recover_interrupted(at(1), ProviderKind::Gmail).unwrap();
        moves.push((Sending, job.state));
        for found in [true, false] {
            let mut job = job_in(Uncertain);
            job.record_reconcile(found, at(1)).unwrap();
            moves.push((Uncertain, job.state));
        }
        for state in [Failed, Uncertain] {
            let mut job = job_in(state);
            job.retry_by_user(at(1)).unwrap();
            moves.push((state, job.state));
        }
        let mut job = job_in(Uncertain);
        job.confirm_by_user().unwrap();
        moves.push((Uncertain, job.state));
        let mut job = job_in(Queued);
        job.miss().unwrap();
        moves.push((Queued, job.state));
        for state in [Queued, Uncertain] {
            let mut job = job_in(state);
            job.postpone(at(60)).unwrap();
            moves.push((state, job.state));
        }
        moves
    }

    /// Every move the operations make is one `may_become` allows, and
    /// nothing else is: the stores reject the rest in `save_job`.
    #[test]
    fn may_become_lists_exactly_what_the_operations_do() {
        use OutboxState::{Accepted, Failed, Queued, Sending, Uncertain};
        let made = moves_the_operations_make();
        for from in [Queued, Sending, Uncertain, Failed, Accepted] {
            for to in [Queued, Sending, Uncertain, Failed, Accepted] {
                assert_eq!(
                    from.may_become(to),
                    made.contains(&(from, to)),
                    "{from:?} -> {to:?}"
                );
            }
        }
    }
}
