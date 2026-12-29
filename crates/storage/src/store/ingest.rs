//! The atomic ingest of
//! [`MessageRepo::ingest`](pulse_core::ports::MessageRepo::ingest) on
//! SQLite (spec §4): filing new messages into conversations, recording
//! locations, and the batch's unreadable records and cursor, in the
//! caller's transaction.

use pulse_core::model::{
    Direction, FiledMessage, IngestBatch, IngestOutcome, Message, MessageLocation,
};
use pulse_core::rules::{StoredCopy, apart_from, conversation_title};
use pulse_core::{AccountId, ConversationId, MessageId, Timestamp};
use rusqlite::{Connection, params};

use super::accounts::require_account;
use super::choices::new_conversation;
use super::codec::{address, enum_value, first_row, text};
use super::contacts::upsert_contact;
use super::keys::close_lock;
use super::read_marks::meet_copy;
use super::rows::{find_conversation, insert_message, save_conversation};
use super::sync_state::{forget_unreadable, save_cursor, save_unreadable};
use crate::StorageError;

/// The contract of
/// [`MessageRepo::ingest`](pulse_core::ports::MessageRepo::ingest), inside
/// the caller's transaction.
pub(super) fn ingest(
    conn: &Connection,
    batch: &IngestBatch,
) -> Result<IngestOutcome, StorageError> {
    require_account(conn, batch.account_id)?;
    let mut outcome = IngestOutcome::default();
    for filed in &batch.messages {
        let apart = stored_copy(conn, batch.account_id, &filed.message_id_header)?
            .and_then(|stored| apart_from(&stored, filed));
        let filed = apart.as_ref().unwrap_or(filed);
        let existing = existing_seq(conn, batch.account_id, &filed.message_id_header)?;
        let seq = match existing {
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
            let seen = filed.incoming.seen;
            let new = save_location(conn, batch.account_id, location, seq, seen)?;
            if new && existing.is_some() {
                let changed = meet_copy(conn, batch.account_id, location, seq, seen)?;
                outcome
                    .remarked
                    .extend(changed.filter(|id| !outcome.remarked.contains(id)));
            }
            forget_unreadable(conn, batch.account_id, location)?;
        }
    }
    for unreadable in &batch.unreadable {
        save_unreadable(conn, batch.account_id, unreadable)?;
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

const STORED_COPY_SQL: &str = "\
    SELECT direction, from_address, date, body_text FROM messages
    WHERE account_id = ?1 AND message_id_header = ?2";

/// What is stored under `message_id_header`.
fn stored_copy(
    conn: &Connection,
    account: AccountId,
    message_id_header: &str,
) -> Result<Option<StoredCopy>, StorageError> {
    first_row(
        &mut conn.prepare_cached(STORED_COPY_SQL)?,
        params![account.to_string(), message_id_header],
        |row| {
            Ok(StoredCopy {
                direction: enum_value(&text(row, 0)?, Direction::parse, "direction")?,
                from: address(&text(row, 1)?)?,
                date: Timestamp::from_millis(row.get(2)?),
                body_text: row.get(3)?,
            })
        },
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
        None => new_conversation(
            conn,
            batch.account_id,
            filed.filing.key.clone(),
            conversation_title(&filed.filing, filed.incoming.subject.as_deref()),
            batch.received_at,
        )?,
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
    if message.encryption.is_some() {
        close_lock(conn, conversation.id)?;
    }
    Ok((seq, message.id, conversation.id))
}

const SAVE_LOCATION_SQL: &str = "\
    INSERT OR IGNORE INTO message_locations
        (account_id, folder, uidvalidity, uid, message_seq, server_seen)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6)";

/// Records `location` of message `seq`, where the server's flag is `seen`;
/// whether it was new.
fn save_location(
    conn: &Connection,
    account: AccountId,
    location: &MessageLocation,
    seq: i64,
    seen: bool,
) -> Result<bool, StorageError> {
    let added = conn.prepare_cached(SAVE_LOCATION_SQL)?.execute(params![
        account.to_string(),
        location.folder,
        location.uidvalidity,
        location.uid,
        seq,
        seen
    ])?;
    Ok(added > 0)
}
