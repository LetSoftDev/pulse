//! Reading and writing whole entities. Column lists and the `*_from_row`
//! functions must stay in the same order.

use pulse_core::model::{
    Account, Attachment, AttachmentMeta, AuthMethod, Category, CategorySource, Contact,
    ContentDigest, Conversation, ConversationKey, ConversationStats, Direction, Encryption,
    Endpoint, Lock, Message, MessageKind, MessageStatus, ProviderKind, Reaction, Reminder,
    SecretRef, Security,
};
use pulse_core::{AccountId, ConversationId, MessageId, Timestamp};
use rusqlite::{Connection, Row, params};

use super::codec::{
    address, decode_addresses, decode_references, encode_references, enum_value, first_row,
    mailbox, parse, text, to_i64, to_u64,
};
use super::joined_addresses::person_key;
use crate::StorageError;

pub(super) const ACCOUNT_COLUMNS: &str = "id, address, display_name, provider, imap_host, \
     imap_port, imap_security, smtp_host, smtp_port, smtp_security, auth_kind, auth_secret, \
     history_days, created_at, login, aliases, signature";

pub(super) fn account_from_row(row: &Row<'_>) -> Result<Account, StorageError> {
    Ok(Account {
        id: parse(&text(row, 0)?, "account id")?,
        address: address(&text(row, 1)?)?,
        display_name: row.get(2)?,
        provider: enum_value(&text(row, 3)?, ProviderKind::parse, "provider")?,
        imap: Endpoint {
            host: row.get(4)?,
            port: row.get(5)?,
            security: enum_value(&text(row, 6)?, Security::parse, "security")?,
        },
        smtp: Endpoint {
            host: row.get(7)?,
            port: row.get(8)?,
            security: enum_value(&text(row, 9)?, Security::parse, "security")?,
        },
        auth: AuthMethod::from_parts(&text(row, 10)?, SecretRef::new(text(row, 11)?))
            .ok_or(StorageError::CorruptRow("auth method"))?,
        history_days: row.get(12)?,
        created_at: Timestamp::from_millis(row.get(13)?),
        login: row.get(14)?,
        aliases: decode_addresses(&text(row, 15)?)?,
        signature: row.get(16)?,
    })
}

pub(super) fn contact_from_row(row: &Row<'_>) -> Result<Contact, StorageError> {
    Ok(Contact {
        id: parse(&text(row, 0)?, "contact id")?,
        address: address(&text(row, 1)?)?,
        name: row.get(2)?,
    })
}

/// The reminder in the columns `first` (when) and the next two (set when,
/// came when).
pub(super) fn reminder(row: &Row<'_>, first: usize) -> rusqlite::Result<Option<Reminder>> {
    let at: Option<i64> = row.get(first)?;
    let set_at: Option<i64> = row.get(first + 1)?;
    let came_at: Option<i64> = row.get(first + 2)?;
    Ok(at.zip(set_at).map(|(at, set_at)| Reminder {
        at: Timestamp::from_millis(at),
        set_at: Timestamp::from_millis(set_at),
        came_at: came_at.map(Timestamp::from_millis),
    }))
}

/// The third column of a [`reminder`].
pub(super) fn came_at(reminder: Option<Reminder>) -> Option<i64> {
    reminder?.came_at.map(Timestamp::as_millis)
}

/// The user's choice in the column `at`.
pub(super) fn lock(row: &Row<'_>, at: usize) -> Result<Option<Lock>, StorageError> {
    row.get::<_, Option<String>>(at)?
        .map(|value| enum_value(&value, Lock::parse, "lock"))
        .transpose()
}

/// Columns read into a `Conversation`, by position in `conversation_from_row`.
/// Must change together with `SAVE_CONVERSATION_SQL` (same columns, same
/// order) when a conversation field is added.
pub(super) const CONVERSATION_COLUMNS: &str = "id, account_id, key_kind, key_value, title, \
     category, category_source, archived, created_at, last_message_at, unread_count, \
     message_count, has_direct, user_sent, pinned, muted, \
     remind_at, remind_set_at, remind_came_at, lock";

