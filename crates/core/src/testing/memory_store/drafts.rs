//! [`DraftRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::State;
use crate::model::Draft;
use crate::ports::DraftRepo;
use crate::{BlobId, ConversationId, CoreError, CoreResult};

#[async_trait]
impl DraftRepo for InMemoryStore {
    async fn draft(&self, conversation: ConversationId) -> CoreResult<Option<Draft>> {
        Ok(self
            .lock()
            .drafts
            .iter()
            .find(|draft| draft.conversation_id == conversation)
            .cloned())
    }

    async fn save_draft(&self, draft: &Draft) -> CoreResult<Vec<BlobId>> {
        let mut state = self.lock();
        check_draft(&state, draft)?;
        Ok(replace_draft(&mut state, draft))
    }

    async fn delete_draft(&self, conversation: ConversationId) -> CoreResult<Vec<BlobId>> {
        Ok(take_draft(&mut self.lock(), conversation))
    }
}

/// The checks of [`DraftRepo::save_draft`].
pub(super) fn check_draft(state: &State, draft: &Draft) -> CoreResult<()> {
    let conversation = state.conversation(draft.conversation_id)?;
    if conversation.account_id != draft.account_id {
        return Err(CoreError::Validation(
            "the draft belongs to another account".into(),
        ));
    }
    if let Some(reply_to) = draft.reply_to {
        let in_conversation = state
            .messages
            .iter()
            .any(|m| m.id == reply_to && m.conversation_id == draft.conversation_id);
        if !in_conversation {
            return Err(CoreError::Validation(
                "a draft replies to a message of its own conversation".into(),
            ));
        }
    }
    Ok(())
}

/// Replaces the conversation's draft (an empty one deletes it); the blobs
/// only the old draft used.
pub(super) fn replace_draft(state: &mut State, draft: &Draft) -> Vec<BlobId> {
    let old = take_draft(state, draft.conversation_id);
    if !draft.is_empty() {
        state.drafts.push(draft.clone());
    }
    let kept: Vec<BlobId> = draft.attachments.iter().map(|a| a.blob).collect();
    old.into_iter()
        .filter(|blob| !kept.contains(blob))
        .collect()
}

/// Removes the conversation's draft; its attachment blobs.
pub(super) fn take_draft(state: &mut State, conversation: ConversationId) -> Vec<BlobId> {
    let Some(index) = state
        .drafts
        .iter()
        .position(|draft| draft.conversation_id == conversation)
    else {
        return Vec::new();
    };
    state
        .drafts
        .remove(index)
        .attachments
        .into_iter()
        .map(|attachment| attachment.blob)
        .collect()
}
