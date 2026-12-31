//! Reactions (ADR 0038). Each is a message; one whose message is in the same
//! conversation is *attached*: shown there, and not on its own.

use std::sync::LazyLock;

use pulse_core::MessageId;
use pulse_core::model::{Direction, Message, Reaction};
use rusqlite::{Connection, params};

use super::codec::id_list;
use super::rows::{MESSAGE_COLUMNS, load_message_details, message_from_row};
use crate::StorageError;

/// SQL: `t` is the message that the message `r` is attached to, which
/// `pulse_core::rules::may_stand_on` has to allow. Walks the
/// unique index over `account_id, message_id_header`.
macro_rules! is_target {
    ($t:literal, $r:literal) => {
        concat!(
            $r,
            ".reaction IS NOT NULL AND ",
            $t,
            ".account_id = ",
            $r,
            ".account_id AND ",
            $t,
            ".message_id_header = ",
            $r,
            ".in_reply_to AND ",
            $t,
            ".conversation_id = ",
            $r,
            ".conversation_id AND ",
            $t,
            ".reaction IS NULL AND CASE WHEN ",
            $r,
            ".encryption IS NULL THEN ",
            $t,
            ".encryption IS NULL ELSE ",
            $r,
            ".encryption = 'signed' END"
        )
    };
}
pub(super) use is_target;

/// SQL: the message `messages`, under its own name, is shown on its own.
macro_rules! stands_alone {
    () => {
        concat!(
            "(messages.reaction IS NULL OR NOT EXISTS (SELECT 1 FROM messages t WHERE ",
            $crate::store::reactions::is_target!("t", "messages"),
            "))"
        )
    };
}
pub(super) use stands_alone;

/// `CROSS JOIN` keeps the order: from each message to its reactions, through
/// `messages_reactions`.
static REACTIONS_TO_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages WHERE seq IN (
             SELECT r.seq FROM messages t CROSS JOIN messages r
             WHERE t.id IN (SELECT value FROM json_each(?1)) AND {})
         ORDER BY date, seq",
        is_target!("t", "r")
    )
});

/// The contract of [`MessageRepo::reactions_to`](pulse_core::ports::MessageRepo::reactions_to).
pub(super) fn reactions_to(
    conn: &Connection,
    ids: &[MessageId],
) -> Result<Vec<Message>, StorageError> {
    let rows = conn
        .prepare_cached(REACTIONS_TO_SQL.as_str())?
        .query_and_then([id_list(ids)], message_from_row)?
        .collect::<Result<Vec<_>, StorageError>>()?;
    let mut found = Vec::with_capacity(rows.len());
    for (seq, mut message) in rows {
        load_message_details(conn, seq, &mut message)?;
        found.push(message);
    }
    Ok(found)
}

/// The contract of [`MessageRepo::own_reactions`](pulse_core::ports::MessageRepo::own_reactions).
/// Reads `messages_reactions` whole: there are few.
pub(super) fn own_reactions(conn: &Connection, limit: u32) -> Result<Vec<Reaction>, StorageError> {
    let rows: Vec<String> = conn
        .prepare_cached(
            "SELECT reaction FROM messages WHERE reaction IS NOT NULL AND direction = ?1
             GROUP BY reaction ORDER BY MAX(date) DESC LIMIT ?2",
        )?
        .query_map(params![Direction::Outgoing.as_str(), limit], |row| {
            row.get(0)
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows
        .iter()
        .filter_map(|text| Reaction::parse(text))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    /// Asked for with every page: it must not read the whole table.
    #[tokio::test]
    async fn reactions_are_found_through_their_index() {
        let db = Database::open_in_memory().unwrap();
        let steps: Vec<String> = db
            .call(|conn| {
                let sql = format!("EXPLAIN QUERY PLAN {}", REACTIONS_TO_SQL.as_str());
                let mut statement = conn.prepare(&sql)?;
                let steps = statement.query_map(["[]"], |row| row.get(3))?;
                Ok(steps.collect::<Result<_, _>>()?)
            })
            .await
            .unwrap();
        let through = |index: &str| steps.iter().any(|step| step.contains(index));
        assert!(through("messages_reactions"), "{steps:?}");
        let scans = |table: &str| steps.iter().any(|step| step == &format!("SCAN {table}"));
        assert!(!["t", "r", "messages"].into_iter().any(scans), "{steps:?}");
    }
}
