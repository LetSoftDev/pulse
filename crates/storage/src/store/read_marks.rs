//! [`ReadMarkRepo`] on SQLite (ADR 0016). `message_locations` holds, for
//! every server copy, whether its mark waits to be pushed
//! (`seen_pending`; the mark itself is the message's `seen`) and the flag
//! the server last had there (`server_seen`, `NULL` if not known).

use async_trait::async_trait;
use pulse_core::model::{MessageLocation, ReadMark};
use pulse_core::ports::ReadMarkRepo;
use pulse_core::{AccountId, ConversationId, CoreResult, MessageId};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::{first_row, parse, text};
use super::rows::load_conversation;
use crate::StorageError;

/// Unread incoming messages, oldest first.
const SELECT_UNREAD_SQL: &str = "\
    SELECT id FROM messages
    WHERE conversation_id = ?1 AND direction = 'in' AND seen = 0
    ORDER BY date, seq";

/// Queues the marks of the messages [`MARK_ALL_SEEN_SQL`] is about to
/// mark; runs first, while they are unread.
const QUEUE_ALL_SQL: &str = "\
    UPDATE message_locations SET seen_pending = 1
    WHERE message_seq IN (
        SELECT seq FROM messages
        WHERE conversation_id = ?1 AND direction = 'in' AND seen = 0)";

const MARK_ALL_SEEN_SQL: &str = "\
    UPDATE messages SET seen = 1
    WHERE conversation_id = ?1 AND direction = 'in' AND seen = 0";

const RESET_UNREAD_SQL: &str = "UPDATE conversations SET unread_count = 0 WHERE id = ?1";

const NEWEST_INCOMING_SQL: &str = "\
    SELECT seq, id, seen FROM messages
    WHERE conversation_id = ?1 AND direction = 'in' AND reaction IS NULL
    ORDER BY date DESC, seq DESC LIMIT 1";

const QUEUE_ONE_SQL: &str = "UPDATE message_locations SET seen_pending = 1 WHERE message_seq = ?1";

/// `INDEXED BY`: for the `ORDER BY`, SQLite would rather walk every
/// location of the account, on every sync pass.
const SELECT_QUEUED_SQL: &str = "\
    SELECT l.folder, l.uidvalidity, l.uid, m.seen
    FROM message_locations l INDEXED BY message_locations_seen_pending
    JOIN messages m ON m.seq = l.message_seq
    WHERE l.account_id = ?1 AND l.seen_pending = 1
    ORDER BY l.folder, l.uidvalidity, l.uid";

/// Takes the mark `?5` at a location off the queue, unless the message
/// was marked the other way since.
const SETTLE_SQL: &str = "\
    UPDATE message_locations SET seen_pending = 0
    WHERE account_id = ?1 AND folder = ?2 AND uidvalidity = ?3 AND uid = ?4
      AND (SELECT seen FROM messages WHERE seq = message_seq) = ?5";

const SET_SERVER_SEEN_SQL: &str = "\
    UPDATE message_locations SET server_seen = ?5
    WHERE account_id = ?1 AND folder = ?2 AND uidvalidity = ?3 AND uid = ?4";

/// A refused mark `?5`: the server keeps the flag it had. Where that was
/// not known, it is the other one, or there was nothing to refuse.
const KEEP_SERVER_SEEN_SQL: &str = "\
    UPDATE message_locations SET server_seen = COALESCE(server_seen, NOT ?5)
    WHERE account_id = ?1 AND folder = ?2 AND uidvalidity = ?3 AND uid = ?4";

/// For a new copy at `?2` to `?4` of the known message `?1`, whose flag
/// there is `?5`: its conversation, whether a mark of it waits, and
/// whether its folder has an older copy last known as read. No row if the
/// flag is the message's state here, or it is an outgoing message.
const MEET_COPY_SQL: &str = "\
    SELECT m.conversation_id,
           EXISTS (SELECT 1 FROM message_locations q
                   WHERE q.message_seq = m.seq AND q.seen_pending = 1),
           EXISTS (SELECT 1 FROM message_locations o
                   WHERE o.message_seq = m.seq AND o.folder = ?2 AND o.uidvalidity = ?3
                     AND o.uid < ?4 AND o.server_seen = 1)
    FROM messages m WHERE m.seq = ?1 AND m.direction = 'in' AND m.seen <> ?5";

