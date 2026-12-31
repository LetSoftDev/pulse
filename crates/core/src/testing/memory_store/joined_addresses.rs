//! [`JoinedAddressRepo`] of the in-memory store, and what the other ports
//! ask about joined addresses.

use async_trait::async_trait;

use super::InMemoryStore;
use super::blocked_senders::unblock;
use super::refile::{forget_answers, hand_over};
use super::state::State;
use crate::model::{
    Account, Conversation, ConversationKey, Counted, Direction, JoinedAddress, Lock, Message,
    MessageStatus, PendingChoice,
};
use crate::ports::JoinedAddressRepo;
use crate::rules::{self, addresses_of, correspondent, main_address, receiver};
use crate::{AccountId, ConversationId, CoreError, CoreResult, EmailAddress, Mailbox, Timestamp};

#[async_trait]
impl JoinedAddressRepo for InMemoryStore {
    async fn joined_addresses(&self) -> CoreResult<Vec<JoinedAddress>> {
        Ok(self.lock().joined.clone())
    }

    async fn join_addresses(
        &self,
        address: &EmailAddress,
        other: &EmailAddress,
    ) -> CoreResult<Vec<ConversationId>> {
        join(&mut self.lock(), address, other)
    }

    async fn separate_address(&self, address: &EmailAddress) -> CoreResult<Vec<ConversationId>> {
        separate(&mut self.lock(), address)
    }
}

/// Separates the addresses of `account`, which are the user's own.
pub(super) fn separate_own(state: &mut State, account: &Account) -> CoreResult<()> {
    for address in account.own_addresses() {
        separate(state, &address)?;
    }
    Ok(())
}

/// Forgets the joined addresses once there is no account left.
pub(super) fn prune_joined(state: &mut State) {
    if state.accounts.is_empty() {
        state.joined.clear();
    }
}

fn join(
    state: &mut State,
    address: &EmailAddress,
    other: &EmailAddress,
) -> CoreResult<Vec<ConversationId>> {
    let own = |address| state.accounts.iter().any(|account| account.is_own(address));
    if own(address) || own(other) {
        return Err(CoreError::Validation(
            "one of the user's own addresses cannot be joined".into(),
        ));
    }
    let person = addresses_of(&state.joined, address);
    let others = addresses_of(&state.joined, other);
    let (main, left) = (person[0].clone(), others[0].clone());
    if main == left {
        return Ok(Vec::new());
    }
    if state.blocked.contains(&main) != state.blocked.contains(&left) {
        unblock(state, &main)?;
        unblock(state, &left)?;
    }
    let mut changed = Vec::new();
    for account in accounts(state) {
        settle_draft(state, account, &person)?;
        settle_draft(state, account, &others)?;
        changed.extend(join_chats(state, account, &main, &left)?);
        join_choices(state, account, &main, &left);
    }
    state.joined = rules::join_addresses(std::mem::take(&mut state.joined), &main, &left);
    Ok(changed)
}

fn accounts(state: &State) -> Vec<AccountId> {
    let ids = state.accounts.iter().map(|account| account.id);
    ids.filter(|id| !state.deleting.contains(id)).collect()
}

fn direct(peer: &EmailAddress) -> ConversationKey {
    ConversationKey::Direct { peer: peer.clone() }
}

fn chat_with(state: &State, account: AccountId, peer: &EmailAddress) -> Option<Conversation> {
    let mut chats = state.conversations.iter();
    let chat = chats.find(|c| c.account_id == account && c.key.peer() == Some(peer));
    chat.cloned()
}

/// Moves the chat with `left` into the one with `main`.
fn join_chats(
    state: &mut State,
    account: AccountId,
    main: &EmailAddress,
    left: &EmailAddress,
) -> CoreResult<Vec<ConversationId>> {
    let Some(gone) = chat_with(state, account, left) else {
        return Ok(Vec::new());
    };
    let is_new = chat_with(state, account, main).is_none();
    let index = open(state, account, main, gone.created_at);
    let heir = state.conversations[index].id;
    move_messages(state, gone.id, heir, |_| true);
    recount(state, heir)?;
    state.conversations[index].join(&gone, is_new);
    hand_over(state, gone.id, heir);
    Ok(vec![heir, gone.id])
}

/// The index of the chat with `peer`, made if there is none.
fn open(state: &mut State, account: AccountId, peer: &EmailAddress, now: Timestamp) -> usize {
    let name = state.upsert_contact(&Mailbox::new(peer.clone(), None));
    let title = Mailbox::new(peer.clone(), name).display_name().to_owned();
    state.conversation_index(account, &direct(peer), Some(title), now)
}

/// What waits for a chat with `left` waits for one with `main`, or is set on
/// it if it is there.
fn join_choices(state: &mut State, account: AccountId, main: &EmailAddress, left: &EmailAddress) {
    let Some(waiting) = take_choice(state, account, left) else {
        return;
    };
    let mut chats = state.conversations.iter_mut();
    let chat = chats.find(|c| c.account_id == account && c.key.peer() == Some(main));
    if let Some(chat) = chat {
        waiting.join_into(chat);
        return;
    }
    let choice = match take_choice(state, account, main) {
        Some(ours) => ours.joined_with(&waiting),
        None => PendingChoice {
            key: direct(main),
            ..waiting
        },
    };
    state.pending_choices.push(choice);
}

