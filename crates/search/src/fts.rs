//! [`SearchIndex`] over the `messages_fts` table of `pulse-storage`.

use std::str::FromStr;
use std::sync::LazyLock;

use async_trait::async_trait;
use pulse_core::model::Direction;
use pulse_core::ports::{SearchFrom, SearchHit, SearchIndex, SearchQuery};
use pulse_core::{CoreResult, EmailAddress, Mailbox, Timestamp};
use pulse_storage::{Database, StorageError};
use rusqlite::{Row, ToSql};

use crate::snippet::restore_snippet;
use crate::to_match_expression;

/// The statements for one way to find messages.
struct Sql {
    search: String,
    senders: String,
}

/// Those with the words of `:text`. Column `-1` lets FTS5 pick the best
/// column, so a subject-only match gets a subject snippet. The snippet is
/// built from folded text, so the original subject and body
/// come along to restore the user's spelling ([`restore_snippet`]).
static WITH_WORDS: LazyLock<Sql> = LazyLock::new(|| {
    Sql::new(
        "messages_fts JOIN messages m ON m.seq = messages_fts.rowid",
        "messages_fts MATCH :text",
        "JOIN messages_fts ON messages_fts.rowid = top.seq WHERE messages_fts MATCH :text",
        "snippet(messages_fts, -1, '', '', '…', 12)",
    )
});

/// Those with a star, when there are no words to look for (`:text` is
/// `NULL`), each without a snippet. `INDEXED BY`: to have the messages by
/// conversation, SQLite would rather walk all of them.
static STARRED: LazyLock<Sql> = LazyLock::new(|| {
    Sql::new(
        "messages m INDEXED BY messages_starred",
        ":text IS NULL AND m.starred = 1",
        "",
        "NULL",
    )
});

impl Sql {
    /// `tables` and `found` say which messages; reactions are left out (ADR
    /// 0038), and so is what does not pass every filter that is set (the
    /// others are `NULL`, or false for `:with_files` and `:starred`). The
    /// query text only ever reaches SQLite as a bound parameter.
    ///
    /// The search has three steps, so that only the returned rows cost more
    /// than a look: `found` numbers the matches of each conversation, newest
    /// first; `top` picks the newest `:limit` of them, or of the newest ones;
    /// then the outer query reads their text and joins the index again
    /// (`again`) to build their snippets. A snippet for every match before
    /// `LIMIT` would take seconds for a one-letter query, and so would
    /// carrying every body through the sort.
    ///
    /// A sender's name comes from their newest message.
    fn new(tables: &str, found: &str, again: &str, snippet: &str) -> Self {
        let matching = format!(
            "
        FROM {tables}
        JOIN accounts a ON a.id = m.account_id AND a.deleting = 0
        WHERE {found} AND m.reaction IS NULL
            AND (:account IS NULL OR m.account_id = :account)
            AND (:conversation IS NULL OR m.conversation_id = :conversation)
            AND (:direction IS NULL OR m.direction = :direction)
            AND (:sender IS NULL OR m.from_address = :sender)
            AND (:after IS NULL OR m.date >= :after)
            AND (:before IS NULL OR m.date < :before)
            AND (NOT :starred OR m.starred)
            AND (NOT :with_files OR EXISTS
                (SELECT 1 FROM attachments WHERE message_seq = m.seq))"
        );
        Self {
            search: format!(
                "
    WITH found AS (
        SELECT m.seq, m.date, row_number() OVER (
            PARTITION BY m.conversation_id ORDER BY m.date DESC, m.seq DESC
        ) AS place
        {matching}
    ),
    top AS (
        SELECT seq FROM found
        WHERE place = 1 OR NOT :newest_per_chat
        ORDER BY date DESC, seq DESC
        LIMIT :limit
    )
    SELECT m.id, m.conversation_id, m.account_id, {snippet}, m.date, m.subject, m.body_text
    FROM top
    JOIN messages m ON m.seq = top.seq
    {again}
    ORDER BY m.date DESC, m.seq DESC"
            ),
            senders: format!(
                "
    WITH found AS (
        SELECT m.from_address AS address, m.from_name AS name,
            count(*) OVER (PARTITION BY m.from_address) AS messages,
            row_number() OVER (
                PARTITION BY m.from_address ORDER BY m.date DESC, m.seq DESC
            ) AS place
        {matching}
    )
    SELECT address, name FROM found WHERE place = 1
    ORDER BY messages DESC, address
    LIMIT :limit"
            ),
        }
    }
}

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
        let Some(filters) = Filters::new(query) else {
            return Ok(Vec::new());
        };
        let limit = query.limit.min(MAX_RESULTS);
        let newest_per_chat = query.newest_per_chat;
        Ok(self
            .db
            .read(move |conn| {
                let mut params = filters.params();
                params.push((":limit", &limit));
                params.push((":newest_per_chat", &newest_per_chat));
                conn.prepare_cached(&filters.sql().search)?
                    .query_and_then(&*params, hit_from_row)?
                    .collect()
            })
            .await?)
    }

    async fn senders(&self, query: &SearchQuery, limit: u32) -> CoreResult<Vec<Mailbox>> {
        let Some(mut filters) = Filters::new(query) else {
            return Ok(Vec::new());
        };
        (filters.direction, filters.sender) = (Some(Direction::Incoming.as_str()), None);
        let limit = limit.min(MAX_RESULTS);
        Ok(self
            .db
            .read(move |conn| {
                let mut params = filters.params();
                params.push((":limit", &limit));
                conn.prepare_cached(&filters.sql().senders)?
                    .query_and_then(&*params, sender_from_row)?
                    .collect()
            })
            .await?)
    }
}