/// Queues the mark of one copy.
const QUEUE_COPY_SQL: &str = "\
    UPDATE message_locations SET seen_pending = 1
    WHERE account_id = ?1 AND folder = ?2 AND uidvalidity = ?3 AND uid = ?4";

/// The message at a location, and whether the server's flag `?5` there is
/// news: it differs from the last one (or it is the first one, and says
/// read), the message is an incoming one in the other state, and no mark
/// of it waits to be pushed. No row: the flag is what is stored already,
/// or nothing is stored there.
const FIND_CHANGED_SQL: &str = "\
    SELECT m.seq, m.conversation_id,
           (l.server_seen IS NOT NULL OR ?5 = 1) AND m.direction = 'in' AND m.seen <> ?5
           AND NOT EXISTS (SELECT 1 FROM message_locations q
                           WHERE q.message_seq = m.seq AND q.seen_pending = 1)
    FROM message_locations l JOIN messages m ON m.seq = l.message_seq
    WHERE l.account_id = ?1 AND l.folder = ?2 AND l.uidvalidity = ?3 AND l.uid = ?4
      AND l.server_seen IS NOT ?5";

const SET_SEEN_SQL: &str = "UPDATE messages SET seen = ?2 WHERE seq = ?1";

/// Adds `?2` for the message `?3`; a reaction is never counted.
const COUNT_UNREAD_SQL: &str = "\
    UPDATE conversations SET unread_count = max(unread_count + ?2, 0)
    WHERE id = ?1 AND EXISTS (SELECT 1 FROM messages WHERE seq = ?3 AND reaction IS NULL)";

#[async_trait]
impl ReadMarkRepo for SqliteStore {
    async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                load_conversation(&transaction, id)?;
                let id = id.to_string();
                let unread: Vec<MessageId> = transaction
                    .prepare_cached(SELECT_UNREAD_SQL)?
                    .query_and_then([&id], |row| parse(&text(row, 0)?, "message id"))?
                    .collect::<Result<_, StorageError>>()?;
                transaction.execute(QUEUE_ALL_SQL, [&id])?;
                transaction.execute(MARK_ALL_SEEN_SQL, [&id])?;
                transaction.execute(RESET_UNREAD_SQL, [&id])?;
                transaction.commit()?;
                Ok(unread)
            })
            .await?)
    }

    async fn mark_unread(&self, id: ConversationId) -> CoreResult<Option<MessageId>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                load_conversation(&transaction, id)?;
                let id = id.to_string();
                let newest: Option<(i64, String, bool)> = first_row(
                    &mut transaction.prepare_cached(NEWEST_INCOMING_SQL)?,
                    [&id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                let Some((seq, message, true)) = newest else {
                    return Ok(None);
                };
                transaction.execute(SET_SEEN_SQL, params![seq, false])?;
                transaction.execute(QUEUE_ONE_SQL, [seq])?;
                transaction.execute(COUNT_UNREAD_SQL, params![id, 1, seq])?;
                transaction.commit()?;
                parse(&message, "message id").map(Some)
            })
            .await?)
    }

    async fn read_marks_to_push(&self, account: AccountId) -> CoreResult<Vec<ReadMark>> {
        Ok(self
            .db
            .read(move |conn| {
                conn.prepare_cached(SELECT_QUEUED_SQL)?
                    .query_map([account.to_string()], |row| {
                        Ok(ReadMark {
                            location: MessageLocation {
                                folder: row.get(0)?,
                                uidvalidity: row.get(1)?,
                                uid: row.get(2)?,
                            },
                            seen: row.get(3)?,
                        })
                    })?
                    .collect::<Result<_, _>>()
                    .map_err(StorageError::from)
            })
            .await?)
    }

    async fn read_marks_pushed(&self, account: AccountId, marks: &[ReadMark]) -> CoreResult<()> {
        let marks = marks.to_vec();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                for_each_mark(&transaction, SET_SERVER_SEEN_SQL, account, &marks)?;
                for_each_mark(&transaction, SETTLE_SQL, account, &marks)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn read_marks_refused(&self, account: AccountId, marks: &[ReadMark]) -> CoreResult<()> {
        let marks = marks.to_vec();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                for_each_mark(&transaction, KEEP_SERVER_SEEN_SQL, account, &marks)?;
                for_each_mark(&transaction, SETTLE_SQL, account, &marks)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn apply_server_seen(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
        flags: &[(u32, bool)],
    ) -> CoreResult<Vec<ConversationId>> {
        let flags = flags.to_vec();
        let at = MessageLocation {
            folder: folder.to_owned(),
            uidvalidity,
            uid: 0,
        };
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let mut changed = Vec::new();
                for (uid, seen) in flags {
                    let location = MessageLocation { uid, ..at.clone() };
                    let mark = ReadMark { location, seen };
                    if let Some(id) = apply_one(&transaction, account, &mark)?
                        && !changed.contains(&id)
                    {
                        changed.push(id);
                    }
                }
                transaction.commit()?;
                Ok(changed)
            })
            .await?)
    }
}

