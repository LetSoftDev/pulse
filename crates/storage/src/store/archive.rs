//! [`ArchiveRepo`] on SQLite (ADR 0013): the rows of an export, read in
//! one transaction, and the restore of an import, written in one.

use async_trait::async_trait;
use pulse_core::model::{ArchivedContact, Contact, ConversationKey, Draft};
use pulse_core::ports::{ArchiveRepo, ArchiveRows, DraftRow, RestoreRows};
use pulse_core::{ContactId, ConversationId, CoreResult, Timestamp};
use rusqlite::{Connection, TransactionBehavior, params};

use super::SqliteStore;
use super::accounts::insert_account;
use super::blocked_senders::{self, insert_blocked};
use super::choices::{exported_choices, new_conversation, save_pending_choice};
use super::codec::{parse, text};
use super::confirmed_senders::{self, insert_confirmed};
use super::drafts::{load_draft, replace_draft};
use super::joined_addresses;
use super::keys::insert_own_key;
use super::rows::{ACCOUNT_COLUMNS, account_from_row, contact_from_row, save_conversation};
use super::settings::{load_settings, save_settings};
use super::templates;
use crate::StorageError;

#[async_trait]
impl ArchiveRepo for SqliteStore {
    async fn archive_rows(&self) -> CoreResult<ArchiveRows> {
        Ok(self
            .db
            .read(|conn| {
                // One snapshot: the reader sees no commit made in between.
                let transaction = conn.unchecked_transaction()?;
                let rows = read_rows(&transaction)?;
                transaction.commit()?;
                Ok(rows)
            })
            .await?)
    }

    async fn restore(&self, rows: &RestoreRows, now: Timestamp) -> CoreResult<()> {
        rows.check()?;
        let rows = rows.clone();
        Ok(self
            .db
            .call(move |conn| {
                // Immediate: the "no account yet" check and the writes see
                // the same database.
                let transaction = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                restore(&transaction, &rows, now)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }
}

fn read_rows(conn: &Connection) -> Result<ArchiveRows, StorageError> {
    let accounts = conn
        .prepare_cached(&format!(
            "SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE deleting = 0 ORDER BY created_at, rowid"
        ))?
        .query_and_then([], account_from_row)?
        .collect::<Result<_, _>>()?;
    let mut contacts: Vec<Contact> = conn
        .prepare_cached("SELECT id, address, name FROM contacts")?
        .query_and_then([], contact_from_row)?
        .collect::<Result<_, _>>()?;
    contacts.sort_by_key(Contact::sort_key);
    Ok(ArchiveRows {
        settings: load_settings(conn)?,
        accounts,
        contacts,
        choices: exported_choices(conn)?,
        drafts: draft_rows(conn)?,
        blocked: blocked_senders::all(conn)?,
        confirmed: confirmed_senders::all(conn)?,
        templates: templates::all(conn)?,
        joined: joined_addresses::all(conn)?,
    })
}

const DRAFT_CONVERSATIONS_SQL: &str = "\
    SELECT c.id, c.key_kind, c.key_value, c.title
    FROM drafts d JOIN conversations c ON c.id = d.conversation_id
    WHERE d.account_id IN (SELECT id FROM accounts WHERE deleting = 0)";

/// The drafts of accounts not being deleted, with their conversation's
/// key and title.
fn draft_rows(conn: &Connection) -> Result<Vec<DraftRow>, StorageError> {
    let conversations: Vec<(ConversationId, ConversationKey, Option<String>)> = conn
        .prepare_cached(DRAFT_CONVERSATIONS_SQL)?
        .query_and_then([], |row| {
            let key = ConversationKey::from_parts(&text(row, 1)?, &text(row, 2)?)
                .ok_or(StorageError::CorruptRow("conversation key"))?;
            Ok((parse(&text(row, 0)?, "conversation id")?, key, row.get(3)?))
        })?
        .collect::<Result<_, StorageError>>()?;
    conversations
        .into_iter()
        .map(|(id, key, title)| {
            let draft = load_draft(conn, id)?.ok_or(StorageError::NotFound("draft"))?;
            Ok(DraftRow { key, title, draft })
        })
        .collect()
}

/// The contract of [`ArchiveRepo::restore`] after
/// [`RestoreRows::check`], in the caller's transaction.
fn restore(conn: &Connection, rows: &RestoreRows, now: Timestamp) -> Result<(), StorageError> {
    let any_account: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM accounts)", [], |row| {
            row.get(0)
        })?;
    if any_account {
        return Err(StorageError::InvalidValue(
            "an export can only be imported while Pulse has no account",
        ));
    }
    save_settings(conn, &rows.settings)?;
    // Before the accounts, which unblock and separate their own addresses.
    for sender in &rows.blocked {
        insert_blocked(conn, sender)?;
    }
    for address in &rows.confirmed {
        insert_confirmed(conn, address)?;
    }
    for template in &rows.templates {
        templates::add(conn, template)?;
    }
    joined_addresses::replace_all(conn, &rows.joined)?;
    for account in &rows.accounts {
        insert_account(conn, account)?;
    }
    for key in &rows.keys {
        insert_own_key(conn, key)?;
    }
    for contact in &rows.contacts {
        insert_contact(conn, contact)?;
    }
    for choice in &rows.choices {
        save_pending_choice(conn, choice)?;
    }
    for restored in &rows.drafts {
        let mut draft = Draft {
            conversation_id: ConversationId::new(),
            account_id: restored.account_id,
            body_text: restored.body_text.clone(),
            reply_to: None,
            bcc: restored.bcc.clone(),
            attachments: restored.attachments.clone(),
            from: None,
            to: None,
            unsigned: false,
            updated_at: now,
        };
        if draft.is_empty() {
            continue;
        }
        let conversation = new_conversation(
            conn,
            restored.account_id,
            restored.key.clone(),
            restored.title.clone(),
            now,
        )?;
        save_conversation(conn, &conversation)?;
        draft.conversation_id = conversation.id;
        replace_draft(conn, &draft)?;
    }
    Ok(())
}

/// Inserts `contact`; an address already there keeps its name, or takes
/// this one if it has none.
fn insert_contact(conn: &Connection, contact: &ArchivedContact) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO contacts (id, address, name) VALUES (?1, ?2, ?3)
         ON CONFLICT (address) DO UPDATE SET name = COALESCE(contacts.name, excluded.name)",
    )?
    .execute(params![
        ContactId::new().to_string(),
        contact.address.as_str(),
        contact.name
    ])?;
    Ok(())
}
