//! What the outbox worker does with one job: send it, check it against
//! Sent, or finish it with the copy in Sent (spec §5, ADR 0004).

use std::sync::Arc;
use std::time::Duration;

use pulse_core::model::{
    Account, Credentials, Envelope, FolderRole, Message, OutboxJob, OutboxState, SendOutcome,
};
use pulse_core::ports::{MailSession, SendAttempt};
use pulse_core::rules::with_fallback_roles;
use pulse_core::{CoreError, CoreResult, Timestamp};

use crate::backoff::Backoff;
use crate::outbox_submit::Submission;
use crate::outbox_worker::{
    AccountDown, JobResult, OutboxWorker, Report, SENT_COPY_ATTEMPTS, Step, account_down,
};

impl OutboxWorker {
    /// One attempt. The job is saved as `Sending` (compare-and-set) before
    /// the transaction starts, so whatever happens next it is never sent
    /// twice by accident.
    ///
    /// Everything that needs no server (the message, its MIME, the
    /// credentials, which may wait for a keychain prompt or an OAuth
    /// refresh) is ready before that mark: a shutdown while it is read
    /// leaves the job `Queued`. Once marked, a shutdown leaves it
    /// `Sending`, which the next start turns `Uncertain`: the worker cannot
    /// tell how far the transport got, and only `Uncertain` never sends
    /// twice without the user's say.
    pub(crate) async fn send(&mut self, account: &Account, mut job: OutboxJob) -> JobResult {
        let prepared = match self.ctx.store.message(job.message_id).await {
            Ok(message) => self.prepare(&message, &job).await,
            // Cancelled meanwhile: the message went with the job.
            Err(CoreError::NotFound(_)) => return Ok(Step::Skipped),
            // A read error: postponed, so it does not hold up the rest.
            Err(_) => return Ok(Step::Stuck),
        };
        let prepared = self.with_credentials(account, prepared).await?;
        let size = prepared.as_ref().map_or(0, |(_, mime, _)| mime.len());
        let attempt = Arc::new(SendAttempt::new(size as u64));
        // Before the job is `Sending`, so whoever sees that state can stop
        // it; until its result is stored.
        let _sending = self.shared.mark_sending(job.id, attempt.clone());
        if job.start_sending().is_err() {
            return Ok(Step::Skipped);
        }
        if self
            .ctx
            .store
            .save_job(&job, OutboxState::Queued)
            .await
            .is_err()
        {
            // Cancelled or retried meanwhile, or not saved: never send
            // without the `Sending` mark.
            return Ok(Step::Skipped);
        }
        self.publish(&job);
        let now = self.ctx.clock.now();
        let outcome = match prepared {
            Ok((envelope, mime, credentials)) => {
                let submission = Submission {
                    account,
                    envelope: &envelope,
                    mime: &mime,
                    attempt: &attempt,
                };
                match self.submit_once(&job, credentials, &submission).await {
                    Ok(outcome) => outcome,
                    // Nothing was sent (`MailTransport::send`): try again
                    // later without counting an attempt, and pause the account.
                    // The server was not reached or signed in to, or a
                    // refreshed token could not be stored (`Storage`).
                    Err(
                        error
                        @ (CoreError::Network(_) | CoreError::Auth(_) | CoreError::Storage(_)),
                    ) => {
                        let retry_at = now.plus(self.ctx.settings.retry_first);
                        if job.release(retry_at, error.to_string()).is_ok() {
                            self.save(&job, OutboxState::Sending).await;
                        }
                        return Err(AccountDown(error));
                    }
                    // Settings or server need the user (certificate, STARTTLS).
                    Err(other) => SendOutcome::Permanent(other.to_string()),
                }
            }
            // The stored message or its MIME cannot be read, or the
            // credentials failed for a reason only the user can fix.
            Err(error) => SendOutcome::Permanent(error.to_string()),
        };
        self.record(account, job, outcome, now).await
    }

