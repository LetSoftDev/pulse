//! One submission of a job's message: its progress goes to the UI, and
//! the user may stop it (ADR 0004, "stopping a send").

use pulse_core::events::CoreEvent;
use pulse_core::model::{Account, AuthMethod, Credentials, Envelope, SendOutcome};
use pulse_core::ports::SendAttempt;
use pulse_core::{CoreError, CoreResult, OutboxJobId};

use crate::outbox_worker::OutboxWorker;

/// What one submission needs.
pub(crate) struct Submission<'a> {
    pub(crate) account: &'a Account,
    pub(crate) envelope: &'a Envelope,
    pub(crate) mime: &'a [u8],
    pub(crate) attempt: &'a SendAttempt,
}

impl OutboxWorker {
    /// Sends the message; an OAuth token the server refuses is refreshed
    /// once. `Stopped` as soon as the attempt is stopped, whatever the
    /// server does.
    pub(crate) async fn submit(
        &self,
        job: OutboxJobId,
        credentials: Credentials,
        submission: &Submission<'_>,
    ) -> CoreResult<SendOutcome> {
        let account = submission.account;
        let result = self.transmit(job, &credentials, submission).await;
        let result = match result {
            Err(CoreError::Auth(_)) if matches!(account.auth, AuthMethod::OAuth2(_)) => {
                // Not cut short by a stop: a token the provider has already
                // replaced must be stored.
                let renewed = self.ctx.credentials.refresh_now(account, &credentials);
                match renewed.await {
                    Ok(fresh) => self.transmit(job, &fresh, submission).await,
                    Err(error) => Err(error),
                }
            }
            other => other,
        };
        // The attempt failed just as it was stopped: the user's stop counts.
        if submission.attempt.is_stopped() {
            return Ok(SendOutcome::Stopped);
        }
        result
    }

    /// One call to the transport, dropped when the attempt is stopped:
    /// the transport commits the attempt before it completes the message,
    /// so a stopped one was not delivered.
    async fn transmit(
        &self,
        job: OutboxJobId,
        credentials: &Credentials,
        submission: &Submission<'_>,
    ) -> CoreResult<SendOutcome> {
        let Submission {
            account,
            envelope,
            mime,
            attempt,
        } = submission;
        let transport = &self.ctx.transport;
        let sending = transport.send(account, credentials, envelope, mime, attempt);
        tokio::pin!(sending);
        let mut sent = 0;
        let mut shown = 0;
        loop {
            tokio::select! {
                result = &mut sending => return result,
                () = attempt.stopped() => return Ok(SendOutcome::Stopped),
                now = attempt.moved_past(sent) => sent = now,
            }
            // Once per percent: the UI draws nothing finer.
            let percent = percent(sent, attempt.total());
            if percent > shown {
                shown = percent;
                self.ctx.events.publish(CoreEvent::OutboxProgress {
                    job,
                    sent,
                    total: attempt.total(),
                });
            }
        }
    }
}

/// `sent` of `total` in whole percent; 100 only for the whole.
fn percent(sent: u64, total: u64) -> u64 {
    if sent >= total {
        100
    } else {
        (sent.saturating_mul(100) / total).min(99)
    }
}
