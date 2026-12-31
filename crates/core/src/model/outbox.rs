//! The outbox: persistent send jobs and their state machine (spec §5).

use std::time::Duration;

use super::outbox_state::{
    CONFIRM, Operation, OutboxState, POSTPONE_QUEUED, POSTPONE_UNCERTAIN, RECONCILE,
    RECORD_OUTCOME, RECOVER, RELEASE, RETRY, START_SENDING, STOP,
};
use crate::model::{MessageStatus, ProviderKind};
use crate::{AccountId, BlobId, ConversationId, MessageId, OutboxJobId, Timestamp};

/// The classified result of one SMTP transaction, produced by the mail
/// transport once it is connected and signed in (spec §5). Failures to
/// connect or sign in are errors of `MailTransport::send`, not outcomes.
/// The strings are server replies, which can echo recipient addresses, so
/// `Debug` hides them.
#[derive(Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// The server accepted the message.
    Accepted,
    /// A temporary failure before the end of DATA (a 4xx reply, a lost
    /// connection, a timeout): nothing was delivered; safe to retry.
    Transient(String),
    /// A 5xx reply to `MAIL`, any `RCPT`, `DATA` or the end of DATA:
    /// nothing was delivered, and retrying the same message will not help.
    Permanent(String),
    /// The connection broke after the end of DATA was sent: the server may or
    /// may not have accepted the message.
    Unknown(String),
    /// The user stopped it before the end of DATA: nothing was delivered.
    Stopped,
}

/// An operation that is not allowed in the job's current state.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot {action} an outbox job that is {state:?}")]
pub struct InvalidTransition {
    /// What was attempted.
    pub action: &'static str,
    /// The state the job was in.
    pub state: OutboxState,
}

/// A message waiting to be sent, persisted so it survives restarts.
/// Change `state` only through the methods below; storage rehydrates the
/// fields directly.
/// `Debug` omits the Message-ID header and the last server reply.
#[derive(Clone, PartialEq, Eq)]
pub struct OutboxJob {
    /// Identifier (stable operation id).
    pub id: OutboxJobId,
    /// Sending account.
    pub account_id: AccountId,
    /// Conversation the message belongs to.
    pub conversation_id: ConversationId,
    /// The local outgoing message shown in the conversation.
    pub message_id: MessageId,
    /// The `Message-ID` header, fixed at creation; used to find the message
    /// in Sent.
    pub message_id_header: String,
    /// The encrypted MIME bytes in the blob store.
    pub mime_blob: BlobId,
    /// Current state.
    pub state: OutboxState,
    /// Send attempts since creation or the last user retry.
    pub attempts: u32,
    /// When to act next (send or check Sent); `None` when waiting for the
    /// user or done.
    pub next_attempt_at: Option<Timestamp>,
    /// When the user wants it to go out (*Send later*, ADR 0022); `None`
    /// for a message sent at once, and once the user tries it again.
    pub send_at: Option<Timestamp>,
    /// Sent-folder checks done while uncertain. Not zero on a queued job: it
    /// was uncertain before ([`Self::may_be_sent_already`]).
    pub reconcile_checks: u8,
    /// Why the last attempt did not go through; a server's reply text may
    /// contain addresses — never log it.
    pub last_error: Option<String>,
    /// When the job was created.
    pub created_at: Timestamp,
}

impl OutboxJob {
    /// Automatic attempts before a transiently failing job becomes `Failed`.
    pub const MAX_AUTO_ATTEMPTS: u32 = 5;

    /// Gaps between Sent-folder checks while uncertain: checks happen 1, 5
    /// and 15 minutes after the uncertain attempt (spec §5).
    pub const RECONCILE_GAPS: [Duration; 3] = [
        Duration::from_secs(60),
        Duration::from_secs(240),
        Duration::from_secs(600),
    ];

