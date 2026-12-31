//! [`ReadMarkRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::State;
use crate::model::{Direction, Message, MessageLocation, ReadMark};
use crate::ports::ReadMarkRepo;
use crate::{AccountId, ConversationId, CoreResult, MessageId};

#[async_trait]
impl ReadMarkRepo for InMemoryStore {
    async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>> {
        let mut state = self.lock();
        state.conversation_mut(id)?.unread_count = 0;
        let mut unread: Vec<&mut Message> = state
            .messages
            .iter_mut()
            .filter(|m| m.conversation_id == id && m.direction == Direction::Incoming && !m.seen)
            .collect();
        unread.sort_by_key(|message| message.date);
        let marked: Vec<MessageId> = unread
            .into_iter()
            .map(|message| {
                message.seen = true;
                message.id
            })
            .collect();
        for message in &marked {
            queue(&mut state, *message);
        }
        Ok(marked)
    }

    async fn mark_unread(&self, id: ConversationId) -> CoreResult<Option<MessageId>> {
        let mut state = self.lock();
        state.conversation_mut(id)?;
        // `max_by_key` keeps the last of equal dates: storage order.
        let newest = state
            .messages
            .iter_mut()
            .filter(|m| m.conversation_id == id && m.direction == Direction::Incoming)
            .filter(|m| m.reaction.is_none())
            .max_by_key(|message| message.date);
        let Some(message) = newest.filter(|message| message.seen) else {
            return Ok(None);
        };
        message.seen = false;
        let message = message.id;
        state.conversation_mut(id)?.unread_count += 1;
        queue(&mut state, message);
        Ok(Some(message))
    }

    async fn read_marks_to_push(&self, account: AccountId) -> CoreResult<Vec<ReadMark>> {
        let state = self.lock();
        let mut marks: Vec<ReadMark> = state
            .locations
            .iter()
            .filter(|(owner, location, _)| {
                *owner == account && state.seen_pending.contains(&(account, location.clone()))
            })
            .map(|(_, location, message)| ReadMark {
                location: location.clone(),
                seen: is_seen(&state, *message),
            })
            .collect();
        marks.sort_by(|a, b| {
            let key = |mark: &ReadMark| {
                let at = mark.location.clone();
                (at.folder, at.uidvalidity, at.uid)
            };
            key(a).cmp(&key(b))
        });
        Ok(marks)
    }

    async fn read_marks_pushed(&self, account: AccountId, marks: &[ReadMark]) -> CoreResult<()> {
        let mut state = self.lock();
        for mark in marks {
            let key = (account, mark.location.clone());
            if message_at(&state, account, &mark.location).is_some() {
                state.server_seen.insert(key, mark.seen);
            }
        }
        settle(&mut state, account, marks);
        Ok(())
    }

    async fn read_marks_refused(&self, account: AccountId, marks: &[ReadMark]) -> CoreResult<()> {
        let mut state = self.lock();
        for mark in marks {
            if message_at(&state, account, &mark.location).is_some() {
                state
                    .server_seen
                    .entry((account, mark.location.clone()))
                    .or_insert(!mark.seen);
            }
        }
        settle(&mut state, account, marks);
        Ok(())
    }

    async fn apply_server_seen(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
        flags: &[(u32, bool)],
    ) -> CoreResult<Vec<ConversationId>> {
        let mut state = self.lock();
        let mut changed = Vec::new();
        for (uid, seen) in flags {
            let location = MessageLocation {
                folder: folder.to_owned(),
                uidvalidity,
                uid: *uid,
            };
            let Some(id) = message_at(&state, account, &location) else {
                continue;
            };
            let before = state.server_seen.insert((account, location), *seen);
            let news = before.map_or(*seen, |before| before != *seen);
            if !news || has_queued_mark(&state, id) {
                continue;
            }
            push_new(&mut changed, set_seen(&mut state, id, *seen)?);
        }
        Ok(changed)
    }
}

/// Takes over or answers the flag of a new copy, `at`, of a known message
/// (the rules are on [`ReadMarkRepo`]); returns the conversation if its
/// unread count changed.
pub(super) fn meet_copy(
    state: &mut State,
    account: AccountId,
    at: &MessageLocation,
    message: MessageId,
    seen: bool,
) -> CoreResult<Option<ConversationId>> {
    let differs = state.messages.iter().any(|stored| {
        stored.id == message && stored.direction == Direction::Incoming && stored.seen != seen
    });
    if !differs {
        return Ok(None);
    }
    let came_back = state.locations.iter().any(|(owner, other, id)| {
        *id == message
            && other.folder == at.folder
            && other.uidvalidity == at.uidvalidity
            && other.uid < at.uid
            && state.server_seen.get(&(*owner, other.clone())) == Some(&true)
    });
    if !has_queued_mark(state, message) && (seen || came_back) {
        return set_seen(state, message, seen);
    }
    state.seen_pending.push((account, at.clone()));
    Ok(None)
}

/// Gives an incoming message the state `seen`; returns its conversation
/// if that changed anything.
fn set_seen(state: &mut State, id: MessageId, seen: bool) -> CoreResult<Option<ConversationId>> {
    let Some(message) = state.messages.iter_mut().find(|message| {
        message.id == id && message.direction == Direction::Incoming && message.seen != seen
    }) else {
        return Ok(None);
    };
    message.seen = seen;
    let conversation = message.conversation_id;
    if message.reaction.is_some() {
        return Ok(Some(conversation));
    }
    let unread = &mut state.conversation_mut(conversation)?.unread_count;
    *unread = if seen {
        unread.saturating_sub(1)
    } else {
        *unread + 1
    };
    Ok(Some(conversation))
}

pub(super) fn push_new(list: &mut Vec<ConversationId>, id: Option<ConversationId>) {
    list.extend(id.filter(|id| !list.contains(id)));
}

/// Queues the message's mark for each of its server copies.
fn queue(state: &mut State, message: MessageId) {
    let copies: Vec<(AccountId, MessageLocation)> = state
        .locations
        .iter()
        .filter(|(_, _, id)| *id == message)
        .map(|(account, location, _)| (*account, location.clone()))
        .collect();
    for copy in copies {
        if !state.seen_pending.contains(&copy) {
            state.seen_pending.push(copy);
        }
    }
}

/// Takes `marks` off the queue, except those whose message was marked the
/// other way since they were read from it.
fn settle(state: &mut State, account: AccountId, marks: &[ReadMark]) {
    for mark in marks {
        let current = message_at(state, account, &mark.location).map(|id| is_seen(state, id));
        if current == Some(mark.seen) {
            state
                .seen_pending
                .retain(|(owner, location)| !(*owner == account && *location == mark.location));
        }
    }
}

fn has_queued_mark(state: &State, message: MessageId) -> bool {
    state.locations.iter().any(|(account, location, id)| {
        *id == message && state.seen_pending.contains(&(*account, location.clone()))
    })
}

fn message_at(state: &State, account: AccountId, at: &MessageLocation) -> Option<MessageId> {
    state
        .locations
        .iter()
        .find(|(owner, location, _)| *owner == account && location == at)
        .map(|(_, _, id)| *id)
}

fn is_seen(state: &State, id: MessageId) -> bool {
    state
        .messages
        .iter()
        .any(|message| message.id == id && message.seen)
}
