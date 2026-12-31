//! [`SearchIndex`] of the in-memory store: a plain scan with the same
//! matching rules as `pulse-search` (words, prefixes, case, Latin accents
//! and [`fold_for_search`]). Like SQLite, where the index lives in the store's
//! database, the fake searches the store's own messages.

use std::cmp::Reverse;
use std::collections::HashSet;

use async_trait::async_trait;

use super::InMemoryStore;
use super::latin_fold::strip_latin_accent;
use super::state::{State, to_usize};
use crate::model::{Direction, Message};
use crate::ports::{SearchFrom, SearchHit, SearchIndex, SearchQuery};
use crate::rules::fold_for_search;
use crate::{CoreResult, Mailbox, Timestamp};

#[async_trait]
impl SearchIndex for InMemoryStore {
    async fn search(&self, query: &SearchQuery) -> CoreResult<Vec<SearchHit>> {
        let terms = words(&query.text);
        let mut hits: Vec<(Timestamp, usize, SearchHit)> = matching(&self.lock(), query)
            .filter_map(|(index, message)| {
                let hit = SearchHit {
                    message_id: message.id,
                    conversation_id: message.conversation_id,
                    account_id: message.account_id,
                    snippet: snippet(message, &terms, query)?,
                    date: message.date,
                };
                Some((message.date, index, hit))
            })
            .collect();
        // Newest first; storage order breaks ties, like `seq` in SQLite.
        hits.sort_by_key(|hit| Reverse((hit.0, hit.1)));
        if query.newest_per_chat {
            let mut seen = HashSet::new();
            hits.retain(|(_, _, hit)| seen.insert(hit.conversation_id));
        }
        hits.truncate(to_usize(query.limit));
        Ok(hits.into_iter().map(|(_, _, hit)| hit).collect())
    }

    async fn senders(&self, query: &SearchQuery, limit: u32) -> CoreResult<Vec<Mailbox>> {
        let query = SearchQuery {
            from: None,
            ..query.clone()
        };
        let state = self.lock();
        let mut found: Vec<_> = matching(&state, &query)
            .filter(|(_, message)| message.direction == Direction::Incoming)
            .collect();
        found.sort_by_key(|(index, message)| Reverse((message.date, *index)));
        let mut senders: Vec<(u32, Mailbox)> = Vec::new();
        for (_, message) in found {
            let known = senders
                .iter_mut()
                .find(|(_, sender)| sender.address == message.from.address);
            match known {
                Some((count, _)) => *count += 1,
                None => senders.push((1, message.from.clone())),
            }
        }
        senders.sort_by(|(a, one), (b, other)| {
            let by_address = one.address.as_str().cmp(other.address.as_str());
            b.cmp(a).then(by_address)
        });
        senders.truncate(to_usize(limit));
        Ok(senders.into_iter().map(|(_, sender)| sender).collect())
    }
}

/// The messages `query` matches, with their storage order.
fn matching<'a>(
    state: &'a State,
    query: &'a SearchQuery,
) -> impl Iterator<Item = (usize, &'a Message)> {
    let terms = words(&query.text);
    state
        .messages
        .iter()
        .enumerate()
        .filter(|(_, message)| !state.deleting.contains(&message.account_id))
        .filter(|(_, message)| passes(message, query))
        .filter(move |(_, message)| snippet(message, &terms, query).is_some())
}

/// Whether `message` passes every filter of `query`.
fn passes(message: &Message, query: &SearchQuery) -> bool {
    let by_author = match &query.from {
        None => true,
        Some(SearchFrom::Me) => message.direction == Direction::Outgoing,
        Some(SearchFrom::Sender(address)) => {
            message.direction == Direction::Incoming && message.from.address == *address
        }
    };
    by_author
        && message.reaction.is_none()
        && query.account.is_none_or(|id| id == message.account_id)
        && query
            .conversation
            .is_none_or(|id| id == message.conversation_id)
        && query.after.is_none_or(|after| message.date >= after)
        && query.before.is_none_or(|before| message.date < before)
        && (!query.with_files || !message.attachments.is_empty())
        && (!query.starred || message.starred)
}

/// Lowercased, folded words without Latin accents: what both the index and
/// the query compare.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            fold_for_search(&word.to_lowercase())
                .chars()
                .map(strip_latin_accent)
                .collect()
        })
        .collect()
}

/// The column to show when every term is a prefix of a word in the
/// subject or body; `None` when the message does not match. Without terms
/// only a query for the starred messages finds any.
fn snippet(message: &Message, terms: &[String], query: &SearchQuery) -> Option<String> {
    let subject = message.subject.as_deref().unwrap_or_default();
    let columns = [message.body_text.as_str(), subject];
    if terms.is_empty() {
        let start = || SearchHit::start_of(&message.body_text, message.subject.as_deref());
        return query.starred.then(start);
    }
    let found: Vec<String> = columns.iter().flat_map(|column| words(column)).collect();
    let all_match = terms
        .iter()
        .all(|term| found.iter().any(|word| word.starts_with(term.as_str())));
    if !all_match {
        return None;
    }
    let first = terms.first()?;
    columns
        .iter()
        .find(|column| {
            words(column)
                .iter()
                .any(|word| word.starts_with(first.as_str()))
        })
        .map(|column| (*column).to_owned())
}