    /// A new job, queued and due immediately.
    #[must_use]
    pub fn new(
        account_id: AccountId,
        conversation_id: ConversationId,
        message_id: MessageId,
        message_id_header: String,
        mime_blob: BlobId,
        now: Timestamp,
    ) -> Self {
        Self {
            id: OutboxJobId::new(),
            account_id,
            conversation_id,
            message_id,
            message_id_header,
            mime_blob,
            state: OutboxState::Queued,
            attempts: 0,
            next_attempt_at: Some(now),
            send_at: None,
            reconcile_checks: 0,
            last_error: None,
            created_at: now,
        }
    }

    /// The job, due at `at` instead: the user may take the message back
    /// until then.
    #[must_use]
    pub const fn due_at(mut self, at: Timestamp) -> Self {
        self.next_attempt_at = Some(at);
        self
    }

    /// Whether the job waits only so the user can take the message back:
    /// its first attempt is still ahead, and they chose no time for it.
    #[must_use]
    pub fn is_held(&self, now: Timestamp) -> bool {
        self.state == OutboxState::Queued
            && self.send_at.is_none()
            && self.attempts == 0
            && self.last_error.is_none()
            && self.next_attempt_at.is_some_and(|at| at > now)
    }

    /// Whether the worker should act on this job at `now`: send a queued job
    /// or check Sent for an uncertain one.
    #[must_use]
    pub fn is_due(&self, now: Timestamp) -> bool {
        let scheduled = self.next_attempt_at.is_some_and(|at| at <= now);
        matches!(self.state, OutboxState::Queued | OutboxState::Uncertain) && scheduled
    }

    /// Marks the start of an SMTP attempt. Only a `Queued` job may start: an
    /// `Uncertain` job is never re-sent automatically, and a job found in
    /// `Sending` after a restart goes through [`Self::recover_interrupted`].
    pub fn start_sending(&mut self) -> Result<(), InvalidTransition> {
        self.require(&START_SENDING)?;
        self.state = OutboxState::Sending;
        Ok(())
    }

    /// Records the result of the attempt started with
    /// [`Self::start_sending`].
    pub fn record_outcome(
        &mut self,
        outcome: SendOutcome,
        now: Timestamp,
        provider: ProviderKind,
    ) -> Result<(), InvalidTransition> {
        self.require(&RECORD_OUTCOME)?;
        match outcome {
            SendOutcome::Accepted => {
                self.state = OutboxState::Accepted;
                self.next_attempt_at = None;
                self.last_error = None;
            }
            SendOutcome::Transient(error) => {
                self.attempts = self.attempts.saturating_add(1);
                self.last_error = Some(error);
                if self.attempts >= Self::MAX_AUTO_ATTEMPTS {
                    self.state = OutboxState::Failed;
                    self.next_attempt_at = None;
                } else {
                    self.state = OutboxState::Queued;
                    self.next_attempt_at = Some(now.plus(retry_delay(self.attempts)));
                }
            }
            SendOutcome::Permanent(error) => {
                self.attempts = self.attempts.saturating_add(1);
                self.state = OutboxState::Failed;
                self.next_attempt_at = None;
                self.last_error = Some(error);
            }
            // `Failed`, not `Queued`: if the message does not make it back
            // into the draft, it waits for the user and is never sent.
            SendOutcome::Stopped => {
                self.state = OutboxState::Failed;
                self.next_attempt_at = None;
                self.last_error = None;
            }
            SendOutcome::Unknown(error) => {
                self.attempts = self.attempts.saturating_add(1);
                self.state = OutboxState::Uncertain;
                self.last_error = Some(error);
                self.reconcile_checks = 0;
                // Only providers that save sent mail themselves can be checked;
                // otherwise the user decides (spec §5).
                self.next_attempt_at = provider
                    .saves_sent_automatically()
                    .then(|| now.plus(Self::RECONCILE_GAPS[0]));
            }
        }
        Ok(())
    }

    /// The attempt never started a transaction: connecting or signing in
    /// failed (`MailTransport::send` returned an error, spec §5), so
    /// nothing was sent. The job is queued again for `retry_at` without
    /// counting an attempt: a laptop offline for a day must not use up
    /// the automatic attempts. `error` says what it waits for.
    pub fn release(&mut self, retry_at: Timestamp, error: String) -> Result<(), InvalidTransition> {
        self.require(&RELEASE)?;
        self.last_error = Some(error);
        self.state = OutboxState::Queued;
        self.next_attempt_at = Some(retry_at);
        Ok(())
    }

