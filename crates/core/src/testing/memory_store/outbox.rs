//! [`OutboxRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::messages::ingest;
use super::state::{State, to_usize};
use crate::model::{Direction, IngestBatch, MessageStatus, OutboxJob, OutboxState};
use crate::ports::{OutboxRepo, QueuedSend};
use crate::{BlobId, CoreError, CoreResult, MessageId, OutboxJobId, Timestamp};

#[async_trait]
impl OutboxRepo for InMemoryStore {
    async fn enqueue(&self, send: &QueuedSend) -> CoreResult<OutboxJob> {
        if send.message.filing.direction != Direction::Outgoing {
            return Err(CoreError::Validation("only outgoing mail is sent".into()));
        }
        let mut state = self.lock();
        state.require_account(send.account_id)?;
        let header = &send.message.message_id_header;
        let stored = state
            .messages
            .iter()
            .any(|m| m.account_id == send.account_id && m.message_id_header == *header);
        if stored {
            return Err(CoreError::Validation("message already stored".into()));
        }
        let batch = IngestBatch {
            account_id: send.account_id,
            unreadable: Vec::new(),
            messages: vec![send.message.clone()],
            cursor: None,
            received_at: send.now,
        };
        let outcome = ingest(&mut state, &batch)?;
        let message_id = *outcome
            .inserted
            .first()
            .ok_or_else(|| CoreError::Storage("enqueue stored nothing".into()))?;
        set_status(&mut state, message_id, MessageStatus::Sending)?;
        let conversation_id = outcome.conversations[0];
        let job = OutboxJob::new(
            send.account_id,
            conversation_id,
            message_id,
            header.clone(),
            send.mime_blob,
            send.now,
        );
        state.outbox.push(job.clone());
        Ok(job)
    }

    async fn outbox_job(&self, id: OutboxJobId) -> CoreResult<OutboxJob> {
        self.lock()
            .outbox
            .iter()
            .find(|job| job.id == id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("outbox job".into()))
    }

    async fn job_for_message(&self, message: MessageId) -> CoreResult<Option<OutboxJob>> {
        Ok(self
            .lock()
            .outbox
            .iter()
            .find(|job| job.message_id == message)
            .cloned())
    }

    async fn due_jobs(&self, now: Timestamp, limit: u32) -> CoreResult<Vec<OutboxJob>> {
        let mut due: Vec<OutboxJob> = self
            .lock()
            .outbox
            .iter()
            .filter(|job| job.is_due(now))
            .cloned()
            .collect();
        due.sort_by_key(|job| (job.next_attempt_at, job.created_at));
        due.truncate(to_usize(limit));
        Ok(due)
    }

    async fn jobs_in_state(&self, state: OutboxState) -> CoreResult<Vec<OutboxJob>> {
        let mut jobs: Vec<OutboxJob> = self
            .lock()
            .outbox
            .iter()
            .filter(|job| job.state == state)
            .cloned()
            .collect();
        // Stable: jobs created in the same millisecond keep queue order.
        jobs.sort_by_key(|job| job.created_at);
        Ok(jobs)
    }

    async fn next_attempt_at(&self) -> CoreResult<Option<Timestamp>> {
        Ok(self
            .lock()
            .outbox
            .iter()
            .filter(|job| matches!(job.state, OutboxState::Queued | OutboxState::Uncertain))
            .filter_map(|job| job.next_attempt_at)
            .min())
    }

    async fn save_job(&self, job: &OutboxJob, expected: OutboxState) -> CoreResult<()> {
        if !expected.may_become(job.state) {
            return Err(CoreError::Validation(
                "the outbox state machine forbids this move".into(),
            ));
        }
        let mut state = self.lock();
        let stored = state
            .outbox
            .iter_mut()
            .find(|stored| stored.id == job.id)
            .ok_or_else(|| CoreError::NotFound("outbox job".into()))?;
        if stored.state != expected {
            return Err(CoreError::Validation(
                "the outbox job changed meanwhile".into(),
            ));
        }
        stored.state = job.state;
        stored.attempts = job.attempts;
        stored.next_attempt_at = job.next_attempt_at;
        stored.reconcile_checks = job.reconcile_checks;
        stored.last_error.clone_from(&job.last_error);
        let message = stored.message_id;
        set_status(&mut state, message, job.message_status())
    }

    async fn remove_job(&self, id: OutboxJobId) -> CoreResult<BlobId> {
        let mut state = self.lock();
        let index = state
            .outbox
            .iter()
            .position(|job| job.id == id)
            .ok_or_else(|| CoreError::NotFound("outbox job".into()))?;
        if state.outbox[index].state != OutboxState::Accepted {
            return Err(CoreError::Validation(
                "only a sent job can be removed".into(),
            ));
        }
        Ok(state.outbox.remove(index).mime_blob)
    }
}

/// Sets the status of a stored message.
fn set_status(state: &mut State, id: MessageId, status: MessageStatus) -> CoreResult<()> {
    let message = state
        .messages
        .iter_mut()
        .find(|message| message.id == id)
        .ok_or_else(|| CoreError::NotFound("message".into()))?;
    message.status = status;
    Ok(())
}
