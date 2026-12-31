//! [`OutboxRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::drafts::{check_draft, replace_draft, take_draft};
use super::messages::ingest;
use super::state::{State, to_usize};
use crate::model::{Direction, Draft, IngestBatch, MessageStatus, OutboxJob, OutboxState};
use crate::ports::{OutboxRepo, QueuedSend};
use crate::{
    AccountId, BlobId, ConversationId, CoreError, CoreResult, MessageId, OutboxJobId, Timestamp,
};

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
        )
        .due_at(send.due)
        .scheduled_at(send.send_at);
        state.outbox.push(job.clone());
        if let Some(typed) = &send.typed {
            state.typed.insert(job.id, typed.clone());
        }
        let unchanged = state.drafts.iter().any(|d| {
            d.conversation_id == conversation_id && Some(d.updated_at) == send.clears_draft
        });
        if unchanged {
            take_draft(&mut state, conversation_id);
        }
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

    async fn jobs_for_messages(&self, ids: &[MessageId]) -> CoreResult<Vec<OutboxJob>> {
        Ok(self
            .lock()
            .outbox
            .iter()
            .filter(|job| ids.contains(&job.message_id))
            .cloned()
            .collect())
    }

    async fn job_for_message(&self, message: MessageId) -> CoreResult<Option<OutboxJob>> {
        let mut state = self.lock();
        state.job_reads += 1;
        Ok(state
            .outbox
            .iter()
            .find(|job| job.message_id == message)
            .cloned())
    }

    async fn due_jobs(
        &self,
        now: Timestamp,
        limit: u32,
        accounts: &[AccountId],
    ) -> CoreResult<Vec<OutboxJob>> {
        let mut due: Vec<OutboxJob> = self
            .lock()
            .outbox
            .iter()
            .filter(|job| job.is_due(now) && accounts.contains(&job.account_id))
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

    async fn next_attempt_at(&self, accounts: &[AccountId]) -> CoreResult<Option<Timestamp>> {
        Ok(self
            .lock()
            .outbox
            .iter()
            .filter(|job| matches!(job.state, OutboxState::Queued | OutboxState::Uncertain))
            .filter(|job| accounts.contains(&job.account_id))
            .filter_map(|job| job.next_attempt_at)
            .min())
    }

    async fn count_jobs(&self, account: AccountId, state: OutboxState) -> CoreResult<u32> {
        let count = self
            .lock()
            .outbox
            .iter()
            .filter(|job| job.account_id == account && job.state == state)
            .count();
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    async fn save_job(&self, job: &OutboxJob, expected: OutboxState) -> CoreResult<()> {
        if !expected.may_become(job.state) {
            return Err(CoreError::Validation(
                "the outbox state machine forbids this move".into(),
            ));
        }
        let mut state = self.lock();
        if state.job_saves_fail {
            return Err(CoreError::Storage("disk full".into()));
        }
        let overtaking = state.overtaking_job.take();
        let stored = state
            .outbox
            .iter_mut()
            .find(|stored| stored.id == job.id)
            .ok_or_else(|| CoreError::NotFound("outbox job".into()))?;
        if let Some(job) = overtaking {
            *stored = job;
        }
        if stored.state != expected {
            return Err(CoreError::Validation(
                "the outbox job changed meanwhile".into(),
            ));
        }
        stored.state = job.state;
        stored.attempts = job.attempts;
        stored.next_attempt_at = job.next_attempt_at;
        stored.send_at = job.send_at;
        stored.reconcile_checks = job.reconcile_checks;
        stored.last_error.clone_from(&job.last_error);
        let (message, conversation) = (stored.message_id, stored.conversation_id);
        set_status(&mut state, message, job.message_status())?;
        if let Some(date) = job.message_date() {
            set_date(&mut state, message, date);
            refresh_last_message(&mut state, conversation)?;
            if job.state == OutboxState::Accepted {
                state
                    .conversation_mut(conversation)?
                    .scheduled_message_sent(date);
            }
        }
        Ok(())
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

    async fn cancel_job(&self, id: OutboxJobId, returned: Option<&Draft>) -> CoreResult<BlobId> {
        let mut state = self.lock();
        let job = state
            .outbox
            .iter()
            .find(|job| job.id == id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("outbox job".into()))?;
        if !job.can_cancel() {
            return Err(CoreError::Validation(
                "the message may already be on its way".into(),
            ));
        }
        if let Some(returned) = returned {
            put_back(&mut state, &job, returned)?;
        }
        state.outbox.retain(|stored| stored.id != id);
        state.typed.remove(&id);
        state.messages.retain(|m| m.id != job.message_id);
        state
            .locations
            .retain(|(_, _, message)| *message != job.message_id);
        let mut left = state.messages.iter();
        let user_sent = left.any(|m| {
            m.conversation_id == job.conversation_id && m.direction == Direction::Outgoing
        });
        let conversation = state.conversation_mut(job.conversation_id)?;
        conversation.stats.message_count = conversation.stats.message_count.saturating_sub(1);
        conversation.stats.user_sent = user_sent;
        refresh_last_message(&mut state, job.conversation_id)?;
        Ok(job.mime_blob)
    }
}

/// Puts the message of `job`, `returned` as a draft, into the draft of its
/// conversation.
fn put_back(state: &mut State, job: &OutboxJob, returned: &Draft) -> CoreResult<()> {
    if returned.conversation_id != job.conversation_id {
        return Err(CoreError::Validation(
            "the draft belongs to another conversation".into(),
        ));
    }
    let mut returned = returned.clone();
    if let Some(typed) = state.typed.get(&job.id).cloned() {
        returned.body_text = typed.text;
        returned.unsigned = typed.unsigned;
        returned.reply_to = typed.reply_to.filter(|answered| {
            state
                .messages
                .iter()
                .any(|m| m.id == *answered && m.conversation_id == job.conversation_id)
        });
    }
    let mut draft = match state
        .drafts
        .iter()
        .find(|d| d.conversation_id == job.conversation_id)
    {
        Some(current) => current.clone().merged_with(returned),
        None => returned,
    };
    if draft.reply_to == Some(job.message_id) {
        draft.reply_to = None;
    }
    check_draft(state, &draft)?;
    replace_draft(state, &draft);
    Ok(())
}

/// Sets the date of a stored message.
fn set_date(state: &mut State, id: MessageId, date: Timestamp) {
    for message in state.messages.iter_mut().filter(|m| m.id == id) {
        message.date = date;
    }
}

/// A conversation's last date after one of its messages was deleted or got
/// another date.
fn refresh_last_message(state: &mut State, id: ConversationId) -> CoreResult<()> {
    let dates = state.messages.iter().filter(|m| m.conversation_id == id);
    let last = dates.map(|m| m.date).max();
    state.conversation_mut(id)?.last_message_at = last;
    Ok(())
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