/// A query as the parameters of [`Sql`].
struct Filters {
    text: Option<String>,
    account: Option<String>,
    conversation: Option<String>,
    direction: Option<&'static str>,
    sender: Option<String>,
    after: Option<i64>,
    before: Option<i64>,
    with_files: bool,
    starred: bool,
}

impl Filters {
    /// `None` when there is nothing to search for.
    fn new(query: &SearchQuery) -> Option<Self> {
        let text = to_match_expression(&query.text);
        if text.is_none() && !query.starred {
            return None;
        }
        let (direction, sender) = match &query.from {
            None => (None, None),
            Some(SearchFrom::Me) => (Some(Direction::Outgoing), None),
            Some(SearchFrom::Sender(address)) => {
                (Some(Direction::Incoming), Some(address.as_str().to_owned()))
            }
        };
        Some(Self {
            text,
            account: query.account.map(|id| id.to_string()),
            conversation: query.conversation.map(|id| id.to_string()),
            direction: direction.map(Direction::as_str),
            sender,
            after: query.after.map(Timestamp::as_millis),
            before: query.before.map(Timestamp::as_millis),
            with_files: query.with_files,
            starred: query.starred,
        })
    }

    fn sql(&self) -> &'static Sql {
        if self.text.is_some() {
            &WITH_WORDS
        } else {
            &STARRED
        }
    }

    fn params(&self) -> Vec<(&'static str, &dyn ToSql)> {
        vec![
            (":text", &self.text),
            (":account", &self.account),
            (":conversation", &self.conversation),
            (":direction", &self.direction),
            (":sender", &self.sender),
            (":after", &self.after),
            (":before", &self.before),
            (":with_files", &self.with_files),
            (":starred", &self.starred),
        ]
    }
}

fn sender_from_row(row: &Row<'_>) -> Result<Mailbox, StorageError> {
    let address: String = row.get(0)?;
    Ok(Mailbox {
        address: EmailAddress::parse(&address)
            .map_err(|_| StorageError::CorruptRow("sender address"))?,
        name: row.get(1)?,
    })
}

fn hit_from_row(row: &Row<'_>) -> Result<SearchHit, StorageError> {
    let snippet: Option<String> = row.get(3)?;
    let subject: Option<String> = row.get(5)?;
    let body: String = row.get(6)?;
    Ok(SearchHit {
        message_id: parse_id(row, 0, "message id")?,
        conversation_id: parse_id(row, 1, "conversation id")?,
        account_id: parse_id(row, 2, "account id")?,
        snippet: match snippet {
            Some(folded) => restore_snippet(&folded, &[subject.as_deref(), Some(&body)]),
            None => SearchHit::start_of(&body, subject.as_deref()),
        },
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Read again at every change of a chat while the user looks at them: a
    /// large mailbox must not make that slow.
    #[tokio::test]
    async fn starred_messages_are_found_through_their_index() {
        let db = Database::open_in_memory().unwrap();
        for sql in [&STARRED.search, &STARRED.senders] {
            let sql = format!("EXPLAIN QUERY PLAN {sql}");
            let steps: Vec<String> = db
                .call(move |conn| {
                    let mut statement = conn.prepare(&sql)?;
                    let unset = vec![rusqlite::types::Null; statement.parameter_count()];
                    let steps =
                        statement.query_map(rusqlite::params_from_iter(unset), |row| row.get(3))?;
                    Ok(steps.collect::<Result<_, _>>()?)
                })
                .await
                .unwrap();
            let scans = steps.iter().filter(|step| step.starts_with("SCAN m "));
            let scans: Vec<_> = scans.collect();
            assert!(!scans.is_empty(), "{steps:?}");
            let through = |step: &&String| step.contains("messages_starred");
            assert!(scans.iter().all(through), "{steps:?}");
        }
    }
}
