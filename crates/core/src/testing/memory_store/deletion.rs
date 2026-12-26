//! Deleting messages from the in-memory store
//! ([`MessageRepo::delete_messages`](crate::ports::MessageRepo::delete_messages)),
//! under the caller's lock.

use super::drafts::take_draft;
use super::state::State;
use crate::model::{Direction, OutboxState, PendingChoice};
use crate::{BlobId, ConversationId, CoreError, CoreResult, MessageId};

/// Deletes `ids` and what refers to them; returns their blobs.
pub(super) fn delete_messages(state: &mut State, ids: &[MessageId]) -> CoreResult<Vec<BlobId>> {
    if state.outbox.iter().any(|job| {
        ids.contains(&job.message_id)
            && matches!(job.state, OutboxState::Sending | OutboxState::Uncertain)
    }) {
        return Err(CoreError::Validation(
            "a message may already be on its way".into(),
        ));
    }
    remove_messages(state, ids)
}

/// Deletes `ids` and what refers to them without the send check (an
/// account being deleted); returns their blobs.
pub(super) fn remove_messages(state: &mut State, ids: &[MessageId]) -> CoreResult<Vec<BlobId>> {
    let doomed: Vec<_> = state
        .messages
        .iter()
        .filter(|message| ids.contains(&message.id))
        .cloned()
        .collect();
    let attachments = doomed
        .iter()
        .flat_map(|message| &message.attachments)
        .filter_map(|attachment| attachment.blob);
    let jobs = state
        .outbox
        .iter()
        .filter(|job| ids.contains(&job.message_id))
        .map(|job| job.mime_blob);
    let blobs = attachments.chain(jobs).collect();
    for attachment in doomed.iter().flat_map(|message| &message.attachments) {
        state.cached.remove(&attachment.id);
    }
    state.outbox.retain(|job| !ids.contains(&job.message_id));
    state.messages.retain(|message| !ids.contains(&message.id));
    let gone: Vec<_> = state
        .locations
        .iter()
        .filter(|(_, _, message)| ids.contains(message))
        .map(|(account, location, _)| (*account, location.clone()))
        .collect();
    state
        .locations
        .retain(|(_, _, message)| !ids.contains(message));
    state.seen_pending.retain(|entry| !gone.contains(entry));
    for draft in &mut state.drafts {
        if draft
            .reply_to
            .is_some_and(|reply_to| ids.contains(&reply_to))
        {
            draft.reply_to = None;
        }
    }
    let mut touched: Vec<ConversationId> = doomed.iter().map(|m| m.conversation_id).collect();
    touched.sort_unstable();
    touched.dedup();
    for conversation in touched {
        recount(state, conversation)?;
    }
    Ok(blobs)
}

/// Deletes the conversation if it has no messages, with its draft and
/// contact; returns the draft's blobs.
pub(super) fn delete_empty_conversation(
    state: &mut State,
    id: ConversationId,
) -> CoreResult<Option<Vec<BlobId>>> {
    let left = PendingChoice::left_by(state.conversation(id)?);
    if state.messages.iter().any(|m| m.conversation_id == id) {
        return Ok(None);
    }
    let blobs = take_draft(state, id);
    state.conversations.retain(|c| c.id != id);
    state.prune_contacts();
    state.pending_choices.extend(left);
    Ok(Some(blobs))
}

/// Recomputes a conversation's message count, unread count and last
/// activity from its messages.
fn recount(state: &mut State, id: ConversationId) -> CoreResult<()> {
    let messages = state.messages.iter().filter(|m| m.conversation_id == id);
    let (mut count, mut unread, mut last) = (0_u32, 0_u32, None);
    for message in messages {
        count += 1;
        if message.direction == Direction::Incoming && !message.seen {
            unread += 1;
        }
        last = last.max(Some(message.date));
    }
    let conversation = state.conversation_mut(id)?;
    conversation.stats.message_count = count;
    conversation.unread_count = unread;
    conversation.last_message_at = last;
    Ok(())
}
