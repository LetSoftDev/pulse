//! Filing mail again when the user's addresses change (the contract of
//! [`AccountRepo::update_account`](crate::ports::AccountRepo::update_account)),
//! under the caller's lock.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use super::blocked_senders::is_quiet;
use super::drafts::{replace_draft, take_draft};
use super::state::State;
use crate::model::{Account, ConversationKey, Counted, Message};
use crate::rules::{Filing, Parties, conversation_title, refile};
use crate::{ConversationId, CoreResult, EmailAddress, Mailbox, Timestamp};

/// Where the newest message of a conversation went: its date and place in
/// storage order, then the conversation.
type Heir = ((Timestamp, usize), ConversationId);

/// Files again what names an address that `account` has now and did not have
/// `before`, or the other way round.
pub(super) fn refile_account(
    state: &mut State,
    account: &Account,
    before: &[EmailAddress],
) -> CoreResult<()> {
    let own = account.own_addresses();
    let mut made = BTreeSet::new();
    // The conversations mail moves to or from, and whether each was quiet.
    let mut touched = BTreeMap::new();
    let mut heirs: BTreeMap<ConversationId, Heir> = BTreeMap::new();
    for index in naming(state, account, before) {
        touch(state, state.messages[index].conversation_id, &mut touched)?;
        let message = &mut state.messages[index];
        let filing = refile(message, &own);
        let (left, at) = (message.conversation_id, (message.date, index));
        let subject = message.subject.clone();
        let (moved, encrypted) = (message.id, message.encryption.is_some());
        let id = match &filing {
            Some(filing) => open(state, account, filing, subject.as_deref(), at.0, &mut made),
            None => left,
        };
        touch(state, id, &mut touched)?;
        state.messages[index].conversation_id = id;
        for job in state.outbox.iter_mut().filter(|j| j.message_id == moved) {
            job.conversation_id = id;
        }
        if encrypted {
            state.close_lock(id)?;
        }
        if left != id && heirs.get(&left).is_none_or(|(newest, _)| *newest < at) {
            heirs.insert(left, (at, id));
        }
    }
    let new = made.clone();
    for &id in touched.keys() {
        let messages = state.messages.iter().filter(|m| m.conversation_id == id);
        let counted: Vec<Counted> = messages.map(Counted::from).collect();
        state.conversation_mut(id)?.recount(counted);
    }
    let mut heirs: Vec<(ConversationId, Heir)> = heirs.into_iter().collect();
    heirs.sort_by_key(|(_, (at, _))| *at);
    for (left, (_, heir)) in heirs {
        absorb(state, left, heir, touched[&left], &mut made)?;
    }
    for (left, at) in chats_with_oneself(state, account) {
        let me = Mailbox::new(account.address.clone(), None);
        let heir = open_direct(state, account, &me, at, &mut made);
        // An address of the user's own is not blocked.
        absorb(state, left, heir, false, &mut made)?;
    }
    for (id, was_quiet) in touched {
        settle(state, id, was_quiet, new.contains(&id))?;
    }
    forget_answers(state);
    state.prune_contacts();
    Ok(())
}

/// Notes whether the conversation `id` is quiet before any of its mail moves.
fn touch(
    state: &State,
    id: ConversationId,
    touched: &mut BTreeMap<ConversationId, bool>,
) -> CoreResult<()> {
    if let Entry::Vacant(new) = touched.entry(id) {
        new.insert(is_quiet(state, id)?);
    }
    Ok(())
}

/// The messages of `account` from or to an address that came or went, as
/// indexes in storage order.
fn naming(state: &State, account: &Account, before: &[EmailAddress]) -> Vec<usize> {
    let now = &account.aliases;
    let changed = |address: &EmailAddress| now.contains(address) != before.contains(address);
    let named = |(index, message): (usize, &Message)| {
        let Parties { from, to, cc } = Parties::from(message);
        let mut people = std::iter::once(from).chain(to).chain(cc);
        let named = message.account_id == account.id && people.any(|p| changed(&p.address));
        named.then_some(index)
    };
    state
        .messages
        .iter()
        .enumerate()
        .filter_map(named)
        .collect()
}

/// The conversation of `filing`. One `made` for it is new.
fn open(
    state: &mut State,
    account: &Account,
    filing: &Filing,
    subject: Option<&str>,
    date: Timestamp,
    made: &mut BTreeSet<ConversationId>,
) -> ConversationId {
    if let Some(peer) = &filing.peer {
        return open_direct(state, account, peer, date, made);
    }
    let known = state.conversations.len();
    let title = conversation_title(filing, subject);
    let index = state.conversation_index(account.id, &filing.key, title, date);
    let id = state.conversations[index].id;
    if index == known {
        made.insert(id);
    }
    id
}

