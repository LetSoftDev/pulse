//! [`SearchIndex`] over the `messages_fts` table of `pulse-storage`.

use async_trait::async_trait;
use pulse_core::ports::{SearchHit, SearchIndex};
use pulse_core::{CoreResult, Timestamp};
use pulse_storage::{Database, StorageError};
use rusqlite::{Row, params};

use crate::to_match_expression;

/// Column 1 of `messages_fts` is `body_text`; the snippet shows up to 12
/// tokens around the match. The query text only ever reaches SQLite as the
/// bound parameter `?1`.
const SEARCH_SQL: &str = "
    SELECT m.id, m.conversation_id, snippet(messages_fts, 1, '', '', '…', 12), m.date
    FROM messages_fts
    JOIN messages m ON m.seq = messages_fts.rowid
    WHERE messages_fts MATCH ?1
    ORDER BY m.date DESC, m.seq DESC
    LIMIT ?2";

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
    async fn search(&self, query: &str, limit: u32) -> CoreResult<Vec<SearchHit>> {
        let Some(expression) = to_match_expression(query) else {
            return Ok(Vec::new());
        };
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
    Ok(SearchHit {
        message_id: message_id
            .parse()
            .map_err(|_| StorageError::CorruptRow("message id"))?,
        conversation_id: conversation_id
            .parse()
            .map_err(|_| StorageError::CorruptRow("conversation id"))?,
        snippet: row.get(2)?,
        date: Timestamp::from_millis(row.get(3)?),
    })
}
