//! [`BlockedSenderRepo`] of the in-memory store, and what the other ports
//! ask about blocked senders.

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::State;
use crate::model::{Account, ConversationKey, Direction, FiledMessage};
use crate::ports::BlockedSenderRepo;
use crate::rules::addresses_of;
use crate::{ConversationId, CoreResult, EmailAddress};

#[async_trait]
impl BlockedSenderRepo for InMemoryStore {
    async fn blocked_senders(&self) -> CoreResult<Vec<EmailAddress>> {
        Ok(self.lock().blocked.iter().cloned().collect())
    }

    async fn block_sender(&self, address: &EmailAddress) -> CoreResult<()> {
        let mut state = self.lock();
        let person = addresses_of(&state.joined, address);
        state.blocked.extend(person.iter().cloned());
        for address in &person {
            set_quiet_archived(&mut state, address, true)?;
        }
        Ok(())
    }

    async fn unblock_sender(&self, address: &EmailAddress) -> CoreResult<()> {
        unblock(&mut self.lock(), address)
    }
}

/// Unblocks the person with `address`, whose addresses are all blocked or
/// none is.
pub(super) fn unblock(state: &mut State, address: &EmailAddress) -> CoreResult<()> {
    if !state.blocked.contains(address) {
        return Ok(());
    }
    let person = addresses_of(&state.joined, address);
    // First, while it still says which ones are quiet.
    for address in &person {
        set_quiet_archived(state, address, false)?;
    }
    state.blocked.retain(|blocked| !person.contains(blocked));
    Ok(())
}

/// Unblocks the addresses of `account`, which are the user's own.
pub(super) fn unblock_own(state: &mut State, account: &Account) -> CoreResult<()> {
    let mut own = account.own_addresses().into_iter();
    own.try_for_each(|address| unblock(state, &address))
}

/// Whether the conversation is quiet, as [`BlockedSenderRepo`] says.
pub(super) fn is_quiet(state: &State, id: ConversationId) -> CoreResult<bool> {
    if let ConversationKey::Direct { peer } = &state.conversation(id)?.key {
        return Ok(state.blocked.contains(peer));
    }
    let messages = state.messages.iter().filter(|m| m.conversation_id == id);
    let (blocked, others): (Vec<_>, Vec<_>) = messages.partition(|message| {
        message.direction == Direction::Incoming && state.blocked.contains(&message.from.address)
    });
    Ok(!blocked.is_empty() && others.iter().all(|message| message.reaction.is_some()))
}

/// Archives the conversations that are quiet because of the blocked
/// `sender`, or brings them back.
fn set_quiet_archived(state: &mut State, sender: &EmailAddress, archived: bool) -> CoreResult<()> {
    let wrote_in = |id: ConversationId| {
        let mut messages = state.messages.iter();
        messages.any(|m| m.conversation_id == id && m.from.address == *sender)
    };
    let found: Vec<ConversationId> = state
        .conversations
        .iter()
        .filter(|chat| match &chat.key {
            ConversationKey::Direct { peer } => peer == sender,
            ConversationKey::Thread { .. } => wrote_in(chat.id),
        })
        .map(|chat| chat.id)
        .collect();
    for id in found {
        if is_quiet(state, id)? {
            state.conversation_mut(id)?.set_archived(archived);
        }
    }
    Ok(())
}

/// Records the new message `filed` in the conversation `id`.
pub(super) fn record_new(
    state: &mut State,
    id: ConversationId,
    filed: &FiledMessage,
) -> CoreResult<()> {
    let (filing, message) = (&filed.filing, &filed.incoming);
    let is_thread = filing.peer.is_none();
    let outgoing = filing.direction == Direction::Outgoing;
    let blocked = !outgoing && state.blocked.contains(&message.from.address);
    let joined = outgoing && is_thread && is_quiet(state, id)?;
    let mut written = state.messages.iter().filter(|m| m.conversation_id == id);
    let is_first = written.all(|message| message.reaction.is_some());
    let conversation = state.conversation_mut(id)?;
    if blocked {
        if is_thread && is_first {
            conversation.begun_by_blocked();
        }
        let read = message.seen || message.reaction.is_some();
        conversation.record_blocked_message(filing.kind, read, message.date);
        return Ok(());
    }
    if message.reaction.is_some() {
        conversation.record_reaction(filing.direction, filing.kind, message.date);
        return Ok(());
    }
    if joined {
        conversation.no_longer_quiet();
    }
    conversation.record_message(filing.direction, filing.kind, message.seen, message.date);
    Ok(())
}
