//! [`MarkRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::State;
use crate::model::{Direction, Mark, Message, MessageFlags, MessageLocation, ServerMark};
use crate::ports::MarkRepo;
use crate::{AccountId, ConversationId, CoreError, CoreResult, MessageId};

#[async_trait]
impl MarkRepo for InMemoryStore {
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
            queue(&mut state, *message, Mark::Read);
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
        queue(&mut state, message, Mark::Read);
        Ok(Some(message))
    }

    async fn set_starred(
        &self,
        id: MessageId,
        starred: bool,
    ) -> CoreResult<Option<ConversationId>> {
        let mut state = self.lock();
        if !state.messages.iter().any(|message| message.id == id) {
            return Err(CoreError::NotFound("message".into()));
        }
        let changed = set_mark(&mut state, id, Mark::Star, starred)?;
        if changed.is_some() {
            queue(&mut state, id, Mark::Star);
        }
        Ok(changed)
    }

    async fn marks_to_push(&self, account: AccountId) -> CoreResult<Vec<ServerMark>> {
        let state = self.lock();
        let mut queued = Vec::new();
        for mark in Mark::ALL {
            let mut marks: Vec<ServerMark> = state
                .locations
                .iter()
                .filter(|(owner, at, _)| {
                    *owner == account && state.pending_marks.contains(&(account, at.clone(), mark))
                })
                .map(|(_, location, message)| ServerMark {
                    location: location.clone(),
                    mark,
                    set: is_set(&state, *message, mark),
                })
                .collect();
            marks.sort_by_cached_key(|mark| {
                let at = mark.location.clone();
                (at.folder, at.uidvalidity, at.uid)
            });
            queued.extend(marks);
        }
        Ok(queued)
    }

    async fn marks_pushed(&self, account: AccountId, marks: &[ServerMark]) -> CoreResult<()> {
        let mut state = self.lock();
        for ServerMark {
            location,
            mark,
            set,
        } in marks
        {
            if message_at(&state, account, location).is_some() {
                let key = (account, location.clone(), *mark);
                state.server_marks.insert(key, *set);
            }
        }
        settle(&mut state, account, marks);
        Ok(())
    }

    async fn marks_refused(&self, account: AccountId, marks: &[ServerMark]) -> CoreResult<()> {
        let mut state = self.lock();
        for ServerMark {
            location,
            mark,
            set,
        } in marks
        {
            if message_at(&state, account, location).is_some() {
                let key = (account, location.clone(), *mark);
                state.server_marks.entry(key).or_insert(!set);
            }
        }
        settle(&mut state, account, marks);
        Ok(())
    }

    async fn apply_server_flags(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
        flags: &[(u32, MessageFlags)],
    ) -> CoreResult<Vec<ConversationId>> {
        let mut state = self.lock();
        let mut changed = Vec::new();
        for (uid, flags) in flags {
            let location = MessageLocation {
                folder: folder.to_owned(),
                uidvalidity,
                uid: *uid,
            };
            let Some(id) = message_at(&state, account, &location) else {
                continue;
            };
            for mark in Mark::ALL {
                let set = mark.is_in(*flags);
                let key = (account, location.clone(), mark);
                let before = state.server_marks.insert(key, set);
                let news = before.map_or(set, |before| before != set);
                if news && !is_queued(&state, id, mark) {
                    push_new(&mut changed, set_mark(&mut state, id, mark, set)?);
                }
            }
        }
        Ok(changed)
    }
}

/// Takes over or answers the flags of a new copy, `at`, of a known message
/// (the rules are on [`MarkRepo`]); returns the conversation if that
/// changed something in it.
pub(super) fn meet_copy(
    state: &mut State,
    account: AccountId,
    at: &MessageLocation,
    message: MessageId,
    flags: MessageFlags,
) -> CoreResult<Option<ConversationId>> {
    let mut changed = None;
    for mark in Mark::ALL {
        let set = mark.is_in(flags);
        let differs = state
            .messages
            .iter()
            .any(|stored| stored.id == message && takes(stored, mark) && has(stored, mark) != set);
        if !differs {
            continue;
        }
        let came_back = mark == Mark::Read
            && state.locations.iter().any(|(owner, other, id)| {
                *id == message
                    && other.folder == at.folder
                    && other.uidvalidity == at.uidvalidity
                    && other.uid < at.uid
                    && state.server_marks.get(&(*owner, other.clone(), mark)) == Some(&true)
            });
        if !is_queued(state, message, mark) && (set || came_back) {
            changed = set_mark(state, message, mark, set)?.or(changed);
        } else {
            state.pending_marks.push((account, at.clone(), mark));
        }
    }
    Ok(changed)
}

/// Whether the server's flag for `mark` counts for `message`: the user's own
/// ones are always read.
fn takes(message: &Message, mark: Mark) -> bool {
    mark == Mark::Star || message.direction == Direction::Incoming
}

fn has(message: &Message, mark: Mark) -> bool {
    match mark {
        Mark::Read => message.seen,
        Mark::Star => message.starred,
    }
}

/// Sets `mark` on a message or takes it off; returns its conversation
/// if that changed anything.
fn set_mark(
    state: &mut State,
    id: MessageId,
    mark: Mark,
    set: bool,
) -> CoreResult<Option<ConversationId>> {
    let Some(message) = state
        .messages
        .iter_mut()
        .find(|message| message.id == id && takes(message, mark) && has(message, mark) != set)
    else {
        return Ok(None);
    };
    let conversation = message.conversation_id;
    match mark {
        Mark::Star => message.starred = set,
        Mark::Read => {
            message.seen = set;
            if message.reaction.is_none() {
                let unread = &mut state.conversation_mut(conversation)?.unread_count;
                *unread = if set {
                    unread.saturating_sub(1)
                } else {
                    *unread + 1
                };
            }
        }
    }
    Ok(Some(conversation))
}

pub(super) fn push_new(list: &mut Vec<ConversationId>, id: Option<ConversationId>) {
    list.extend(id.filter(|id| !list.contains(id)));
}

/// Queues the message's `mark` for each of its server copies.
fn queue(state: &mut State, message: MessageId, mark: Mark) {
    let copies: Vec<(AccountId, MessageLocation, Mark)> = state
        .locations
        .iter()
        .filter(|(_, _, id)| *id == message)
        .map(|(account, location, _)| (*account, location.clone(), mark))
        .collect();
    for copy in copies {
        if !state.pending_marks.contains(&copy) {
            state.pending_marks.push(copy);
        }
    }
}

/// Takes `marks` off the queue, except those whose message was marked the
/// other way since they were read from it.
fn settle(state: &mut State, account: AccountId, marks: &[ServerMark]) {
    for ServerMark {
        location,
        mark,
        set,
    } in marks
    {
        let message = message_at(state, account, location);
        if message.map(|id| is_set(state, id, *mark)) == Some(*set) {
            let settled = (account, location.clone(), *mark);
            state.pending_marks.retain(|queued| *queued != settled);
        }
    }
}

fn is_queued(state: &State, message: MessageId, mark: Mark) -> bool {
    state.locations.iter().any(|(account, location, id)| {
        let copy = (*account, location.clone(), mark);
        *id == message && state.pending_marks.contains(&copy)
    })
}

fn message_at(state: &State, account: AccountId, at: &MessageLocation) -> Option<MessageId> {
    state
        .locations
        .iter()
        .find(|(owner, location, _)| *owner == account && location == at)
        .map(|(_, _, id)| *id)
}

fn is_set(state: &State, id: MessageId, mark: Mark) -> bool {
    state
        .messages
        .iter()
        .any(|message| message.id == id && has(message, mark))
}