pub(super) fn conversation_from_row(row: &Row<'_>) -> Result<Conversation, StorageError> {
    Ok(Conversation {
        id: parse(&text(row, 0)?, "conversation id")?,
        account_id: parse(&text(row, 1)?, "account id")?,
        key: ConversationKey::from_parts(&text(row, 2)?, &text(row, 3)?)
            .ok_or(StorageError::CorruptRow("conversation key"))?,
        title: row.get(4)?,
        category: enum_value(&text(row, 5)?, Category::parse, "category")?,
        category_source: enum_value(&text(row, 6)?, CategorySource::parse, "category source")?,
        archived: row.get(7)?,
        pinned: row.get(14)?,
        muted: row.get(15)?,
        reminder: reminder(row, 16)?,
        lock: lock(row, 19)?,
        created_at: Timestamp::from_millis(row.get(8)?),
        last_message_at: row.get::<_, Option<i64>>(9)?.map(Timestamp::from_millis),
        unread_count: row.get(10)?,
        stats: ConversationStats {
            message_count: row.get(11)?,
            has_direct: row.get(12)?,
            user_sent: row.get(13)?,
        },
    })
}

/// Writes every column of `CONVERSATION_COLUMNS`. The two must change
/// together, or a new field is read but never saved (or the other way round).
const SAVE_CONVERSATION_SQL: &str = "\
    INSERT INTO conversations (id, account_id, key_kind, key_value, title, category,
        category_source, archived, created_at, last_message_at, unread_count,
        message_count, has_direct, user_sent, pinned, muted,
        remind_at, remind_set_at, remind_came_at, lock)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
        ?17, ?18, ?19, ?20)
    ON CONFLICT (id) DO UPDATE SET
        title = excluded.title, category = excluded.category,
        category_source = excluded.category_source, archived = excluded.archived,
        last_message_at = excluded.last_message_at, unread_count = excluded.unread_count,
        message_count = excluded.message_count, has_direct = excluded.has_direct,
        user_sent = excluded.user_sent, pinned = excluded.pinned, muted = excluded.muted,
        remind_at = excluded.remind_at, remind_set_at = excluded.remind_set_at,
        remind_came_at = excluded.remind_came_at, lock = excluded.lock";

/// Inserts or updates a conversation. Never use `INSERT OR REPLACE` here:
/// a replace deletes the row first and would cascade-delete its messages.
pub(super) fn save_conversation(conn: &Connection, c: &Conversation) -> Result<(), StorageError> {
    conn.prepare_cached(SAVE_CONVERSATION_SQL)?
        .execute(params![
            c.id.to_string(),
            c.account_id.to_string(),
            c.key.kind_str(),
            c.key.value(),
            c.title,
            c.category.as_str(),
            c.category_source.as_str(),
            c.archived,
            c.created_at.as_millis(),
            c.last_message_at.map(Timestamp::as_millis),
            c.unread_count,
            c.stats.message_count,
            c.stats.has_direct,
            c.stats.user_sent,
            c.pinned,
            c.muted,
            c.reminder.map(|reminder| reminder.at.as_millis()),
            c.reminder.map(|reminder| reminder.set_at.as_millis()),
            came_at(c.reminder),
            c.lock.map(Lock::as_str),
        ])?;
    Ok(())
}

/// The conversation, or `NotFound`.
pub(super) fn load_conversation(
    conn: &Connection,
    id: ConversationId,
) -> Result<Conversation, StorageError> {
    let sql = format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id = ?1");
    first_row(
        &mut conn.prepare_cached(&sql)?,
        [id.to_string()],
        conversation_from_row,
    )?
    .ok_or(StorageError::NotFound("conversation"))
}

/// The conversation of `account` with `key`, if it exists.
pub(super) fn find_conversation(
    conn: &Connection,
    account: AccountId,
    key: &ConversationKey,
) -> Result<Option<Conversation>, StorageError> {
    let key = person_key(conn, key)?;
    let sql = format!(
        "SELECT {CONVERSATION_COLUMNS} FROM conversations
         WHERE account_id = ?1 AND key_kind = ?2 AND key_value = ?3"
    );
    first_row(
        &mut conn.prepare_cached(&sql)?,
        params![account.to_string(), key.kind_str(), key.value()],
        conversation_from_row,
    )
}