    /// [`Self::submit`](OutboxWorker::submit), unless an earlier attempt got
    /// through after all: the message is in Sent. A server that will not
    /// search leaves it to the user, who was warned and chose to send.
    async fn submit_once(
        &self,
        job: &OutboxJob,
        credentials: Credentials,
        submission: &Submission<'_>,
    ) -> CoreResult<SendOutcome> {
        if job.may_be_sent_already() {
            let header = &job.message_id_header;
            match self.find_in_sent(submission.account, header).await {
                Ok(true) => return Ok(SendOutcome::Accepted),
                Ok(false) => {}
                Err(error @ (CoreError::Network(_) | CoreError::Auth(_))) => return Err(error),
                Err(error) => tracing::debug!(job = ?job.id, ?error, "Sent not searched"),
            }
        }
        self.submit(job.id, credentials, submission).await
    }

    /// Stores how the attempt that began at `now` ended, and finishes an
    /// accepted job.
    async fn record(
        &mut self,
        account: &Account,
        mut job: OutboxJob,
        outcome: SendOutcome,
        now: Timestamp,
    ) -> JobResult {
        let transient = matches!(outcome, SendOutcome::Transient(_));
        let report = if outcome == SendOutcome::Stopped {
            Report::Quiet
        } else {
            Report::Notice
        };
        if job.record_outcome(outcome, now, account.provider).is_err() {
            return Ok(Step::Skipped);
        }
        if transient && let Some(at) = job.next_attempt_at {
            job.next_attempt_at = Some(with_jitter(now, at, &job));
        }
        self.store(&job, OutboxState::Sending, report).await;
        if job.state == OutboxState::Accepted {
            self.finish(account, &job).await?;
        }
        Ok(Step::Progress)
    }

    /// The envelope (sender; To, Cc and Bcc) and the stored MIME.
    async fn prepare(&self, message: &Message, job: &OutboxJob) -> CoreResult<(Envelope, Vec<u8>)> {
        let recipients = message.to.iter().chain(&message.cc).chain(&message.bcc);
        let envelope = Envelope::new(
            message.from.address.clone(),
            recipients.map(|m| m.address.clone()),
        )?;
        let mime = self.ctx.blobs.get(job.mime_blob).await?;
        Ok((envelope, mime))
    }

