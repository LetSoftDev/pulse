//! Messages that wait only so the user can take them back, when Pulse
//! closes: they go out now rather than at the next start.

use pulse_core::OutboxJobId;
use pulse_core::model::{OutboxJob, OutboxState, SendingState};

use crate::supervisor::Supervisor;

impl Supervisor {
    /// Sends what waits only for the undo window, and waits for the
    /// result, at most `stop_grace`. Mail whose server cannot be reached
    /// is not waited for: it goes out at the next start. So does mail
    /// whose server does not answer in time, unless it may have it already.
    ///
    /// Call it before [`Self::shutdown`] when the user closes Pulse; not
    /// before a wipe.
    pub async fn send_held(&self) {
        let mut attempts = self.outbox.busy.subscribe();
        let released = self.release_held().await;
        if released.is_empty() {
            return;
        }
        self.outbox.wake.notify_one();
        let sent = async {
            while self.any_unanswered(&released).await {
                // Every attempt that starts or ends is announced here.
                if attempts.changed().await.is_err() {
                    return;
                }
            }
        };
        if tokio::time::timeout(self.ctx.settings.stop_grace, sent)
            .await
            .is_err()
        {
            tracing::debug!("closing before every held message was sent");
            for job in released {
                self.hold_back(job).await;
            }
        }
    }

    /// Queues `id` again for the next start, stopping an attempt that has
    /// not handed the message over: a shutdown in the middle of one would
    /// leave the user to wonder whether it arrived.
    async fn hold_back(&self, id: OutboxJobId) {
        let store = &self.ctx.store;
        // The worker is not to pick it up again while it is shut down.
        let next = self.ctx.clock.now().plus(self.ctx.settings.stop_grace * 2);
        if let Ok(mut job) = store.outbox_job(id).await
            && job.state == OutboxState::Queued
            && job.postpone(next).is_ok()
            && store.save_job(&job, OutboxState::Queued).await.is_ok()
        {
            return;
        }
        self.outbox.stop_send(id).await;
        if let Ok(mut job) = store.outbox_job(id).await
            && job.was_stopped()
            && job.retry_by_user(next).is_ok()
        {
            let _ = store.save_job(&job, OutboxState::Failed).await;
        }
    }

    /// Makes the held jobs of accounts that can send due now. One the user
    /// takes back meanwhile is left alone (compare-and-set).
    async fn release_held(&self) -> Vec<OutboxJobId> {
        let store = &self.ctx.store;
        let now = self.ctx.clock.now();
        let queued = store
            .jobs_in_state(OutboxState::Queued)
            .await
            .unwrap_or_default();
        let mut released = Vec::new();
        for mut job in queued {
            let account = job.account_id;
            let can_send = self.outbox.is_enabled(account)
                && self.outbox.state.get(account) == SendingState::Ready;
            if can_send
                && job.is_held(now)
                && job.postpone(now).is_ok()
                && store.save_job(&job, OutboxState::Queued).await.is_ok()
            {
                released.push(job.id);
            }
        }
        released
    }

    /// Whether one of `jobs` still waits for the result of an attempt. An
    /// account that cannot send (offline, refused, no password) has given
    /// its answer, also when it never got as far as an attempt.
    async fn any_unanswered(&self, jobs: &[OutboxJobId]) -> bool {
        for id in jobs {
            // A job that is gone was sent.
            if let Ok(job) = self.ctx.store.outbox_job(*id).await
                && is_unanswered(&job)
                && self.outbox.state.get(job.account_id) == SendingState::Ready
            {
                return true;
            }
        }
        false
    }
}

fn is_unanswered(job: &OutboxJob) -> bool {
    match job.state {
        OutboxState::Sending => true,
        OutboxState::Queued => job.attempts == 0 && job.last_error.is_none(),
        OutboxState::Accepted | OutboxState::Failed | OutboxState::Uncertain => false,
    }
}