    /// A job found in `Sending` after a restart: the attempt's result was
    /// lost, so the mail may already be out. It becomes `Uncertain` (and is
    /// reconciled against Sent where the provider saves sent mail) — never
    /// `Queued`, which would risk a duplicate send.
    pub fn recover_interrupted(
        &mut self,
        now: Timestamp,
        provider: ProviderKind,
    ) -> Result<(), InvalidTransition> {
        self.require(&RECOVER)?;
        self.record_outcome(
            SendOutcome::Unknown("interrupted by restart".into()),
            now,
            provider,
        )
    }

    /// Records one Sent-folder check of an uncertain job.
    pub fn record_reconcile(
        &mut self,
        found_in_sent: bool,
        now: Timestamp,
    ) -> Result<(), InvalidTransition> {
        self.require(&RECONCILE)?;
        if found_in_sent {
            self.state = OutboxState::Accepted;
            self.next_attempt_at = None;
            self.last_error = None;
            return Ok(());
        }
        if usize::from(self.reconcile_checks) >= Self::RECONCILE_GAPS.len() {
            // All checks are used up: wait for the user, never re-send.
            return Ok(());
        }
        self.reconcile_checks = self.reconcile_checks.saturating_add(1);
        self.next_attempt_at = Self::RECONCILE_GAPS
            .get(usize::from(self.reconcile_checks))
            .map(|gap| now.plus(*gap));
        Ok(())
    }

    /// The worker could not look at a due job (a store read failed): it is
    /// due again at `at`, so it does not hold up the jobs behind it. Its
    /// state, attempts and Sent checks stay as they are: nothing was tried.
    pub fn postpone(&mut self, at: Timestamp) -> Result<(), InvalidTransition> {
        let operation = if self.state == OutboxState::Uncertain {
            &POSTPONE_UNCERTAIN
        } else {
            &POSTPONE_QUEUED
        };
        self.require(operation)?;
        self.next_attempt_at = Some(at);
        Ok(())
    }

    /// The user's "Try again" / "Send again": queues the job afresh. An
    /// uncertain one is looked for in Sent before it goes out again. One
    /// stopped before its time waits for it again: it was built for then.
    pub fn retry_by_user(&mut self, now: Timestamp) -> Result<(), InvalidTransition> {
        self.require(&RETRY)?;
        self.reconcile_checks = u8::from(self.state == OutboxState::Uncertain);
        self.state = OutboxState::Queued;
        self.attempts = 0;
        // Once its time has passed, it is due now and never too late.
        self.send_at = self.send_at.filter(|at| *at > now);
        self.next_attempt_at = Some(self.send_at.unwrap_or(now));
        self.last_error = None;
        Ok(())
    }

    /// The user takes the message back before it goes out: from now on it
    /// waits for them, as after [`SendOutcome::Stopped`].
    pub fn stop_by_user(&mut self) -> Result<(), InvalidTransition> {
        self.require(&STOP)?;
        self.state = OutboxState::Failed;
        self.next_attempt_at = None;
        self.last_error = None;
        Ok(())
    }

    /// The [`last_error`](Self::last_error) of a job whose message was
    /// encrypted for a key that is not the right one any more.
    const KEY_CHANGED: &'static str = "the key of a reader changed";

    /// Gives up on a job whose message somebody could not read any more: it
    /// waits for the user, who has to write it again.
    pub fn stop_for_key(&mut self) -> Result<(), InvalidTransition> {
        self.stop_by_user()?;
        self.last_error = Some(Self::KEY_CHANGED.into());
        Ok(())
    }

    /// Whether it failed because [a key changed](Self::stop_for_key).
    #[must_use]
    pub fn was_stopped_for_key(&self) -> bool {
        self.state == OutboxState::Failed && self.last_error.as_deref() == Some(Self::KEY_CHANGED)
    }

    /// The user's "It arrived": they know that the uncertain message got
    /// through (the other person answered, say).
    pub fn confirm_by_user(&mut self) -> Result<(), InvalidTransition> {
        self.require(&CONFIRM)?;
        self.state = OutboxState::Accepted;
        self.next_attempt_at = None;
        self.last_error = None;
        Ok(())
    }