/// Runs `sql` with the location (`?1` to `?4`) and state (`?5`) of each
/// mark.
fn for_each_mark(
    conn: &Connection,
    sql: &str,
    account: AccountId,
    marks: &[ReadMark],
) -> Result<(), StorageError> {
    let account = account.to_string();
    let mut statement = conn.prepare_cached(sql)?;
    for ReadMark { location, seen } in marks {
        statement.execute(params![
            account,
            location.folder,
            location.uidvalidity,
            location.uid,
            seen
        ])?;
    }
    Ok(())
}

/// Takes over what the server has at one location; returns the
/// conversation if its unread count changed.
fn apply_one(
    conn: &Connection,
    account: AccountId,
    mark: &ReadMark,
) -> Result<Option<ConversationId>, StorageError> {
    let ReadMark { location, seen } = mark;
    let found: Option<(i64, String, bool)> = first_row(
        &mut conn.prepare_cached(FIND_CHANGED_SQL)?,
        params![
            account.to_string(),
            location.folder,
            location.uidvalidity,
            location.uid,
            seen
        ],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((seq, conversation, news)) = found else {
        return Ok(None);
    };
    for_each_mark(
        conn,
        SET_SERVER_SEEN_SQL,
        account,
        std::slice::from_ref(mark),
    )?;
    if !news {
        return Ok(None);
    }
    change_seen(conn, seq, &conversation, *seen).map(Some)
}

/// Takes over or answers the flag of a new copy, `at`, of the known
/// message `seq` (the rules are on [`ReadMarkRepo`]); returns the
/// conversation if its unread count changed.
pub(super) fn meet_copy(
    conn: &Connection,
    account: AccountId,
    at: &MessageLocation,
    seq: i64,
    seen: bool,
) -> Result<Option<ConversationId>, StorageError> {
    let found: Option<(String, bool, bool)> = first_row(
        &mut conn.prepare_cached(MEET_COPY_SQL)?,
        params![seq, at.folder, at.uidvalidity, at.uid, seen],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((conversation, queued, came_back)) = found else {
        return Ok(None);
    };
    if !queued && (seen || came_back) {
        return change_seen(conn, seq, &conversation, seen).map(Some);
    }
    conn.prepare_cached(QUEUE_COPY_SQL)?.execute(params![
        account.to_string(),
        at.folder,
        at.uidvalidity,
        at.uid
    ])?;
    Ok(None)
}

/// Gives message `seq`, in the other state now, the state `seen` and
/// counts it; returns its conversation.
fn change_seen(
    conn: &Connection,
    seq: i64,
    conversation: &str,
    seen: bool,
) -> Result<ConversationId, StorageError> {
    conn.prepare_cached(SET_SEEN_SQL)?
        .execute(params![seq, seen])?;
    let step = if seen { -1 } else { 1 };
    conn.prepare_cached(COUNT_UNREAD_SQL)?
        .execute(params![conversation, step, seq])?;
    parse(conversation, "conversation id")
}

#[cfg(test)]
#[path = "read_marks_tests.rs"]
mod tests;
