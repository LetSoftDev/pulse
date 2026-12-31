//! [`MessageRepo`] on SQLite. The ingest itself is in `ingest.rs`.

use std::sync::LazyLock;

use async_trait::async_trait;
use pulse_core::model::{
    Attachment, ContentDigest, Direction, DownloadedBlob, Encryption, IngestBatch, IngestOutcome,
    Message, MessageContent, MessageLocation, Reaction,
};
use pulse_core::ports::MessageRepo;
use pulse_core::{AttachmentId, BlobId, ConversationId, CoreResult, MessageId, Timestamp};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::{first_row, id_list, limit, parse, text, to_i64};
use super::ingest::ingest;
use super::keys::close_lock;
use super::reactions::{own_reactions, reactions_to, stands_alone};
use super::rows::{
    MESSAGE_COLUMNS, attachment_from_row, insert_attachments, load_message, load_message_details,
    message_from_row,
};
use crate::StorageError;

/// Conversation order is (date, seq). Two plain queries instead of one with
/// `?2 IS NULL OR …`, so SQLite can range-search `messages_by_conversation`.
static PAGE_NEWEST_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages WHERE conversation_id = ?1 AND {}
         ORDER BY date DESC, seq DESC LIMIT ?2",
        stands_alone!()
    )
});