    /// Whether an earlier attempt may have got through: the user sends an
    /// uncertain message again. If Sent holds it, it must not go out twice.
    #[must_use]
    pub const fn may_be_sent_already(&self) -> bool {
        self.reconcile_checks > 0
    }

    /// Whether nobody can have the mail: sending it has not begun, or failed
    /// for good, and no earlier attempt may have got through.
    #[must_use]
    pub const fn is_surely_unsent(&self) -> bool {
        matches!(self.state, OutboxState::Queued | OutboxState::Failed)
            && !self.may_be_sent_already()
    }

    /// Whether the last attempt was stopped before the server had the
    /// message ([`SendOutcome::Stopped`]): nothing went wrong or out.
    #[must_use]
    pub fn was_stopped(&self) -> bool {
        self.state == OutboxState::Failed && self.last_error.is_none()
    }

    /// Whether the user may cancel the job as it is. Not while uncertain (the
    /// mail may be out), nor while sending: that attempt is stopped first
    /// (`WorkerControl::stop_send`).
    #[must_use]
    pub const fn can_cancel(&self) -> bool {
        matches!(self.state, OutboxState::Queued | OutboxState::Failed)
    }

    /// The status the UI shows on the message.
    #[must_use]
    pub const fn message_status(&self) -> MessageStatus {
        match self.state {
            OutboxState::Queued | OutboxState::Sending => MessageStatus::Sending,
            OutboxState::Accepted => MessageStatus::Sent,
            OutboxState::Failed => MessageStatus::Failed,
            OutboxState::Uncertain => MessageStatus::Uncertain,
        }
    }

    /// Fails with [`InvalidTransition`] unless `operation` may start from
    /// the job's state.
    pub(super) fn require(&self, operation: &Operation) -> Result<(), InvalidTransition> {
        if operation.from.contains(&self.state) {
            Ok(())
        } else {
            Err(InvalidTransition {
                action: operation.action,
                state: self.state,
            })
        }
    }
}

impl std::fmt::Debug for SendOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Accepted => "Accepted",
            Self::Transient(_) => "Transient([redacted])",
            Self::Permanent(_) => "Permanent([redacted])",
            Self::Unknown(_) => "Unknown([redacted])",
            Self::Stopped => "Stopped",
        })
    }
}

impl std::fmt::Debug for OutboxJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutboxJob")
            .field("id", &self.id)
            .field("state", &self.state)
            .field("attempts", &self.attempts)
            .field("next_attempt_at", &self.next_attempt_at)
            .field("send_at", &self.send_at)
            .field("reconcile_checks", &self.reconcile_checks)
            .finish_non_exhaustive()
    }
}

