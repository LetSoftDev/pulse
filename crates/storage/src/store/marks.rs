//! [`MarkRepo`] on SQLite (ADR 0016, 0040).

use async_trait::async_trait;
use pulse_core::model::{Mark, MessageFlags, MessageLocation, ServerMark};
use pulse_core::ports::MarkRepo;
use pulse_core::{AccountId, ConversationId, CoreResult, MessageId};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::{first_row, parse, text};
use super::mark_sql;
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

/// Adds `?2` for the message `?3`; a reaction is never counted.
const COUNT_UNREAD_SQL: &str = "\
    UPDATE conversations SET unread_count = max(unread_count + ?2, 0)
    WHERE id = ?1 AND EXISTS (SELECT 1 FROM messages WHERE seq = ?3 AND reaction IS NULL)";

#[async_trait]
impl MarkRepo for SqliteStore {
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
                let newest: Option<(i64, String, bool)> = first_row(
                    &mut transaction.prepare_cached(NEWEST_INCOMING_SQL)?,
                    [id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                let Some((seq, message, true)) = newest else {
                    return Ok(None);
                };
                change(&transaction, seq, &id.to_string(), Mark::Read, false)?;
                transaction.execute(&mark_sql::of(Mark::Read).queue_message, [seq])?;
                transaction.commit()?;
                parse(&message, "message id").map(Some)
            })
            .await?)
    }

    async fn set_starred(
        &self,
        id: MessageId,
        starred: bool,
    ) -> CoreResult<Option<ConversationId>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let found: Option<(i64, String, bool)> = first_row(
                    &mut transaction.prepare_cached(
                        "SELECT seq, conversation_id, starred FROM messages WHERE id = ?1",
                    )?,
                    [id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                let (seq, conversation, was) = found.ok_or(StorageError::NotFound("message"))?;
                if was == starred {
                    return Ok(None);
                }
                let changed = change(&transaction, seq, &conversation, Mark::Star, starred)?;
                transaction.execute(&mark_sql::of(Mark::Star).queue_message, [seq])?;
                transaction.commit()?;
                Ok(Some(changed))
            })
            .await?)
    }

    async fn marks_to_push(&self, account: AccountId) -> CoreResult<Vec<ServerMark>> {
        Ok(self
            .db
            .read(move |conn| {
                let mut queued = Vec::new();
                for mark in Mark::ALL {
                    let mut statement = conn.prepare_cached(&mark_sql::of(mark).queued)?;
                    let marks = statement.query_map([account.to_string()], |row| {
                        Ok(ServerMark {
                            location: MessageLocation {
                                folder: row.get(0)?,
                                uidvalidity: row.get(1)?,
                                uid: row.get(2)?,
                            },
                            mark,
                            set: row.get(3)?,
                        })
                    })?;
                    for mark in marks {
                        queued.push(mark?);
                    }
                }
                Ok(queued)
            })
            .await?)
    }

    async fn marks_pushed(&self, account: AccountId, marks: &[ServerMark]) -> CoreResult<()> {
        let marks = marks.to_vec();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                for mark in &marks {
                    let sql = mark_sql::of(mark.mark);
                    at_location(&transaction, &sql.set_server, account, mark)?;
                    at_location(&transaction, &sql.settle, account, mark)?;
                }
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn marks_refused(&self, account: AccountId, marks: &[ServerMark]) -> CoreResult<()> {
        let marks = marks.to_vec();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                for mark in &marks {
                    let sql = mark_sql::of(mark.mark);
                    at_location(&transaction, &sql.keep_server, account, mark)?;
                    at_location(&transaction, &sql.settle, account, mark)?;
                }
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn apply_server_flags(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
        flags: &[(u32, MessageFlags)],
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
                for (uid, flags) in flags {
                    for mark in Mark::ALL {
                        let heard = ServerMark {
                            location: MessageLocation { uid, ..at.clone() },
                            mark,
                            set: mark.is_in(flags),
                        };
                        if let Some(id) = apply_one(&transaction, account, &heard)?
                            && !changed.contains(&id)
                        {
                            changed.push(id);
                        }
                    }
                }
                transaction.commit()?;
                Ok(changed)
            })
            .await?)
    }
}

/// Runs `sql` with the location (`?1` to `?4`) and state (`?5`) of `mark`.
fn at_location(
    conn: &Connection,
    sql: &str,
    account: AccountId,
    ServerMark { location, set, .. }: &ServerMark,
) -> Result<(), StorageError> {
    conn.prepare_cached(sql)?.execute(params![
        account.to_string(),
        location.folder,
        location.uidvalidity,
        location.uid,
        set
    ])?;
    Ok(())
}

/// Takes over what the server says about one mark at one location; returns
/// the conversation if that changed something in it.
fn apply_one(
    conn: &Connection,
    account: AccountId,
    heard: &ServerMark,
) -> Result<Option<ConversationId>, StorageError> {
    let ServerMark {
        location,
        mark,
        set,
    } = heard;
    let sql = mark_sql::of(*mark);
    let found: Option<(i64, String, bool)> = first_row(
        &mut conn.prepare_cached(&sql.find_changed)?,
        params![
            account.to_string(),
            location.folder,
            location.uidvalidity,
            location.uid,
            set
        ],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((seq, conversation, news)) = found else {
        return Ok(None);
    };
    at_location(conn, &sql.set_server, account, heard)?;
    if !news {
        return Ok(None);
    }
    change(conn, seq, &conversation, *mark, *set).map(Some)
}

/// Takes over or answers the flags of a new copy, `at`, of the known
/// message `seq` (the rules are on [`MarkRepo`]); returns the
/// conversation if that changed something in it.
pub(super) fn meet_copy(
    conn: &Connection,
    account: AccountId,
    at: &MessageLocation,
    seq: i64,
    flags: MessageFlags,
) -> Result<Option<ConversationId>, StorageError> {
    let mut changed = None;
    for mark in Mark::ALL {
        let set = mark.is_in(flags);
        let sql = mark_sql::of(mark);
        let found: Option<(String, bool, bool)> = first_row(
            &mut conn.prepare_cached(&sql.meet_copy)?,
            params![seq, at.folder, at.uidvalidity, at.uid, set],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let Some((conversation, queued, had_flag)) = found else {
            continue;
        };
        let came_back = mark == Mark::Read && had_flag;
        if !queued && (set || came_back) {
            changed = Some(change(conn, seq, &conversation, mark, set)?);
        } else {
            conn.prepare_cached(&sql.queue_copy)?.execute(params![
                account.to_string(),
                at.folder,
                at.uidvalidity,
                at.uid
            ])?;
        }
    }
    Ok(changed)
}

/// Gives message `seq`, in the other state now, the state `set` of `mark`, and
/// counts it if that is about reading; returns its conversation.
fn change(
    conn: &Connection,
    seq: i64,
    conversation: &str,
    mark: Mark,
    set: bool,
) -> Result<ConversationId, StorageError> {
    conn.prepare_cached(&mark_sql::of(mark).set)?
        .execute(params![seq, set])?;
    if mark == Mark::Read {
        let step = if set { -1 } else { 1 };
        conn.prepare_cached(COUNT_UNREAD_SQL)?
            .execute(params![conversation, step, seq])?;
    }
    parse(conversation, "conversation id")
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