/// The chat with `peer`. One that is new takes the name of the person as it
/// becomes known.
fn open_direct(
    state: &mut State,
    account: &Account,
    peer: &Mailbox,
    date: Timestamp,
    made: &mut BTreeSet<ConversationId>,
) -> ConversationId {
    let known = state.conversations.len();
    let key = ConversationKey::Direct {
        peer: peer.address.clone(),
    };
    let title = Some(peer.display_name().to_owned());
    let index = state.conversation_index(account.id, &key, title, date);
    let id = state.conversations[index].id;
    if index == known {
        made.insert(id);
    }
    if made.contains(&id) {
        let peer = Mailbox::new(peer.address.clone(), state.upsert_contact(peer));
        state.conversations[index].update_title_from_peer(&peer);
    }
    id
}

/// Puts a conversation that mail was moved to or from out of sight, if only
/// blocked senders write in it, and brings back one that `was_quiet` and is
/// not any more. A quiet thread that was there before stays where the user
/// has it.
fn settle(state: &mut State, id: ConversationId, was_quiet: bool, is_new: bool) -> CoreResult<()> {
    // It may have been left without messages, and deleted.
    if state.conversation(id).is_err() {
        return Ok(());
    }
    let is_quiet = is_quiet(state, id)?;
    let conversation = state.conversation_mut(id)?;
    if !is_quiet {
        if was_quiet {
            conversation.no_longer_quiet();
        }
    } else if conversation.key.peer().is_some() {
        conversation.set_archived(true);
    } else if is_new {
        conversation.begun_by_blocked();
    }
    Ok(())
}

/// Empty chats with an address that is the user's own by now.
fn chats_with_oneself(state: &State, account: &Account) -> Vec<(ConversationId, Timestamp)> {
    let is_alias = |key: &ConversationKey| key.peer().is_some_and(|p| account.aliases.contains(p));
    state
        .conversations
        .iter()
        .filter(|chat| chat.account_id == account.id && is_alias(&chat.key))
        .map(|chat| (chat.id, chat.created_at))
        .collect()
}

/// Deletes the conversation `left` if it has no messages any more; `heir`
/// takes over the rest; not that it was archived, if it `was_quiet`.
fn absorb(
    state: &mut State,
    left: ConversationId,
    heir: ConversationId,
    was_quiet: bool,
    made: &mut BTreeSet<ConversationId>,
) -> CoreResult<()> {
    if state.messages.iter().any(|m| m.conversation_id == left) {
        return Ok(());
    }
    let mut gone = state.conversation(left)?.clone();
    let is_new = made.remove(&heir);
    if is_new && was_quiet {
        gone.no_longer_quiet();
    }
    state.conversation_mut(heir)?.absorb(&gone, is_new);
    hand_over(state, left, heir);
    Ok(())
}

/// Moves the draft of the conversation `left` to `heir`, after one that is
/// there, and deletes `left`.
pub(super) fn hand_over(state: &mut State, left: ConversationId, heir: ConversationId) {
    let draft_of = |state: &State, id| {
        let mut drafts = state.drafts.iter();
        drafts.find(|draft| draft.conversation_id == id).cloned()
    };
    if let Some(mut draft) = draft_of(state, left) {
        draft.conversation_id = heir;
        if let Some(current) = draft_of(state, heir) {
            draft = current.merged_with(draft);
        }
        take_draft(state, left);
        replace_draft(state, &draft);
    }
    state.conversations.retain(|chat| chat.id != left);
}

/// Drafts, and what was typed for jobs, no longer answer messages that are
/// in another conversation now.
pub(super) fn forget_answers(state: &mut State) {
    let place = |id| {
        let mut messages = state.messages.iter();
        let message = messages.find(|message| Some(message.id) == id)?;
        Some(message.conversation_id)
    };
    for draft in &mut state.drafts {
        if place(draft.reply_to) != Some(draft.conversation_id) {
            draft.reply_to = None;
        }
    }
    for job in &state.outbox {
        if let Some(typed) = state.typed.get_mut(&job.id)
            && place(typed.reply_to) != Some(job.conversation_id)
        {
            typed.reply_to = None;
        }
    }
}
