//! [`SearchIndex`] over the `messages_fts` table of `pulse-storage`.

use async_trait::async_trait;
use pulse_core::ports::{SearchHit, SearchIndex};
use pulse_core::{CoreResult, Timestamp};
use pulse_storage::{Database, StorageError};
use rusqlite::{Row, params};

use crate::snippet::restore_snippet;
use crate::to_match_expression;

/// Two steps so the expensive `snippet()` runs only for the returned rows:
/// `top` picks the newest `?2` matches, then the outer query joins the index
/// again to build their snippets. Computing it in a single query would build
/// a snippet for every match before `LIMIT` (seconds for a one-letter query).
/// Column `-1` lets FTS5 pick the best column, so a subject-only match gets a
/// subject snippet. The snippet is built from folded text, so the original
/// subject and body come along to restore the user's spelling
/// ([`restore_snippet`]). The query text only ever reaches SQLite as the
/// bound parameter `?1`.
const SEARCH_SQL: &str = "
    WITH top AS (
        SELECT m.seq, m.id, m.conversation_id, m.date, m.subject, m.body_text
        FROM messages_fts
        JOIN messages m ON m.seq = messages_fts.rowid
        WHERE messages_fts MATCH ?1
        ORDER BY m.date DESC, m.seq DESC
        LIMIT ?2
    )
    SELECT top.id, top.conversation_id, snippet(messages_fts, -1, '', '', '…', 12), top.date,
        top.subject, top.body_text
    FROM top
    JOIN messages_fts ON messages_fts.rowid = top.seq
    WHERE messages_fts MATCH ?1
    ORDER BY top.date DESC, top.seq DESC";

/// The most hits one search returns, whatever `limit` asks for: every hit
/// costs a snippet, so this bounds the work one query can cause.
pub const MAX_RESULTS: u32 = 200;

/// Full-text search over the store's database.
///
/// Searches every account in the database; account-scoped search arrives
/// with milestone 2.
#[derive(Clone, Debug)]
pub struct FtsSearch {
    db: Database,
}

impl FtsSearch {
    /// Searches `db`, which must be the database of the store being indexed.
    #[must_use]
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

#[async_trait]
impl SearchIndex for FtsSearch {
    /// See [`SearchIndex::search`]; `limit` is capped at [`MAX_RESULTS`].
    async fn search(&self, query: &str, limit: u32) -> CoreResult<Vec<SearchHit>> {
        let Some(expression) = to_match_expression(query) else {
            return Ok(Vec::new());
        };
        let limit = limit.min(MAX_RESULTS);
        Ok(self
            .db
            .call(move |conn| {
                conn.prepare_cached(SEARCH_SQL)?
                    .query_and_then(params![expression, i64::from(limit)], hit_from_row)?
                    .collect()
            })
            .await?)
    }
}

fn hit_from_row(row: &Row<'_>) -> Result<SearchHit, StorageError> {
    let message_id: String = row.get(0)?;
    let conversation_id: String = row.get(1)?;
    let snippet: String = row.get(2)?;
    let subject: Option<String> = row.get(4)?;
    let body: String = row.get(5)?;
    Ok(SearchHit {
        message_id: message_id
            .parse()
            .map_err(|_| StorageError::CorruptRow("message id"))?,
        conversation_id: conversation_id
            .parse()
            .map_err(|_| StorageError::CorruptRow("conversation id"))?,
        snippet: restore_snippet(&snippet, &[subject.as_deref(), Some(&body)]),
        date: Timestamp::from_millis(row.get(3)?),
    })
}
