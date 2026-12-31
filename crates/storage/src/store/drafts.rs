//! [`DraftRepo`] on SQLite (ADR 0009).

use async_trait::async_trait;
use pulse_core::model::{Draft, DraftAttachment};
use pulse_core::ports::DraftRepo;
use pulse_core::{BlobId, ConversationId, CoreResult, EmailAddress, Mailbox, Timestamp};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::{address, first_row, mailbox, parse, text, to_i64, to_u64};
use crate::StorageError;

#[async_trait]
impl DraftRepo for SqliteStore {
    async fn draft(&self, conversation: ConversationId) -> CoreResult<Option<Draft>> {
        Ok(self
            .db
            .read(move |conn| load_draft(conn, conversation))
            .await?)
    }

    async fn save_draft(&self, draft: &Draft) -> CoreResult<Vec<BlobId>> {
        let draft = draft.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                check_draft(&transaction, &draft)?;
                let unused = replace_draft(&transaction, &draft)?;
                transaction.commit()?;
                Ok(unused)
            })
            .await?)
    }

    async fn delete_draft(&self, conversation: ConversationId) -> CoreResult<Vec<BlobId>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let blobs = take_draft(&transaction, conversation)?;
                transaction.commit()?;
                Ok(blobs)
            })
            .await?)
    }
}

/// The conversation's draft, if any.
pub(super) fn load_draft(
    conn: &Connection,
    conversation: ConversationId,
) -> Result<Option<Draft>, StorageError> {
    let id = conversation.to_string();
    let Some((account, body_text, reply_to, updated_at, from, unsigned, to)) = first_row(
        &mut conn.prepare_cached(
            "SELECT account_id, body_text, reply_to, updated_at, from_address, unsigned,
                 to_address
             FROM drafts
             WHERE conversation_id = ?1",
        )?,
        [&id],
        |row| {
            Ok((
                text(row, 0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, bool>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        },
    )?
    else {
        return Ok(None);
    };
    Ok(Some(Draft {
        conversation_id: conversation,
        account_id: parse(&account, "account id")?,
        body_text,
        reply_to: reply_to.map(|id| parse(&id, "message id")).transpose()?,
        bcc: bcc(conn, &id)?,
        attachments: attachments(conn, &id)?,
        from: from.map(|from| address(&from)).transpose()?,
        to: to.map(|to| address(&to)).transpose()?,
        unsigned,
        updated_at: Timestamp::from_millis(updated_at),
    }))
}

fn bcc(conn: &Connection, conversation: &str) -> Result<Vec<Mailbox>, StorageError> {
    conn.prepare_cached(
        "SELECT address, name FROM draft_bcc WHERE conversation_id = ?1 ORDER BY position",
    )?
    .query_and_then([conversation], |row| mailbox(&text(row, 0)?, row.get(1)?))?
    .collect()
}

/// The `updated_at` of the conversation's draft, if it has one.
pub(super) fn draft_updated_at(
    conn: &Connection,
    conversation: ConversationId,
) -> Result<Option<Timestamp>, StorageError> {
    first_row(
        &mut conn.prepare_cached("SELECT updated_at FROM drafts WHERE conversation_id = ?1")?,
        [conversation.to_string()],
        |row| Ok(Timestamp::from_millis(row.get(0)?)),
    )
}

fn attachments(
    conn: &Connection,
    conversation: &str,
) -> Result<Vec<DraftAttachment>, StorageError> {
    conn.prepare_cached(
        "SELECT file_name, mime_type, size, blob_id FROM draft_attachments
         WHERE conversation_id = ?1 ORDER BY position",
    )?
    .query_and_then([conversation], |row| {
        Ok(DraftAttachment {
            file_name: row.get(0)?,
            mime_type: row.get(1)?,
            size: to_u64(row.get(2)?, "draft attachment size")?,
            blob: parse(&text(row, 3)?, "blob id")?,
        })
    })?
    .collect()
}

/// The checks of [`DraftRepo::save_draft`].
pub(super) fn check_draft(conn: &Connection, draft: &Draft) -> Result<(), StorageError> {
    let owner: Option<String> = first_row(
        &mut conn.prepare_cached("SELECT account_id FROM conversations WHERE id = ?1")?,
        [draft.conversation_id.to_string()],
        |row| Ok(row.get(0)?),
    )?;
    let owner = owner.ok_or(StorageError::NotFound("conversation"))?;
    if owner != draft.account_id.to_string() {
        return Err(StorageError::InvalidValue(
            "the draft belongs to another account",
        ));
    }
    if let Some(reply_to) = draft.reply_to {
        let found = first_row(
            &mut conn
                .prepare_cached("SELECT 1 FROM messages WHERE id = ?1 AND conversation_id = ?2")?,
            params![reply_to.to_string(), draft.conversation_id.to_string()],
            |_| Ok(()),
        )?;
        if found.is_none() {
            return Err(StorageError::InvalidValue(
                "a draft replies to a message of its own conversation",
            ));
        }
    }
    Ok(())
}

/// Replaces the conversation's draft (an empty one deletes it); returns
/// the blobs only the old draft used.
pub(super) fn replace_draft(conn: &Connection, draft: &Draft) -> Result<Vec<BlobId>, StorageError> {
    let old = take_draft(conn, draft.conversation_id)?;
    if !draft.is_empty() {
        let id = draft.conversation_id.to_string();
        conn.prepare_cached(
            "INSERT INTO drafts (conversation_id, account_id, body_text, reply_to, updated_at,
                 from_address, unsigned, to_address)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            id,
            draft.account_id.to_string(),
            draft.body_text,
            draft.reply_to.map(|id| id.to_string()),
            draft.updated_at.as_millis(),
            draft.from.as_ref().map(EmailAddress::as_str),
            draft.unsigned,
            draft.to.as_ref().map(EmailAddress::as_str),
        ])?;
        let mut insert = conn.prepare_cached(
            "INSERT INTO draft_attachments
                 (conversation_id, position, file_name, mime_type, size, blob_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        let mut insert_bcc = conn.prepare_cached(
            "INSERT INTO draft_bcc (conversation_id, position, address, name)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (position, mailbox) in (0_i64..).zip(&draft.bcc) {
            insert_bcc.execute(params![
                id,
                position,
                mailbox.address.as_str(),
                mailbox.name
            ])?;
        }
        for (position, attachment) in (0_i64..).zip(&draft.attachments) {
            insert.execute(params![
                id,
                position,
                attachment.file_name,
                attachment.mime_type,
                to_i64(attachment.size, "draft attachment size")?,
                attachment.blob.to_string(),
            ])?;
        }
    }
    let kept: Vec<BlobId> = draft.attachments.iter().map(|a| a.blob).collect();
    Ok(old
        .into_iter()
        .filter(|blob| !kept.contains(blob))
        .collect())
}

/// Deletes the conversation's draft; returns its attachment blobs.
pub(super) fn take_draft(
    conn: &Connection,
    conversation: ConversationId,
) -> Result<Vec<BlobId>, StorageError> {
    let id = conversation.to_string();
    let blobs = attachments(conn, &id)?
        .into_iter()
        .map(|attachment| attachment.blob)
        .collect();
    // The attachments go with it (ON DELETE CASCADE).
    conn.prepare_cached("DELETE FROM drafts WHERE conversation_id = ?1")?
        .execute([&id])?;
    Ok(blobs)
}