fn take_choice(
    state: &mut State,
    account: AccountId,
    peer: &EmailAddress,
) -> Option<PendingChoice> {
    let mut choices = state.pending_choices.iter();
    let index = choices.position(|c| c.account_id == account && c.key.peer() == Some(peer))?;
    Some(state.pending_choices.remove(index))
}

/// Writes down which address of the `person` the draft of their chat goes
/// to, before that would change.
fn settle_draft(state: &mut State, account: AccountId, person: &[EmailAddress]) -> CoreResult<()> {
    let Some(chat) = chat_with(state, account, &person[0]) else {
        return Ok(());
    };
    let Some(index) = state
        .drafts
        .iter()
        .position(|d| d.conversation_id == chat.id)
    else {
        return Ok(());
    };
    let draft = &state.drafts[index];
    let messages = state
        .messages
        .iter()
        .filter(|m| m.conversation_id == chat.id);
    let answered = match draft.reply_to {
        Some(reply_to) => messages.clone().find(|message| message.id == reply_to),
        // One that did not go out is not what the chat goes on with.
        None => messages
            .filter(|m| m.direction == Direction::Incoming || m.status == MessageStatus::Sent)
            .filter(|m| state.target_of(m).is_none())
            .max_by_key(|message| message.date),
    };
    let to = receiver(person, answered, draft.to.as_ref());
    state.drafts[index].to = to;
    Ok(())
}

fn separate(state: &mut State, address: &EmailAddress) -> CoreResult<Vec<ConversationId>> {
    let person = addresses_of(&state.joined, address);
    if person.len() < 2 {
        return Ok(Vec::new());
    }
    for account in accounts(state) {
        settle_draft(state, account, &person)?;
    }
    state.joined = rules::separate_address(std::mem::take(&mut state.joined), address);
    // The chats stay with the first address; the others leave.
    let leaves = if *address == person[0] {
        main_address(&state.joined, &person[1]).clone()
    } else {
        address.clone()
    };
    let mut changed = Vec::new();
    for account in accounts(state) {
        let locked = is_locked(state, account, &person[0]);
        changed.extend(split_chat(state, account, &person, &leaves)?);
        for peer in [&person[0], &leaves] {
            if locked && !is_locked(state, account, peer) {
                keep_lock(state, account, peer);
            }
        }
    }
    forget_answers(state);
    state.prune_contacts();
    Ok(changed)
}

/// Moves what the chat with the first of the `person`'s addresses has from
/// and to the one that `leaves` into a chat of its own.
fn split_chat(
    state: &mut State,
    account: AccountId,
    person: &[EmailAddress],
    leaves: &EmailAddress,
) -> CoreResult<Vec<ConversationId>> {
    let Some(chat) = chat_with(state, account, &person[0]) else {
        return Ok(Vec::new());
    };
    let joined = state.joined.clone();
    let goes = |address: &EmailAddress| main_address(&joined, address) == leaves;
    let draft = state
        .drafts
        .iter()
        .position(|d| d.conversation_id == chat.id);
    let draft = draft.filter(|index| state.drafts[*index].to.as_ref().is_some_and(goes));
    let moves = |message: &_| correspondent(message, person).is_some_and(goes);
    let mut messages = state
        .messages
        .iter()
        .filter(|m| m.conversation_id == chat.id);
    if draft.is_none() && !messages.any(moves) {
        return Ok(Vec::new());
    }
    let index = open(state, account, leaves, chat.created_at);
    let new = state.conversations[index].id;
    move_messages(state, chat.id, new, moves);
    for id in [new, chat.id] {
        recount(state, id)?;
    }
    state.conversations[index].split_from(&chat);
    if let Some(draft) = draft {
        state.drafts[draft].conversation_id = new;
    }
    let is_empty = !state.messages.iter().any(|m| m.conversation_id == chat.id)
        && !state.drafts.iter().any(|d| d.conversation_id == chat.id);
    if is_empty {
        state.conversations.retain(|c| c.id != chat.id);
    }
    Ok(vec![chat.id, new])
}

fn is_locked(state: &State, account: AccountId, peer: &EmailAddress) -> bool {
    let chat = chat_with(state, account, peer).map(|chat| chat.lock);
    let mut waiting = state.pending_choices.iter();
    let waiting = waiting.find(|c| c.account_id == account && c.key.peer() == Some(peer));
    chat.or(waiting.map(|choice| choice.lock)) == Some(Some(Lock::Closed))
}

/// The lock of a chat with `peer`, if there will be one, is closed.
fn keep_lock(state: &mut State, account: AccountId, peer: &EmailAddress) {
    state
        .pending_choices
        .push(PendingChoice::locked(account, direct(peer)));
}

/// Moves the messages of `from` that `moves` names, and their jobs.
fn move_messages(
    state: &mut State,
    from: ConversationId,
    to: ConversationId,
    moves: impl Fn(&Message) -> bool,
) {
    for message in &mut state.messages {
        if message.conversation_id == from && moves(message) {
            message.conversation_id = to;
            let mut jobs = state.outbox.iter_mut();
            if let Some(job) = jobs.find(|job| job.message_id == message.id) {
                job.conversation_id = to;
            }
        }
    }
}

fn recount(state: &mut State, id: ConversationId) -> CoreResult<()> {
    let messages = state.messages.iter().filter(|m| m.conversation_id == id);
    let counted: Vec<Counted> = messages.map(Counted::from).collect();
    state.conversation_mut(id)?.recount(counted);
    Ok(())
}
