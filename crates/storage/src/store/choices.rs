//! Pending choices (`conversation_choices`, ADR 0013): categories an import
//! restored for conversations that do not exist yet, and the one place a
//! new conversation is made, which takes them.

use pulse_core::model::{Category, Conversation, ConversationKey, PendingChoice};
use pulse_core::{AccountId, Timestamp};
use rusqlite::{Connection, Row, params};

use super::codec::{enum_value, first_row, parse, text};
use crate::StorageError;

/// A new conversation of `account` with `key`, not saved yet. Every path
/// that creates a conversation (ingest and the outbox's local copy, *New
/// chat*, restore) comes through here: it takes the pending choice for
/// `key` as a manual category and deletes it, in the caller's transaction.
/// The caller applies its first message after this, so the manual
/// category is not recomputed away.
pub(super) fn new_conversation(
    conn: &Connection,
    account: AccountId,
    key: ConversationKey,
    title: Option<String>,
    now: Timestamp,
) -> Result<Conversation, StorageError> {
    let chosen = take_pending_choice(conn, account, &key)?;
    let mut conversation = Conversation::new(account, key, title, now);
    if let Some(category) = chosen {
        conversation.set_manual_category(Some(category));
    }
    Ok(conversation)
}

const TAKE_CHOICE_SQL: &str = "\
    DELETE FROM conversation_choices
    WHERE account_id = ?1 AND key_kind = ?2 AND key_value = ?3
    RETURNING category";

/// Deletes the pending choice for `key` and returns its category.
fn take_pending_choice(
    conn: &Connection,
    account: AccountId,
    key: &ConversationKey,
) -> Result<Option<Category>, StorageError> {
    first_row(
        &mut conn.prepare_cached(TAKE_CHOICE_SQL)?,
        params![account.to_string(), key.kind_str(), key.value()],
        |row| enum_value(&text(row, 0)?, Category::parse, "category"),
    )
}

/// Stores `choice` as pending, replacing one for the same key.
pub(super) fn save_pending_choice(
    conn: &Connection,
    choice: &PendingChoice,
) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO conversation_choices (account_id, key_kind, key_value, category)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (account_id, key_kind, key_value) DO UPDATE SET category = excluded.category",
    )?
    .execute(params![
        choice.account_id.to_string(),
        choice.key.kind_str(),
        choice.key.value(),
        choice.category.as_str(),
    ])?;
    Ok(())
}

/// The manual categories of conversations of accounts not being deleted,
/// then their pending choices.
const CHOICES_SQL: &str = "\
    SELECT account_id, key_kind, key_value, category FROM conversations
    WHERE category_source = 'manual'
      AND account_id IN (SELECT id FROM accounts WHERE deleting = 0)
    UNION ALL
    SELECT account_id, key_kind, key_value, category FROM conversation_choices
    WHERE account_id IN (SELECT id FROM accounts WHERE deleting = 0)";

/// Every manual category an export keeps, as [`PendingChoice`]s.
pub(super) fn exported_choices(conn: &Connection) -> Result<Vec<PendingChoice>, StorageError> {
    conn.prepare_cached(CHOICES_SQL)?
        .query_and_then([], choice_from_row)?
        .collect()
}

fn choice_from_row(row: &Row<'_>) -> Result<PendingChoice, StorageError> {
    Ok(PendingChoice {
        account_id: parse(&text(row, 0)?, "account id")?,
        key: ConversationKey::from_parts(&text(row, 1)?, &text(row, 2)?)
            .ok_or(StorageError::CorruptRow("conversation key"))?,
        category: enum_value(&text(row, 3)?, Category::parse, "category")?,
    })
}
