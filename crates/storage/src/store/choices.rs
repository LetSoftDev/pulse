//! Pending choices (`conversation_choices`, ADR 0013): what an import
//! restored for conversations that do not exist yet, and the one place a
//! new conversation is made, which takes them.

use pulse_core::model::{Category, Conversation, ConversationKey, Lock, PendingChoice};
use pulse_core::{AccountId, EmailAddress, Mailbox, Timestamp};
use rusqlite::{Connection, Row, params};

use super::blocked_senders::is_blocked;
use super::codec::{enum_value, first_row, parse, text};
use super::contacts::upsert_contact;
use super::joined_addresses::{main_of, person_key};
use super::rows::{came_at, lock, reminder};
use crate::StorageError;

/// A new conversation of `account` with `key`, not saved yet. Every path
/// that creates a conversation (ingest and the outbox's local copy, *New
/// chat*, restore) comes through here: it takes the pending choice for
/// `key` and deletes it, in the caller's transaction.
/// The caller applies its first message after this, so the manual
/// category is not recomputed away. A chat with a blocked sender begins in
/// the archive. For a joined address it is the one with its person.
pub(super) fn new_conversation(
    conn: &Connection,
    account: AccountId,
    key: ConversationKey,
    title: Option<String>,
    now: Timestamp,
) -> Result<Conversation, StorageError> {
    let main = match key.peer() {
        Some(peer) => main_of(conn, peer)?.map(|main| (main, peer.clone())),
        None => None,
    };
    let (key, title) = match main {
        Some((main, peer)) => {
            let title = person_title(conn, &main, peer)?;
            (ConversationKey::Direct { peer: main }, Some(title))
        }
        None => (key, title),
    };
    let chosen = take_pending_choice(conn, account, &key)?;
    let mut conversation = Conversation::new(account, key, title, now);
    if let Some(choice) = chosen {
        choice.apply_to(&mut conversation);
    }
    if let Some(peer) = conversation.key.peer()
        && is_blocked(conn, peer)?
    {
        conversation.set_archived(true);
    }
    Ok(conversation)
}

/// The name of the person whose main address is `main`; if it has none, the
/// one that `peer`, joined to it, has.
fn person_title(
    conn: &Connection,
    main: &EmailAddress,
    peer: EmailAddress,
) -> Result<String, StorageError> {
    let mut name = upsert_contact(conn, &Mailbox::new(main.clone(), None))?;
    if name.is_none() {
        name = upsert_contact(conn, &Mailbox::new(peer, None))?;
    }
    let person = Mailbox::new(main.clone(), name);
    Ok(person.display_name().to_owned())
}

const TAKE_CHOICE_SQL: &str = "\
    DELETE FROM conversation_choices
    WHERE account_id = ?1 AND key_kind = ?2 AND key_value = ?3
    RETURNING account_id, key_kind, key_value, category, pinned, muted,
              remind_at, remind_set_at, remind_came_at, lock";

/// Deletes the pending choice for `key` and returns it.
pub(super) fn take_pending_choice(
    conn: &Connection,
    account: AccountId,
    key: &ConversationKey,
) -> Result<Option<PendingChoice>, StorageError> {
    first_row(
        &mut conn.prepare_cached(TAKE_CHOICE_SQL)?,
        params![account.to_string(), key.kind_str(), key.value()],
        choice_from_row,
    )
}

/// The contract of
/// [`ConversationRepo::lock_of`](pulse_core::ports::ConversationRepo::lock_of).
/// A pending choice waits only while there is no conversation with its key.
pub(super) fn lock_of(
    conn: &Connection,
    account: AccountId,
    key: &ConversationKey,
) -> Result<Option<Lock>, StorageError> {
    let key = person_key(conn, key)?;
    let found = first_row(
        &mut conn.prepare_cached(
            "SELECT lock FROM conversations
             WHERE account_id = ?1 AND key_kind = ?2 AND key_value = ?3
             UNION ALL
             SELECT lock FROM conversation_choices
             WHERE account_id = ?1 AND key_kind = ?2 AND key_value = ?3",
        )?,
        params![account.to_string(), key.kind_str(), key.value()],
        |row| lock(row, 0),
    )?;
    Ok(found.flatten())
}

/// Stores `choice` as pending, replacing one for the same key.
pub(super) fn save_pending_choice(
    conn: &Connection,
    choice: &PendingChoice,
) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO conversation_choices
             (account_id, key_kind, key_value, category, pinned, muted, remind_at, remind_set_at,
              remind_came_at, lock)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT (account_id, key_kind, key_value) DO UPDATE SET
             category = excluded.category, pinned = excluded.pinned, muted = excluded.muted,
             remind_at = excluded.remind_at, remind_set_at = excluded.remind_set_at,
             remind_came_at = excluded.remind_came_at, lock = excluded.lock",
    )?
    .execute(params![
        choice.account_id.to_string(),
        choice.key.kind_str(),
        choice.key.value(),
        choice.category.map(Category::as_str),
        choice.pinned,
        choice.muted,
        choice.reminder.map(|reminder| reminder.at.as_millis()),
        choice.reminder.map(|reminder| reminder.set_at.as_millis()),
        came_at(choice.reminder),
        choice.lock.map(Lock::as_str),
    ])?;
    Ok(())
}

/// What the user set for conversations of accounts not being deleted (the
/// same as [`PendingChoice::of`]), then their pending choices.
const CHOICES_SQL: &str = "\
    SELECT account_id, key_kind, key_value,
           CASE category_source WHEN 'manual' THEN category END, pinned, muted,
           remind_at, remind_set_at, remind_came_at, lock
    FROM conversations
    WHERE (category_source = 'manual' OR pinned = 1 OR muted = 1 OR remind_at IS NOT NULL
           OR lock IS NOT NULL)
      AND account_id IN (SELECT id FROM accounts WHERE deleting = 0)
    UNION ALL
    SELECT account_id, key_kind, key_value, category, pinned, muted,
           remind_at, remind_set_at, remind_came_at, lock
    FROM conversation_choices
    WHERE account_id IN (SELECT id FROM accounts WHERE deleting = 0)";

/// Everything set by hand that an export keeps, as [`PendingChoice`]s.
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
        category: row
            .get::<_, Option<String>>(3)?
            .map(|category| enum_value(&category, Category::parse, "category"))
            .transpose()?,
        pinned: row.get(4)?,
        muted: row.get(5)?,
        reminder: reminder(row, 6)?,
        lock: lock(row, 9)?,
    })
}