/// Delay before automatic retry number `attempt` (1-based): 30 s, doubling,
/// capped at 15 minutes. The worker adds jitter. `attempt` 0 is treated like
/// 1 (30 s).
#[must_use]
pub fn retry_delay(attempt: u32) -> Duration {
    let doublings = attempt.saturating_sub(1).min(10);
    let seconds = 30u64.saturating_mul(1u64 << doublings);
    Duration::from_secs(seconds.min(900))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CoreError;

    fn job() -> OutboxJob {
        OutboxJob::new(
            AccountId::new(),
            ConversationId::new(),
            MessageId::new(),
            "out-1@pulse.example".into(),
            BlobId::new(),
            Timestamp::from_millis(0),
        )
    }

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_millis(seconds * 1_000)
    }

    #[test]
    fn new_job_is_queued_and_due() {
        let job = job();
        assert_eq!(job.state, OutboxState::Queued);
        assert!(job.is_due(at(0)));
        assert_eq!(job.message_status(), MessageStatus::Sending);
    }

    #[test]
    fn postpone_moves_the_due_time_only() {
        let mut queued = job();
        queued.postpone(at(60)).unwrap();
        assert_eq!(queued.state, OutboxState::Queued);
        assert_eq!(queued.attempts, 0);
        assert!(!queued.is_due(at(59)));
        assert!(queued.is_due(at(60)));
        let mut sending = job();
        sending.start_sending().unwrap();
        assert!(sending.postpone(at(60)).is_err());
    }

    #[test]
    fn accepted_is_final() {
        let mut job = job();
        job.start_sending().unwrap();
        job.record_outcome(SendOutcome::Accepted, at(1), ProviderKind::Generic)
            .unwrap();
        assert_eq!(job.state, OutboxState::Accepted);
        assert_eq!(job.message_status(), MessageStatus::Sent);
        assert!(!job.is_due(at(10_000)));
        assert!(job.start_sending().is_err());
    }

    #[test]
    fn transient_errors_retry_with_backoff_then_fail() {
        let mut job = job();
        for attempt in 1..OutboxJob::MAX_AUTO_ATTEMPTS {
            job.start_sending().unwrap();
            job.record_outcome(
                SendOutcome::Transient("421".into()),
                at(0),
                ProviderKind::Generic,
            )
            .unwrap();
            assert_eq!(job.state, OutboxState::Queued, "attempt {attempt}");
            assert_eq!(job.next_attempt_at, Some(at(0).plus(retry_delay(attempt))));
            assert!(!job.is_due(at(0)));
        }
        job.start_sending().unwrap();
        job.record_outcome(
            SendOutcome::Transient("421".into()),
            at(0),
            ProviderKind::Generic,
        )
        .unwrap();
        assert_eq!(job.state, OutboxState::Failed);
        assert_eq!(job.message_status(), MessageStatus::Failed);
    }

    #[test]
    fn permanent_errors_fail_at_once() {
        let mut job = job();
        job.start_sending().unwrap();
        job.record_outcome(
            SendOutcome::Permanent("550".into()),
            at(1),
            ProviderKind::Gmail,
        )
        .unwrap();
        assert_eq!(job.state, OutboxState::Failed);
        assert_eq!(job.last_error.as_deref(), Some("550"));
        assert!(!job.is_due(at(10_000)));
    }

    #[test]
    fn unknown_outcome_with_auto_saving_provider_schedules_sent_checks() {
        let mut job = job();
        job.start_sending().unwrap();
        job.record_outcome(
            SendOutcome::Unknown("timeout".into()),
            at(0),
            ProviderKind::Gmail,
        )
        .unwrap();
        assert_eq!(job.state, OutboxState::Uncertain);
        assert_eq!(job.message_status(), MessageStatus::Uncertain);
        assert_eq!(job.next_attempt_at, Some(at(60)));
        assert!(job.is_due(at(60)));

        job.record_reconcile(false, at(60)).unwrap();
        assert_eq!(job.next_attempt_at, Some(at(300)));
        job.record_reconcile(false, at(300)).unwrap();
        assert_eq!(job.next_attempt_at, Some(at(900)));
        job.record_reconcile(false, at(900)).unwrap();
        assert_eq!(
            job.state,
            OutboxState::Uncertain,
            "never re-sent automatically"
        );
        assert_eq!(job.next_attempt_at, None);
        assert!(!job.is_due(at(1_000_000)));
    }

    #[test]
    fn found_in_sent_means_accepted() {
        let mut job = job();
        job.start_sending().unwrap();
        job.record_outcome(
            SendOutcome::Unknown("eof".into()),
            at(0),
            ProviderKind::Outlook,
        )
        .unwrap();
        job.record_reconcile(true, at(60)).unwrap();
        assert_eq!(job.state, OutboxState::Accepted);
    }

    #[test]
    fn unknown_outcome_with_generic_provider_waits_for_the_user() {
        let mut job = job();
        job.start_sending().unwrap();
        job.record_outcome(
            SendOutcome::Unknown("eof".into()),
            at(0),
            ProviderKind::Generic,
        )
        .unwrap();
        assert_eq!(job.state, OutboxState::Uncertain);
        assert_eq!(job.next_attempt_at, None);
        assert!(!job.is_due(at(1_000_000)));
        assert!(!job.can_cancel());

        job.retry_by_user(at(5)).unwrap();
        assert_eq!(job.state, OutboxState::Queued);
        assert_eq!(job.attempts, 0);
        assert!(job.is_due(at(5)));
        assert!(job.may_be_sent_already());
    }

    #[test]
    fn what_may_have_gone_out_once_is_not_surely_unsent() {
        let mut job = job();
        assert!(job.is_surely_unsent());
        for state in [
            OutboxState::Sending,
            OutboxState::Accepted,
            OutboxState::Uncertain,
        ] {
            assert!(!job_in(state).is_surely_unsent(), "{state:?}");
        }
        assert!(job_in(OutboxState::Failed).is_surely_unsent());
        // Nobody knew, the user sent it again, and that was refused.
        job.state = OutboxState::Failed;
        job.reconcile_checks = 1;
        assert!(!job.is_surely_unsent());
    }

    #[test]
    fn only_queued_and_failed_jobs_can_be_cancelled() {
        let mut job = job();
        assert!(job.can_cancel());
        job.start_sending().unwrap();
        assert!(!job.can_cancel());
        job.record_outcome(
            SendOutcome::Permanent("550".into()),
            at(0),
            ProviderKind::Generic,
        )
        .unwrap();
        assert!(job.can_cancel());
    }

    /// One table row: operation name, states that accept it, the call.
    type Row = (
        &'static str,
        &'static [OutboxState],
        fn(&mut OutboxJob) -> bool,
    );

    /// A job in the given state, built through the public transitions.
    fn job_in(state: OutboxState) -> OutboxJob {
        let mut job = job();
        match state {
            OutboxState::Queued => {}
            OutboxState::Sending => job.start_sending().unwrap(),
            OutboxState::Accepted => {
                job.start_sending().unwrap();
                job.record_outcome(SendOutcome::Accepted, at(0), ProviderKind::Generic)
                    .unwrap();
            }
            OutboxState::Failed => {
                job.start_sending().unwrap();
                job.record_outcome(
                    SendOutcome::Permanent("550".into()),
                    at(0),
                    ProviderKind::Generic,
                )
                .unwrap();
            }
            OutboxState::Uncertain => {
                job.start_sending().unwrap();
                job.record_outcome(
                    SendOutcome::Unknown("eof".into()),
                    at(0),
                    ProviderKind::Gmail,
                )
                .unwrap();
            }
        }
        assert_eq!(job.state, state);
        job
    }

    #[test]
    fn every_operation_is_allowed_only_in_its_states() {
        use OutboxState::{Accepted, Failed, Queued, Sending, Uncertain};
        let all = [Queued, Sending, Uncertain, Failed, Accepted];
        let table: [Row; 6] = [
            ("start_sending", &[Queued], |j| j.start_sending().is_ok()),
            ("record_outcome", &[Sending], |j| {
                j.record_outcome(SendOutcome::Accepted, at(1), ProviderKind::Generic)
                    .is_ok()
            }),
            ("record_reconcile", &[Uncertain], |j| {
                j.record_reconcile(false, at(1)).is_ok()
            }),
            ("retry_by_user", &[Failed, Uncertain], |j| {
                j.retry_by_user(at(1)).is_ok()
            }),
            ("confirm_by_user", &[Uncertain], |j| {
                j.confirm_by_user().is_ok()
            }),
            ("recover_interrupted", &[Sending], |j| {
                j.recover_interrupted(at(1), ProviderKind::Generic).is_ok()
            }),
        ];
        for (name, allowed, run) in table {
            for state in all {
                let mut job = job_in(state);
                assert_eq!(
                    run(&mut job),
                    allowed.contains(&state),
                    "{name} from {state:?}"
                );
            }
        }

        let cancellable = [Queued, Failed];
        for state in all {
            assert_eq!(
                job_in(state).can_cancel(),
                cancellable.contains(&state),
                "{state:?}"
            );
        }
    }

    #[test]
    fn uncertain_job_is_never_sent_again_automatically() {
        let mut job = job_in(OutboxState::Uncertain);
        assert!(job.start_sending().is_err());
        assert_eq!(job.state, OutboxState::Uncertain);
    }

    #[test]
    fn recovery_makes_an_interrupted_send_uncertain_and_checks_sent_for_gmail() {
        let mut job = job_in(OutboxState::Sending);
        job.recover_interrupted(at(0), ProviderKind::Gmail).unwrap();
        assert_eq!(job.state, OutboxState::Uncertain);
        assert_eq!(job.next_attempt_at, Some(at(60)));
    }

    #[test]
    fn recovery_waits_for_the_user_with_a_generic_provider() {
        let mut job = job_in(OutboxState::Sending);
        job.recover_interrupted(at(0), ProviderKind::Generic)
            .unwrap();
        assert_eq!(job.state, OutboxState::Uncertain);
        assert_eq!(job.next_attempt_at, None);
        assert!(!job.is_due(at(1_000_000)));
    }

    #[test]
    fn recovery_is_rejected_from_queued() {
        let mut job = job_in(OutboxState::Queued);
        assert!(job.recover_interrupted(at(0), ProviderKind::Gmail).is_err());
        assert_eq!(job.state, OutboxState::Queued);
    }

    #[test]
    fn user_retry_from_failed_resets_the_counters() {
        let mut job = job_in(OutboxState::Failed);
        job.reconcile_checks = 2;
        assert!(job.attempts > 0 && job.last_error.is_some());
        job.retry_by_user(at(7)).unwrap();
        assert_eq!(job.state, OutboxState::Queued);
        assert_eq!(job.attempts, 0);
        assert!(!job.may_be_sent_already());
        assert_eq!(job.last_error, None);
        assert!(job.is_due(at(7)));
    }

    #[test]
    fn exhausted_reconcile_checks_change_nothing() {
        let mut job = job_in(OutboxState::Uncertain);
        job.reconcile_checks = u8::try_from(OutboxJob::RECONCILE_GAPS.len()).unwrap();
        job.next_attempt_at = None;
        job.record_reconcile(false, at(5)).unwrap();
        assert_eq!(job.next_attempt_at, None);
        assert_eq!(
            usize::from(job.reconcile_checks),
            OutboxJob::RECONCILE_GAPS.len()
        );
    }

    #[test]
    fn late_find_in_sent_after_exhausted_checks_is_accepted() {
        let mut job = job_in(OutboxState::Uncertain);
        job.reconcile_checks = u8::try_from(OutboxJob::RECONCILE_GAPS.len()).unwrap();
        job.next_attempt_at = None;
        job.last_error = Some("connection reset".into());
        job.record_reconcile(true, at(30)).unwrap();
        assert_eq!(job.state, OutboxState::Accepted);
        assert_eq!(job.next_attempt_at, None);
        assert_eq!(job.last_error, None);
        assert_eq!(job.message_status(), MessageStatus::Sent);
    }

    #[test]
    fn invalid_transition_maps_to_a_validation_error() {
        let error = CoreError::from(InvalidTransition {
            action: "retry",
            state: OutboxState::Sending,
        });
        assert!(matches!(error, CoreError::Validation(_)));
    }

    #[test]
    fn debug_never_shows_server_replies() {
        let outcome = SendOutcome::Permanent("550 <anna@pulse.example> unknown".into());
        assert_eq!(format!("{outcome:?}"), "Permanent([redacted])");
        let mut job = job();
        job.start_sending().unwrap();
        job.record_outcome(outcome, at(0), ProviderKind::Generic)
            .unwrap();
        assert!(!format!("{job:?}").contains("anna"));
    }

    #[test]
    fn retry_delay_doubles_and_is_capped() {
        assert_eq!(retry_delay(1), Duration::from_secs(30));
        assert_eq!(retry_delay(2), Duration::from_secs(60));
        assert_eq!(retry_delay(3), Duration::from_secs(120));
        assert_eq!(retry_delay(6), Duration::from_secs(900));
        assert_eq!(retry_delay(10), Duration::from_secs(900));
        assert_eq!(retry_delay(u32::MAX), Duration::from_secs(900));
    }

    #[test]
    fn retry_delay_treats_attempt_zero_like_the_first() {
        assert_eq!(retry_delay(0), Duration::from_secs(30));
    }
}
