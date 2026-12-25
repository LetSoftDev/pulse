//! Messages that wait only so the user can take them back, when Pulse
//! closes: they go out now rather than at the next start.

use pulse_core::OutboxJobId;
use pulse_core::model::{OutboxJob, OutboxState, SendingState};

use crate::supervisor::Supervisor;

impl Supervisor {
    /// Sends what waits only for the undo window, and waits for the
    /// result, at most `stop_grace`. Mail whose server cannot be reached
    /// is not waited for: it goes out at the next start.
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

    /// Whether one of `jobs` still waits for the result of an attempt.
    async fn any_unanswered(&self, jobs: &[OutboxJobId]) -> bool {
        for id in jobs {
            // A job that is gone was sent.
            if let Ok(job) = self.ctx.store.outbox_job(*id).await
                && is_unanswered(&job)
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