    /// Adds the credentials to what `prepare` read. `Err(AccountDown)`
    /// when they cannot be had now (`Network`, `Auth`, `Storage`): nothing
    /// is marked or sent, the account pauses and the job waits as it is.
    async fn with_credentials(
        &self,
        account: &Account,
        prepared: CoreResult<(Envelope, Vec<u8>)>,
    ) -> Result<CoreResult<(Envelope, Vec<u8>, Credentials)>, AccountDown> {
        let (envelope, mime) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return Ok(Err(error)),
        };
        match self.ctx.credentials.credentials(account).await {
            Ok(credentials) => Ok(Ok((envelope, mime, credentials))),
            Err(error @ (CoreError::Network(_) | CoreError::Auth(_) | CoreError::Storage(_))) => {
                Err(AccountDown(error))
            }
            Err(other) => Ok(Err(other)),
        }
    }

    /// One Sent-folder check of an uncertain job (only scheduled where
    /// the provider saves sent mail itself). A check that fails for a
    /// reason other than the connection counts as "not found yet".
    pub(crate) async fn reconcile(&mut self, account: &Account, mut job: OutboxJob) -> JobResult {
        let found = match self.find_in_sent(account, &job.message_id_header).await {
            Ok(found) => found,
            Err(error) => {
                account_down(error)?;
                false
            }
        };
        if job.record_reconcile(found, self.ctx.clock.now()).is_err()
            || !self.save(&job, OutboxState::Uncertain).await
        {
            return Ok(Step::Skipped);
        }
        if job.state == OutboxState::Accepted {
            self.finish(account, &job).await?;
        }
        Ok(Step::Progress)
    }

    async fn find_in_sent(&self, account: &Account, message_id: &str) -> CoreResult<bool> {
        let Some(sent) = self.sent_folder(account).await? else {
            return Ok(false);
        };
        let mut session = self.open(account).await?;
        let uids = session.find_by_message_id(&sent, message_id).await;
        let _ = session.logout().await;
        Ok(!uids?.is_empty())
    }

    /// Ends an accepted job. Generic IMAP servers do not keep sent mail,
    /// so the MIME is appended to Sent first, unless a copy with its
    /// Message-ID is already there (an append whose answer was lost). The
    /// job stays `Accepted` until then: that is how a pending copy
    /// survives a restart. A copy that keeps failing for its own reason
    /// is given up after [`SENT_COPY_ATTEMPTS`]: the mail was delivered.
    pub(crate) async fn finish(&mut self, account: &Account, job: &OutboxJob) -> JobResult {
        if !account.provider.saves_sent_automatically() {
            match self.copy_to_sent(account, job).await {
                Ok(()) => {}
                Err(error) => {
                    let error = account_down(error)?;
                    if !self.copy_failed(job) {
                        tracing::debug!(job = ?job.id, ?error, "copy to Sent failed");
                        return Ok(Step::Skipped);
                    }
                    tracing::warn!(job = ?job.id, ?error, "copy to Sent given up");
                }
            }
        }
        self.copy_failures.remove(&job.id);
        match self.ctx.store.remove_job(job.id).await {
            Ok(blob) => {
                let _ = self.ctx.blobs.delete(blob).await;
                self.publish(job);
                Ok(Step::Progress)
            }
            Err(_) => Ok(Step::Skipped),
        }
    }

    async fn copy_to_sent(&self, account: &Account, job: &OutboxJob) -> CoreResult<()> {
        let Some(sent) = self.sent_folder(account).await? else {
            return Ok(());
        };
        let mime = self.ctx.blobs.get(job.mime_blob).await?;
        let mut session = self.open(account).await?;
        let result = append_once(session.as_mut(), &sent, &job.message_id_header, &mime).await;
        let _ = session.logout().await;
        result
    }

    /// Counts a failed copy and schedules the next try. `true` when the
    /// copy is given up.
    fn copy_failed(&mut self, job: &OutboxJob) -> bool {
        let now = self.ctx.clock.now();
        let settings = &self.ctx.settings;
        let (count, at) = self.copy_failures.entry(job.id).or_insert((0, now));
        *count += 1;
        if *count >= SENT_COPY_ATTEMPTS {
            return true;
        }
        let mut backoff = Backoff::new(settings.retry_first, settings.retry_max, job.id);
        for _ in 1..*count {
            backoff.next_delay();
        }
        *at = now.plus(backoff.next_delay());
        false
    }

    /// The account's Sent folder, from the folders sync stored; before
    /// the first sync listed them, from the server.
    async fn sent_folder(&self, account: &Account) -> CoreResult<Option<String>> {
        let mut folders = self.ctx.store.folders(account.id).await?;
        if folders.is_empty() {
            let mut session = self.open(account).await?;
            let listed = session.list_folders().await;
            let _ = session.logout().await;
            folders = with_fallback_roles(listed?);
        }
        Ok(folders
            .into_iter()
            .find(|folder| folder.role == Some(FolderRole::Sent))
            .map(|folder| folder.name))
    }

    async fn open(&self, account: &Account) -> CoreResult<Box<dyn MailSession>> {
        let credentials = self.ctx.credentials.credentials(account).await?;
        self.ctx.transport.connect(account, &credentials).await
    }
}

/// Appends `mime` to `sent` unless a message with `message_id` is there.
async fn append_once(
    session: &mut dyn MailSession,
    sent: &str,
    message_id: &str,
    mime: &[u8],
) -> CoreResult<()> {
    if session
        .find_by_message_id(sent, message_id)
        .await?
        .is_empty()
    {
        session.append(sent, mime).await?;
    }
    Ok(())
}

/// `at` moved later by up to 10% of its distance from `now`, by a hash of
/// the job, so jobs failing together do not retry together.
fn with_jitter(now: Timestamp, at: Timestamp, job: &OutboxJob) -> Timestamp {
    let gap = u64::try_from(at.as_millis() - now.as_millis()).unwrap_or(0);
    let mut backoff = Backoff::new(
        Duration::from_millis(gap / 5),
        Duration::from_millis(gap / 5),
        (job.id, job.attempts),
    );
    // `next_delay` is in [gap/10, gap/5]; keep the part above gap/10.
    let extra = backoff
        .next_delay()
        .saturating_sub(Duration::from_millis(gap / 10));
    at.plus(extra)
}
