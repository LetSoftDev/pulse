//! [`MessageRepo`] on SQLite, including the atomic ingest (spec §4).

use std::sync::LazyLock;

use async_trait::async_trait;
use pulse_core::model::{
    Attachment, Conversation, FiledMessage, IngestBatch, IngestOutcome, Message, MessageLocation,
};
use pulse_core::ports::MessageRepo;
use pulse_core::rules::conversation_title;
use pulse_core::{AccountId, AttachmentId, BlobId, ConversationId, CoreResult, MessageId};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::accounts::require_account;
use super::codec::{first_row, limit, parse, text};
use super::contacts::upsert_contact;
use super::rows::{
    MESSAGE_COLUMNS, attachment_from_row, find_conversation, insert_message, load_message,
    load_message_details, message_from_row, save_conversation,
};
use super::sync_state::save_cursor;
use crate::StorageError;

/// Conversation order is (date, seq). Two plain queries instead of one with
/// `?2 IS NULL OR …`, so SQLite can range-search `messages_by_conversation`.
static PAGE_NEWEST_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages WHERE conversation_id = ?1
         ORDER BY date DESC, seq DESC LIMIT ?2"
    )
});

/// Like [`PAGE_NEWEST_SQL`], but only messages before `?2` in conversation order.
static PAGE_BEFORE_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages
         WHERE conversation_id = ?1
           AND (date, seq) < (SELECT date, seq FROM messages WHERE id = ?2 AND conversation_id = ?1)
         ORDER BY date DESC, seq DESC LIMIT ?3"
    )
});

#[async_trait]
impl MessageRepo for SqliteStore {
    async fn ingest(&self, batch: &IngestBatch) -> CoreResult<IngestOutcome> {
        let batch = batch.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let outcome = ingest(&transaction, &batch)?;
                transaction.commit()?;
                Ok(outcome)
            })
            .await?)
    }

    async fn messages_page(
        &self,
        conversation: ConversationId,
        before: Option<MessageId>,
        limit_count: u32,
    ) -> CoreResult<Vec<Message>> {
        Ok(self
            .db
            .call(move |conn| {
                // An unknown `before` makes the sub-select NULL, so the
                // comparison is NULL and the page is empty, as the port requires.
                let rows = page_rows(conn, conversation, before, limit(limit_count))?;
                // At most 200 rows (ConversationService clamps the limit),
                // so loading details per row is fine.
                let mut page = Vec::with_capacity(rows.len());
                for (seq, mut message) in rows.into_iter().rev() {
                    load_message_details(conn, seq, &mut message)?;
                    page.push(message);
                }
                Ok(page)
            })
            .await?)
    }

    async fn message(&self, id: MessageId) -> CoreResult<Message> {
        Ok(self.db.call(move |conn| load_message(conn, id)).await?)
    }

    // [plan:locations-sqlite]
    async fn message_locations(&self, id: MessageId) -> CoreResult<Vec<MessageLocation>> {
        Ok(self
            .db
            .call(move |conn| {
                let seq = message_seq(conn, id)?.ok_or(StorageError::NotFound("message"))?;
                conn.prepare_cached(SELECT_LOCATIONS_SQL)?
                    .query_and_then([seq], |row| {
                        Ok(MessageLocation {
                            folder: row.get(0)?,
                            uidvalidity: row.get(1)?,
                            uid: row.get(2)?,
                        })
                    })?
                    .collect()
            })
            .await?)
    }
    // [/plan:locations-sqlite]

    // [plan:attachment-sqlite]
    async fn attachment(&self, id: AttachmentId) -> CoreResult<Attachment> {
        Ok(self
            .db
            .call(move |conn| {
                first_row(
                    &mut conn.prepare_cached(SELECT_ATTACHMENT_SQL)?,
                    [id.to_string()],
                    |row| attachment_from_row(row, parse(&text(row, 6)?, "message id")?),
                )?
                .ok_or(StorageError::NotFound("attachment"))
            })
            .await?)
    }

    async fn set_attachment_blob(
        &self,
        id: AttachmentId,
        blob: Option<BlobId>,
    ) -> CoreResult<Option<BlobId>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let previous: Option<String> = first_row(
                    &mut transaction
                        .prepare_cached("SELECT blob_id FROM attachments WHERE id = ?1")?,
                    [id.to_string()],
                    |row| Ok(row.get(0)?),
                )?
                .ok_or(StorageError::NotFound("attachment"))?;
                transaction.execute(
                    "UPDATE attachments SET blob_id = ?2 WHERE id = ?1",
                    params![id.to_string(), blob.map(|blob| blob.to_string())],
                )?;
                transaction.commit()?;
                previous.map(|id| parse(&id, "blob id")).transpose()
            })
            .await?)
    }
    // [/plan:attachment-sqlite]
}