/// Like [`PAGE_NEWEST_SQL`], but only messages before `?2` in conversation order.
static PAGE_BEFORE_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages
         WHERE conversation_id = ?1
           AND (date, seq) < (SELECT date, seq FROM messages WHERE id = ?2 AND conversation_id = ?1)
           AND {}
         ORDER BY date DESC, seq DESC LIMIT ?3",
        stands_alone!()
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

    async fn has_outgoing(&self, conversation: ConversationId) -> CoreResult<bool> {
        Ok(self
            .db
            .read(move |conn| {
                Ok(conn
                    .prepare_cached(
                        "SELECT EXISTS (SELECT 1 FROM messages
                         WHERE conversation_id = ?1 AND direction = ?2 AND reaction IS NULL)",
                    )?
                    .query_row(
                        params![conversation.to_string(), Direction::Outgoing.as_str()],
                        |row| row.get(0),
                    )?)
            })
            .await?)
    }

    async fn reactions_to(&self, ids: &[MessageId]) -> CoreResult<Vec<Message>> {
        let ids = ids.to_vec();
        Ok(self.db.read(move |conn| reactions_to(conn, &ids)).await?)
    }

    async fn own_reactions(&self, limit: u32) -> CoreResult<Vec<Reaction>> {
        Ok(self.db.read(move |conn| own_reactions(conn, limit)).await?)
    }

    async fn message_ids(&self, conversation: ConversationId) -> CoreResult<Vec<MessageId>> {
        Ok(self
            .db
            .read(move |conn| {
                conn.prepare_cached(
                    "SELECT id FROM messages WHERE conversation_id = ?1 ORDER BY date, seq",
                )?
                .query_and_then([conversation.to_string()], |row| {
                    parse(&text(row, 0)?, "message id")
                })?
                .collect()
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
            .read(move |conn| {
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

    async fn messages(&self, ids: &[MessageId]) -> CoreResult<Vec<Message>> {
        let ids = id_list(ids);
        Ok(self
            .db
            .read(move |conn| {
                let sql = format!(
                    "SELECT {MESSAGE_COLUMNS} FROM messages
                     WHERE id IN (SELECT value FROM json_each(?1))"
                );
                let rows = conn
                    .prepare_cached(&sql)?
                    .query_and_then([ids], message_from_row)?
                    .collect::<Result<Vec<_>, StorageError>>()?;
                // One read on the database thread; the details come from
                // cached statements, as for a page.
                let mut messages = Vec::with_capacity(rows.len());
                for (seq, mut message) in rows {
                    load_message_details(conn, seq, &mut message)?;
                    messages.push(message);
                }
                Ok(messages)
            })
            .await?)
    }

    async fn message(&self, id: MessageId) -> CoreResult<Message> {
        Ok(self.db.read(move |conn| load_message(conn, id)).await?)
    }

    async fn set_message_content(
        &self,
        id: MessageId,
        content: &MessageContent,
    ) -> CoreResult<Vec<BlobId>> {
        let content = content.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let blobs = replace_content(&transaction, id, content)?;
                transaction.commit()?;
                Ok(blobs)
            })
            .await?)
    }

    async fn message_locations(&self, id: MessageId) -> CoreResult<Vec<MessageLocation>> {
        Ok(self
            .db
            .read(move |conn| {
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

    async fn attachment(&self, id: AttachmentId) -> CoreResult<Attachment> {
        Ok(self
            .db
            .read(move |conn| {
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
        blob: Option<DownloadedBlob>,
        now: Timestamp,
    ) -> CoreResult<Option<BlobId>> {
        let bytes = blob.map_or(Ok(0), |blob| to_i64(blob.bytes, "attachment bytes"))?;
        let used_at = blob.map(|_| now.as_millis());
        let blob = blob.map(|blob| blob.blob.to_string());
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
                    "UPDATE attachments SET blob_id = ?2, blob_bytes = ?3, blob_used_at = ?4
                     WHERE id = ?1",
                    params![id.to_string(), blob, bytes, used_at],
                )?;
                transaction.commit()?;
                previous.map(|id| parse(&id, "blob id")).transpose()
            })
            .await?)
    }

    async fn touch_attachment(&self, id: AttachmentId, now: Timestamp) -> CoreResult<()> {
        Ok(self
            .db
            .call(move |conn| {
                let found: Option<i64> = first_row(
                    &mut conn.prepare_cached("SELECT 1 FROM attachments WHERE id = ?1")?,
                    [id.to_string()],
                    |row| Ok(row.get(0)?),
                )?;
                found.ok_or(StorageError::NotFound("attachment"))?;
                conn.execute(
                    "UPDATE attachments SET blob_used_at = ?2
                     WHERE id = ?1 AND blob_id IS NOT NULL",
                    params![id.to_string(), now.as_millis()],
                )?;
                Ok(())
            })
            .await?)
    }

    async fn delete_messages(&self, ids: &[MessageId]) -> CoreResult<Vec<BlobId>> {
        let ids = ids.to_vec();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let blobs = super::deletion::delete_messages(&transaction, &ids)?;
                transaction.commit()?;
                Ok(blobs)
            })
            .await?)
    }
}

/// The columns of `attachment_from_row`, then the message id.
const SELECT_ATTACHMENT_SQL: &str = "\
    SELECT a.id, a.part_path, a.file_name, a.mime_type, a.size, a.blob_id, m.id
    FROM attachments a JOIN messages m ON m.seq = a.message_seq
    WHERE a.id = ?1";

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

/// The contract of [`MessageRepo::set_message_content`], in the caller's
/// transaction. The full-text index follows by its triggers.
fn replace_content(
    conn: &Connection,
    id: MessageId,
    content: MessageContent,
) -> Result<Vec<BlobId>, StorageError> {
    let before = load_message(conn, id)?;
    let seq = message_seq(conn, id)?.ok_or(StorageError::NotFound("message"))?;
    conn.execute(
        "UPDATE messages SET subject = ?2, body_text = ?3, quoted_text = ?4, body_html = ?5,
             html_omitted = ?6, partial = 0, encryption = ?7,
             content_digest = ?8, quotable = ?9, reaction = ?10
         WHERE seq = ?1",
        params![
            seq,
            content.subject,
            content.body_text,
            content.quoted_text,
            content.body_html,
            content.html_omitted,
            content.encryption.map(Encryption::as_str),
            content.digest.as_ref().map(ContentDigest::as_bytes),
            content.quotable,
            content.reaction.as_ref().map(Reaction::text),
        ],
    )?;
    if before.is_unread() && content.reaction.is_some() {
        conn.execute(
            "UPDATE conversations SET unread_count = max(unread_count - 1, 0) WHERE id = ?1",
            [before.conversation_id.to_string()],
        )?;
    }
    conn.execute("DELETE FROM attachments WHERE message_seq = ?1", [seq])?;
    let files = content.attachments.into_iter();
    let files: Vec<_> = files.map(|meta| Attachment::from_meta(meta, id)).collect();
    insert_attachments(conn, seq, &files)?;
    conn.execute(
        "UPDATE conversations SET title = ?2
         WHERE id = ?1 AND key_kind = 'thread' AND title IS ?3",
        params![
            before.conversation_id.to_string(),
            content.subject,
            before.subject
        ],
    )?;
    if content.encryption.is_some() {
        close_lock(conn, before.conversation_id)?;
    }
    let replaced = before.attachments.into_iter();
    Ok(replaced.filter_map(|file| file.blob).collect())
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