pub(super) const MESSAGE_COLUMNS: &str = "seq, id, account_id, conversation_id, message_id_header, \
     in_reply_to, references_list, direction, kind, status, from_address, from_name, date, \
     subject, body_text, quoted_text, body_html, seen, html_omitted, partial, encryption, \
     content_digest, quotable, reaction, starred";

/// A message row without recipients and attachments (see
/// [`load_message_details`]), with its `seq`.
pub(super) fn message_from_row(row: &Row<'_>) -> Result<(i64, Message), StorageError> {
    let references: String = row.get(6)?;
    let message = Message {
        id: parse(&text(row, 1)?, "message id")?,
        account_id: parse(&text(row, 2)?, "account id")?,
        conversation_id: parse(&text(row, 3)?, "conversation id")?,
        message_id_header: row.get(4)?,
        in_reply_to: row.get(5)?,
        references: decode_references(&references),
        direction: enum_value(&text(row, 7)?, Direction::parse, "direction")?,
        kind: enum_value(&text(row, 8)?, MessageKind::parse, "message kind")?,
        status: enum_value(&text(row, 9)?, MessageStatus::parse, "message status")?,
        from: mailbox(&text(row, 10)?, row.get(11)?)?,
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        date: Timestamp::from_millis(row.get(12)?),
        subject: row.get(13)?,
        body_text: row.get(14)?,
        quoted_text: row.get(15)?,
        body_html: row.get(16)?,
        seen: row.get(17)?,
        starred: row.get(24)?,
        html_omitted: row.get(18)?,
        partial: row.get(19)?,
        encryption: row
            .get::<_, Option<String>>(20)?
            .map(|value| enum_value(&value, Encryption::parse, "encryption"))
            .transpose()?,
        content_digest: row
            .get::<_, Option<[u8; 32]>>(21)?
            .map(ContentDigest::from_bytes),
        quotable: row.get(22)?,
        reaction: row
            .get::<_, Option<String>>(23)?
            // One that a newer rule does not know is the text it also has.
            .and_then(|text| Reaction::parse(&text)),
        attachments: Vec::new(),
    };
    Ok((row.get(0)?, message))
}

const SELECT_RECIPIENTS_SQL: &str = "\
    SELECT role, address, name FROM message_recipients
    WHERE message_seq = ?1 ORDER BY role, position";

const SELECT_ATTACHMENTS_SQL: &str = "\
    SELECT id, part_path, file_name, mime_type, size, blob_id FROM attachments
    WHERE message_seq = ?1 ORDER BY position";

const INSERT_RECIPIENT_SQL: &str = "\
    INSERT INTO message_recipients (message_seq, role, position, address, name)
    VALUES (?1, ?2, ?3, ?4, ?5)";

const INSERT_ATTACHMENT_SQL: &str = "\
    INSERT INTO attachments
        (id, message_seq, position, part_path, file_name, mime_type, size, blob_id)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";

/// Fills in recipients and attachments of the message stored at `seq`.
pub(super) fn load_message_details(
    conn: &Connection,
    seq: i64,
    message: &mut Message,
) -> Result<(), StorageError> {
    let mut recipients = conn.prepare_cached(SELECT_RECIPIENTS_SQL)?;
    for row in recipients.query_and_then([seq], |row| -> Result<_, StorageError> {
        Ok((text(row, 0)?, mailbox(&text(row, 1)?, row.get(2)?)?))
    })? {
        let (role, recipient) = row?;
        match role.as_str() {
            "to" => message.to.push(recipient),
            "cc" => message.cc.push(recipient),
            "bcc" => message.bcc.push(recipient),
            _ => return Err(StorageError::CorruptRow("recipient role")),
        }
    }
    let mut attachments = conn.prepare_cached(SELECT_ATTACHMENTS_SQL)?;
    let message_id = message.id;
    message.attachments = attachments
        .query_and_then([seq], |row| attachment_from_row(row, message_id))?
        .collect::<Result<_, _>>()?;
    Ok(())
}

