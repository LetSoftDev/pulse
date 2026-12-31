//! Deleting messages ([`MessageRepo::delete_messages`]) and emptied
//! conversations inside the caller's transaction. A message's recipients,
//! attachments, locations (with their queued read marks) and outbox jobs
//! go by `ON DELETE CASCADE`, the search index by its trigger, and drafts'
//! `reply_to` by `SET NULL`.
//!
//! [`MessageRepo::delete_messages`]: pulse_core::ports::MessageRepo::delete_messages

use pulse_core::model::PendingChoice;
use pulse_core::{BlobId, ConversationId, MessageId};
use rusqlite::Connection;

use super::choices::save_pending_choice;
use super::codec::{id_list, parse, text};
use super::contacts::prune_contacts;
use super::drafts::take_draft;
use super::rows::load_conversation;
use crate::StorageError;

const MAY_BE_OUT_SQL: &str = "\
    SELECT 1 FROM outbox_jobs
    WHERE message_id IN (SELECT value FROM json_each(?1))
      AND state IN ('sending', 'uncertain')
    LIMIT 1";

/// The files the messages refer to: downloaded attachments and outbox MIME.
const BLOBS_SQL: &str = "\
    SELECT a.blob_id FROM attachments a JOIN messages m ON m.seq = a.message_seq
    WHERE m.id IN (SELECT value FROM json_each(?1)) AND a.blob_id IS NOT NULL
    UNION ALL
    SELECT mime_blob FROM outbox_jobs
    WHERE message_id IN (SELECT value FROM json_each(?1))";

const CONVERSATIONS_SQL: &str = "\
    SELECT DISTINCT conversation_id FROM messages
    WHERE id IN (SELECT value FROM json_each(?1))";

const DELETE_SQL: &str = "DELETE FROM messages WHERE id IN (SELECT value FROM json_each(?1))";

/// A conversation's counters from its remaining messages. `has_direct`,
/// `user_sent` and the category stay, as after a cancelled send.
const RECOUNT_SQL: &str = "\
    UPDATE conversations SET
        message_count = (SELECT count(*) FROM messages WHERE conversation_id = ?1),
        unread_count = (SELECT count(*) FROM messages
                        WHERE conversation_id = ?1 AND direction = 'in' AND seen = 0
                          AND reaction IS NULL),
        last_message_at = (SELECT max(date) FROM messages WHERE conversation_id = ?1)
    WHERE id = ?1";

/// Deletes `ids` in `conn`'s open transaction; returns their blobs.
pub(super) fn delete_messages(
    conn: &Connection,
    ids: &[MessageId],
) -> Result<Vec<BlobId>, StorageError> {
    let may_be_out = conn
        .prepare_cached(MAY_BE_OUT_SQL)?
        .exists([id_list(ids)])?;
    if may_be_out {
        return Err(StorageError::InvalidValue(
            "a message may already be on its way",
        ));
    }
    remove_messages(conn, ids)
}

/// Deletes `ids` without the send check (an account being deleted, whose
/// workers are stopped); returns their blobs.
pub(super) fn remove_messages(
    conn: &Connection,
    ids: &[MessageId],
) -> Result<Vec<BlobId>, StorageError> {
    let ids = id_list(ids);
    let blobs = conn
        .prepare_cached(BLOBS_SQL)?
        .query_and_then([&ids], |row| parse(&text(row, 0)?, "blob id"))?
        .collect::<Result<Vec<BlobId>, StorageError>>()?;
    let conversations = conn
        .prepare_cached(CONVERSATIONS_SQL)?
        .query_and_then([&ids], |row| text(row, 0))?
        .collect::<Result<Vec<String>, StorageError>>()?;
    conn.execute(DELETE_SQL, [&ids])?;
    for conversation in conversations {
        conn.execute(RECOUNT_SQL, [conversation])?;
    }
    Ok(blobs)
}

const HAS_MESSAGES_SQL: &str = "SELECT 1 FROM messages WHERE conversation_id = ?1 LIMIT 1";

/// Deletes the conversation if it has no messages, with its draft and
/// contact; returns the draft's blobs. What [`PendingChoice::left_by`] says
/// stays for a new one with the same key. `None` while it has messages.
pub(super) fn delete_empty_conversation(
    conn: &Connection,
    id: ConversationId,
) -> Result<Option<Vec<BlobId>>, StorageError> {
    let conversation = load_conversation(conn, id)?;
    if conn
        .prepare_cached(HAS_MESSAGES_SQL)?
        .exists([id.to_string()])?
    {
        return Ok(None);
    }
    let blobs = take_draft(conn, id)?;
    conn.execute("DELETE FROM conversations WHERE id = ?1", [id.to_string()])?;
    prune_contacts(conn)?;
    if let Some(choice) = PendingChoice::left_by(&conversation) {
        save_pending_choice(conn, &choice)?;
    }
    Ok(Some(blobs))
}
