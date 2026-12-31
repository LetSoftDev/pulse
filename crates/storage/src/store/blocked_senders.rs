//! [`BlockedSenderRepo`] on SQLite, and what the other ports ask about
//! blocked senders.

use async_trait::async_trait;
use pulse_core::model::{Account, Conversation, Direction, FiledMessage};
use pulse_core::ports::BlockedSenderRepo;
use pulse_core::{ConversationId, CoreResult, EmailAddress};
use rusqlite::Connection;

use super::SqliteStore;
use super::codec::{address, parse, text};
use super::joined_addresses::person;
use super::rows::{load_conversation, save_conversation};
use crate::StorageError;

#[async_trait]
impl BlockedSenderRepo for SqliteStore {
    async fn blocked_senders(&self) -> CoreResult<Vec<EmailAddress>> {
        Ok(self.db.read(all).await?)
    }

    async fn block_sender(&self, sender: &EmailAddress) -> CoreResult<()> {
        let sender = sender.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let person = person(&transaction, &sender)?;
                for address in &person {
                    insert_blocked(&transaction, address)?;
                }
                for address in &person {
                    set_quiet_archived(&transaction, address, true)?;
                }
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn unblock_sender(&self, sender: &EmailAddress) -> CoreResult<()> {
        let sender = sender.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                unblock(&transaction, &sender)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }
}

/// Unblocks the person with the address `sender`, whose addresses are all
/// blocked or none is.
pub(super) fn unblock(conn: &Connection, sender: &EmailAddress) -> Result<(), StorageError> {
    if !is_blocked(conn, sender)? {
        return Ok(());
    }
    let person = person(conn, sender)?;
    // First, while it still says which ones are quiet.
    for address in &person {
        set_quiet_archived(conn, address, false)?;
    }
    let mut delete = conn.prepare_cached("DELETE FROM blocked_senders WHERE address = ?1")?;
    for address in &person {
        delete.execute([address.as_str()])?;
    }
    Ok(())
}

/// Unblocks the addresses of `account`, which are the user's own; in the
/// caller's transaction.
pub(super) fn unblock_own(conn: &Connection, account: &Account) -> Result<(), StorageError> {
    let mut own = account.own_addresses().into_iter();
    own.try_for_each(|address| unblock(conn, &address))
}

/// Every blocked address, in order.
pub(super) fn all(conn: &Connection) -> Result<Vec<EmailAddress>, StorageError> {
    conn.prepare_cached("SELECT address FROM blocked_senders ORDER BY address")?
        .query_and_then([], |row| address(&text(row, 0)?))?
        .collect()
}

/// Blocks `sender` for the mail to come; stored conversations stay.
pub(super) fn insert_blocked(conn: &Connection, sender: &EmailAddress) -> Result<(), StorageError> {
    conn.prepare_cached("INSERT OR IGNORE INTO blocked_senders (address) VALUES (?1)")?
        .execute([sender.as_str()])?;
    Ok(())
}

/// Whether `sender` is blocked.
pub(super) fn is_blocked(conn: &Connection, sender: &EmailAddress) -> Result<bool, StorageError> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM blocked_senders WHERE address = ?1")?
        .exists([sender.as_str()])?)
}

const IS_QUIET_SQL: &str = "\
    SELECT CASE c.key_kind
        WHEN 'direct' THEN c.key_value IN (SELECT address FROM blocked_senders)
        ELSE EXISTS (SELECT 1 FROM messages WHERE conversation_id = c.id
                AND direction <> 'out'
                AND from_address IN (SELECT address FROM blocked_senders))
            AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = c.id
                AND m.reaction IS NULL AND (m.direction = 'out'
                     OR m.from_address NOT IN (SELECT address FROM blocked_senders)))
        END
    FROM conversations c WHERE c.id = ?1";

/// Whether the conversation is quiet, as [`BlockedSenderRepo`] says.
pub(super) fn is_quiet(conn: &Connection, id: ConversationId) -> Result<bool, StorageError> {
    Ok(conn
        .prepare_cached(IS_QUIET_SQL)?
        .query_row([id.to_string()], |row| row.get(0))?)
}

/// Whether nobody wrote in the conversation yet.
fn holds_only_reactions(conn: &Connection, id: ConversationId) -> Result<bool, StorageError> {
    let written = conn
        .prepare_cached("SELECT 1 FROM messages WHERE conversation_id = ?1 AND reaction IS NULL")?
        .exists([id.to_string()])?;
    Ok(!written)
}

/// Reads every message, as `from_address` has no index: it only runs when the
/// user blocks or unblocks somebody.
const WITH_SENDER_SQL: &str = "\
    SELECT id FROM conversations WHERE key_kind = 'direct' AND key_value = ?1
    UNION
    SELECT m.conversation_id FROM messages m
    JOIN conversations c ON c.id = m.conversation_id
    WHERE m.from_address = ?1 AND c.key_kind = 'thread'";

/// Archives the conversations that are quiet because of the blocked
/// `sender`, or brings them back.
fn set_quiet_archived(
    conn: &Connection,
    sender: &EmailAddress,
    archived: bool,
) -> Result<(), StorageError> {
    let found: Vec<ConversationId> = conn
        .prepare_cached(WITH_SENDER_SQL)?
        .query_and_then([sender.as_str()], |row| {
            parse(&text(row, 0)?, "conversation id")
        })?
        .collect::<Result<_, StorageError>>()?;
    for id in found {
        if is_quiet(conn, id)? {
            let mut conversation = load_conversation(conn, id)?;
            conversation.set_archived(archived);
            save_conversation(conn, &conversation)?;
        }
    }
    Ok(())
}

/// Records the new message `filed` in its `conversation`.
pub(super) fn record_new(
    conn: &Connection,
    conversation: &mut Conversation,
    filed: &FiledMessage,
) -> Result<(), StorageError> {
    let (filing, message) = (&filed.filing, &filed.incoming);
    let is_thread = filing.peer.is_none();
    let is_first =
        conversation.stats.message_count == 0 || holds_only_reactions(conn, conversation.id)?;
    let outgoing = filing.direction == Direction::Outgoing;
    if !outgoing && is_blocked(conn, &message.from.address)? {
        if is_thread && is_first {
            conversation.begun_by_blocked();
        }
        let read = message.seen || message.reaction.is_some();
        conversation.record_blocked_message(filing.kind, read, message.date);
        return Ok(());
    }
    if message.reaction.is_some() {
        conversation.record_reaction(filing.direction, filing.kind, message.date);
        return Ok(());
    }
    if outgoing && is_thread && conversation.archived && is_quiet(conn, conversation.id)? {
        conversation.no_longer_quiet();
    }
    conversation.record_message(filing.direction, filing.kind, message.seen, message.date);
    Ok(())
}