// [plan:attachment-sql]
/// The columns of `attachment_from_row`, then the message id.
const SELECT_ATTACHMENT_SQL: &str = "\
    SELECT a.id, a.part_path, a.file_name, a.mime_type, a.size, a.blob_id, m.id
    FROM attachments a JOIN messages m ON m.seq = a.message_seq
    WHERE a.id = ?1";
// [/plan:attachment-sql]

// [plan:locations-sql]
/// Folder names compare as bytes (SQLite's BINARY collation), like Rust's
/// `str` ordering in the in-memory store.
const SELECT_LOCATIONS_SQL: &str = "\
    SELECT folder, uidvalidity, uid FROM message_locations
    WHERE message_seq = ?1 ORDER BY folder, uidvalidity, uid";

/// The storage `seq` of message `id`, if it exists.
fn message_seq(conn: &Connection, id: MessageId) -> Result<Option<i64>, StorageError> {
    first_row(
        &mut conn.prepare_cached("SELECT seq FROM messages WHERE id = ?1")?,
        [id.to_string()],
        |row| Ok(row.get(0)?),
    )
}
// [/plan:locations-sql]

/// The contract of [`MessageRepo::ingest`], inside the caller's transaction.
fn ingest(conn: &Connection, batch: &IngestBatch) -> Result<IngestOutcome, StorageError> {
    require_account(conn, batch.account_id)?;
    let mut outcome = IngestOutcome::default();
    for filed in &batch.messages {
        let seq = match existing_seq(conn, batch.account_id, &filed.message_id_header)? {
            Some(seq) => {
                outcome.duplicates += 1;
                seq
            }
            None => {
                let (seq, message_id, conversation_id) = insert_new(conn, batch, filed)?;
                outcome.inserted.push(message_id);
                if !outcome.conversations.contains(&conversation_id) {
                    outcome.conversations.push(conversation_id);
                }
                seq
            }
        };
        if let Some(location) = &filed.incoming.location {
            save_location(conn, batch.account_id, location, seq)?;
        }
    }
    if let Some(cursor) = &batch.cursor {
        save_cursor(conn, cursor)?;
    }
    Ok(outcome)
}

const EXISTING_SEQ_SQL: &str =
    "SELECT seq FROM messages WHERE account_id = ?1 AND message_id_header = ?2";

pub(super) fn existing_seq(
    conn: &Connection,
    account: AccountId,
    message_id_header: &str,
) -> Result<Option<i64>, StorageError> {
    first_row(
        &mut conn.prepare_cached(EXISTING_SEQ_SQL)?,
        params![account.to_string(), message_id_header],
        |row| Ok(row.get(0)?),
    )
}

/// Files one new message (contact, conversation, row) and returns its
/// `seq`, id and conversation; shared with the outbox.
pub(super) fn insert_new(
    conn: &Connection,
    batch: &IngestBatch,
    filed: &FiledMessage,
) -> Result<(i64, MessageId, ConversationId), StorageError> {
    if let Some(peer) = &filed.filing.peer {
        upsert_contact(conn, peer)?;
    }
    let mut conversation = match find_conversation(conn, batch.account_id, &filed.filing.key)? {
        Some(existing) => existing,
        None => Conversation::new(
            batch.account_id,
            filed.filing.key.clone(),
            conversation_title(&filed.filing, &filed.incoming),
            batch.received_at,
        ),
    };
    if let Some(peer) = &filed.filing.peer {
        conversation.update_title_from_peer(peer);
    }
    let incoming = &filed.incoming;
    conversation.record_message(
        filed.filing.direction,
        filed.filing.kind,
        incoming.seen,
        incoming.date,
    );
    save_conversation(conn, &conversation)?;
    let message = Message::from_filed(filed, batch.account_id, conversation.id);
    let seq = insert_message(conn, &message)?;
    Ok((seq, message.id, conversation.id))
}

const SAVE_LOCATION_SQL: &str = "\
    INSERT OR IGNORE INTO message_locations (account_id, folder, uidvalidity, uid, message_seq)
    VALUES (?1, ?2, ?3, ?4, ?5)";

fn save_location(
    conn: &Connection,
    account: AccountId,
    location: &MessageLocation,
    seq: i64,
) -> Result<(), StorageError> {
    conn.prepare_cached(SAVE_LOCATION_SQL)?.execute(params![
        account.to_string(),
        location.folder,
        location.uidvalidity,
        location.uid,
        seq
    ])?;
    Ok(())
}

fn page_rows(
    conn: &Connection,
    conversation: ConversationId,
    before: Option<MessageId>,
    limit: i64,
) -> Result<Vec<(i64, Message)>, StorageError> {
    let conversation = conversation.to_string();
    match before {
        Some(before) => conn
            .prepare_cached(PAGE_BEFORE_SQL.as_str())?
            .query_and_then(
                params![conversation, before.to_string(), limit],
                message_from_row,
            )?
            .collect(),
        None => conn
            .prepare_cached(PAGE_NEWEST_SQL.as_str())?
            .query_and_then(params![conversation, limit], message_from_row)?
            .collect(),
    }
}
