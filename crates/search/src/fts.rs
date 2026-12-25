//! [`SearchIndex`] over the `messages_fts` table of `pulse-storage`.

use std::str::FromStr;

use async_trait::async_trait;
use pulse_core::ports::{SearchHit, SearchIndex, SearchQuery};
use pulse_core::{CoreResult, Timestamp};
use pulse_storage::{Database, StorageError};
use rusqlite::{Row, params};

use crate::snippet::restore_snippet;
use crate::to_match_expression;

/// Three steps, so that only the returned rows cost more than a look:
/// `found` numbers the matches of each conversation, newest first; `top`
/// picks the newest `?2` of them; then the outer query reads their text and
/// joins the index again to build their snippets. A snippet for every match
/// before `LIMIT` would take seconds for a one-letter query, and so would
/// carrying every body through the sort. Column `-1` lets FTS5 pick the best
/// column, so a subject-only match gets a subject snippet.
///
/// `?3` is the account filter (`NULL` for every account), `?4` the
/// conversation filter (`NULL` for every conversation) and `?5` whether only
/// the newest hit of a conversation counts. All sit before `LIMIT ?2`, so it
/// counts only the hits they keep.
///
/// The snippet is built from folded text, so the original
/// subject and body come along to restore the user's spelling
/// ([`restore_snippet`]). The query text only ever reaches SQLite as the
/// bound parameter `?1`.
const SEARCH_SQL: &str = "
    WITH found AS (
        SELECT m.seq, m.date, row_number() OVER (
            PARTITION BY m.conversation_id ORDER BY m.date DESC, m.seq DESC
        ) AS place
        FROM messages_fts
        JOIN messages m ON m.seq = messages_fts.rowid
        JOIN accounts a ON a.id = m.account_id AND a.deleting = 0
        WHERE messages_fts MATCH ?1
            AND (?3 IS NULL OR m.account_id = ?3)
            AND (?4 IS NULL OR m.conversation_id = ?4)
    ),
    top AS (
        SELECT seq FROM found
        WHERE place = 1 OR NOT ?5
        ORDER BY date DESC, seq DESC
        LIMIT ?2
    )
    SELECT m.id, m.conversation_id, m.account_id,
        snippet(messages_fts, -1, '', '', '…', 12), m.date, m.subject, m.body_text
    FROM top
    JOIN messages m ON m.seq = top.seq
    JOIN messages_fts ON messages_fts.rowid = top.seq
    WHERE messages_fts MATCH ?1
    ORDER BY m.date DESC, m.seq DESC";

/// The most hits one search returns, whatever `limit` asks for: every hit
/// costs a snippet, so this bounds the work one query can cause.
pub const MAX_RESULTS: u32 = 200;

/// Full-text search over the store's database.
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
    async fn search(&self, query: &SearchQuery) -> CoreResult<Vec<SearchHit>> {
        let Some(expression) = to_match_expression(&query.text) else {
            return Ok(Vec::new());
        };
        let limit = query.limit.min(MAX_RESULTS);
        let account = query.account.map(|id| id.to_string());
        let conversation = query.conversation.map(|id| id.to_string());
        let newest = query.newest_per_chat;
        Ok(self
            .db
            .read(move |conn| {
                conn.prepare_cached(SEARCH_SQL)?
                    .query_and_then(
                        params![expression, i64::from(limit), account, conversation, newest],
                        hit_from_row,
                    )?
                    .collect()
            })
            .await?)
    }
}

fn hit_from_row(row: &Row<'_>) -> Result<SearchHit, StorageError> {
    let snippet: String = row.get(3)?;
    let subject: Option<String> = row.get(5)?;
    let body: String = row.get(6)?;
    Ok(SearchHit {
        message_id: parse_id(row, 0, "message id")?,
        conversation_id: parse_id(row, 1, "conversation id")?,
        account_id: parse_id(row, 2, "account id")?,
        snippet: restore_snippet(&snippet, &[subject.as_deref(), Some(&body)]),
        date: Timestamp::from_millis(row.get(4)?),
    })
}

/// Reads an id stored as text; a malformed one means a corrupt row.
fn parse_id<T: FromStr>(
    row: &Row<'_>,
    index: usize,
    what: &'static str,
) -> Result<T, StorageError> {
    let text: String = row.get(index)?;
    text.parse().map_err(|_| StorageError::CorruptRow(what))
}
