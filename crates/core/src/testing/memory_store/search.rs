//! [`SearchIndex`] of the in-memory store: a plain scan with the same
//! matching rules as `pulse-search` (words, prefixes, case, Latin accents
//! and [`fold_for_search`]). Like SQLite, where the index lives in the store's
//! database, the fake searches the store's own messages.

use std::cmp::Reverse;
use std::collections::HashSet;

use async_trait::async_trait;

use super::InMemoryStore;
use super::latin_fold::strip_latin_accent;
use super::state::to_usize;
use crate::model::Message;
use crate::ports::{SearchHit, SearchIndex, SearchQuery};
use crate::rules::fold_for_search;
use crate::{CoreResult, Timestamp};

#[async_trait]
impl SearchIndex for InMemoryStore {
    async fn search(&self, query: &SearchQuery) -> CoreResult<Vec<SearchHit>> {
        let terms = words(&query.text);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let state = self.lock();
        let mut hits: Vec<(Timestamp, usize, SearchHit)> = state
            .messages
            .iter()
            .enumerate()
            .filter(|(_, message)| query.account.is_none_or(|id| id == message.account_id))
            .filter(|(_, message)| {
                query
                    .conversation
                    .is_none_or(|id| id == message.conversation_id)
            })
            .filter(|(_, message)| !state.deleting.contains(&message.account_id))
            .filter_map(|(index, message)| {
                let snippet = snippet(message, &terms)?;
                let hit = SearchHit {
                    message_id: message.id,
                    conversation_id: message.conversation_id,
                    account_id: message.account_id,
                    snippet,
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
/// subject or body; `None` when the message does not match.
fn snippet(message: &Message, terms: &[String]) -> Option<String> {
    let subject = message.subject.as_deref().unwrap_or_default();
    let columns = [message.body_text.as_str(), subject];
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