/// An attachment of `message_id` from the columns `id, part_path,
/// file_name, mime_type, size, blob_id`, in that order.
pub(super) fn attachment_from_row(
    row: &Row<'_>,
    message_id: MessageId,
) -> Result<Attachment, StorageError> {
    let blob: Option<String> = row.get(5)?;
    Ok(Attachment {
        id: parse(&text(row, 0)?, "attachment id")?,
        message_id,
        meta: AttachmentMeta {
            part_path: row.get(1)?,
            file_name: row.get(2)?,
            mime_type: row.get(3)?,
            size: to_u64(row.get(4)?, "attachment size")?,
        },
        blob: blob.map(|id| parse(&id, "blob id")).transpose()?,
    })
}

/// Loads a full message by id, or `NotFound`.
pub(super) fn load_message(conn: &Connection, id: MessageId) -> Result<Message, StorageError> {
    let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = ?1");
    let (seq, mut message) = first_row(
        &mut conn.prepare_cached(&sql)?,
        [id.to_string()],
        message_from_row,
    )?
    .ok_or(StorageError::NotFound("message"))?;
    load_message_details(conn, seq, &mut message)?;
    Ok(message)
}

const INSERT_MESSAGE_SQL: &str = "\
    INSERT INTO messages (id, account_id, conversation_id, message_id_header, in_reply_to,
        references_list, direction, kind, status, from_address, from_name, date, subject,
        body_text, quoted_text, body_html, seen, html_omitted, partial, encryption,
        content_digest, quotable, reaction, starred)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
        ?19, ?20, ?21, ?22, ?23, ?24)";

/// Inserts a message with its recipients and attachments; returns its `seq`.
pub(super) fn insert_message(conn: &Connection, m: &Message) -> Result<i64, StorageError> {
    conn.prepare_cached(INSERT_MESSAGE_SQL)?.execute(params![
        m.id.to_string(),
        m.account_id.to_string(),
        m.conversation_id.to_string(),
        m.message_id_header,
        m.in_reply_to,
        encode_references(&m.references)?,
        m.direction.as_str(),
        m.kind.as_str(),
        m.status.as_str(),
        m.from.address.as_str(),
        m.from.name,
        m.date.as_millis(),
        m.subject,
        m.body_text,
        m.quoted_text,
        m.body_html,
        m.seen,
        m.html_omitted,
        m.partial,
        m.encryption.map(Encryption::as_str),
        m.content_digest.as_ref().map(ContentDigest::as_bytes),
        m.quotable,
        m.reaction.as_ref().map(Reaction::text),
        m.starred,
    ])?;
    let seq = conn.last_insert_rowid();
    let mut recipient = conn.prepare_cached(INSERT_RECIPIENT_SQL)?;
    for (role, list) in [("to", &m.to), ("cc", &m.cc), ("bcc", &m.bcc)] {
        for (position, mailbox) in (0_i64..).zip(list) {
            recipient.execute(params![
                seq,
                role,
                position,
                mailbox.address.as_str(),
                mailbox.name
            ])?;
        }
    }
    insert_attachments(conn, seq, &m.attachments)?;
    Ok(seq)
}

/// Inserts the attachments of the message stored at `seq`, which has none.
pub(super) fn insert_attachments(
    conn: &Connection,
    seq: i64,
    attachments: &[Attachment],
) -> Result<(), StorageError> {
    let mut attachment = conn.prepare_cached(INSERT_ATTACHMENT_SQL)?;
    for (position, a) in (0_i64..).zip(attachments) {
        attachment.execute(params![
            a.id.to_string(),
            seq,
            position,
            a.meta.part_path,
            a.meta.file_name,
            a.meta.mime_type,
            to_i64(a.meta.size, "attachment size")?,
            a.blob.map(|blob| blob.to_string()),
        ])?;
    }
    Ok(())
}
