//! [`ContactRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::Contact;
use pulse_core::ports::ContactRepo;
use pulse_core::views::{Correspondence, SharedFile};
use pulse_core::{ContactId, CoreResult, EmailAddress, Mailbox, Timestamp};
use rusqlite::{Connection, Row, params};

use super::SqliteStore;
use super::codec::{parse, text};
use super::joined_addresses::main_of;
use super::rows::{attachment_from_row, contact_from_row};
use crate::StorageError;

#[async_trait]
impl ContactRepo for SqliteStore {
    async fn contacts(&self, query: &str, limit: u32) -> CoreResult<Vec<Contact>> {
        let query = query.to_owned();
        Ok(self
            .db
            .read(move |conn| {
                // Filtering in Rust keeps matching identical to
                // `Contact::matches` (SQLite's `lower()` is ASCII-only).
                // Contact lists are small, so this is cheap.
                let mut contacts: Vec<Contact> = conn
                    .prepare_cached("SELECT id, address, name FROM contacts")?
                    .query_and_then([], contact_from_row)?
                    .collect::<Result<_, _>>()?;
                contacts.retain(|contact| contact.matches(&query));
                contacts.sort_by_key(Contact::sort_key);
                contacts.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
                Ok(contacts)
            })
            .await?)
    }

    async fn correspondence(
        &self,
        address: &EmailAddress,
        files: u32,
    ) -> CoreResult<Correspondence> {
        let address = address.clone();
        Ok(self
            .db
            .read(move |conn| {
                let main = main_of(conn, &address)?.unwrap_or(address);
                let address = main.as_str();
                let first: Option<i64> = conn
                    .prepare_cached(FIRST_MESSAGE_SQL)?
                    .query_row([address], |row| row.get(0))?;
                Ok(Correspondence {
                    first_message_at: first.map(Timestamp::from_millis),
                    files: conn
                        .prepare_cached(SHARED_FILES_SQL)?
                        .query_and_then(params![address, i64::from(files)], shared_file)?
                        .collect::<Result<_, _>>()?,
                })
            })
            .await?)
    }
}

const FIRST_MESSAGE_SQL: &str = "\
    SELECT min(m.date) FROM conversations c
    JOIN messages m ON m.conversation_id = c.id
    WHERE c.key_kind = 'direct' AND c.key_value = ?1
      AND c.account_id IN (SELECT id FROM accounts WHERE deleting = 0)";

/// The columns `attachment_from_row` reads, then the message's id and date.
const SHARED_FILES_SQL: &str = "\
    SELECT a.id, a.part_path, a.file_name, a.mime_type, a.size, a.blob_id, m.id, m.date
    FROM conversations c
    JOIN messages m ON m.conversation_id = c.id
    JOIN attachments a ON a.message_seq = m.seq
    WHERE c.key_kind = 'direct' AND c.key_value = ?1
      AND c.account_id IN (SELECT id FROM accounts WHERE deleting = 0)
    ORDER BY m.date DESC, m.seq DESC, a.position LIMIT ?2";

fn shared_file(row: &Row<'_>) -> Result<SharedFile, StorageError> {
    let file = attachment_from_row(row, parse(&text(row, 6)?, "message id")?)?;
    Ok(SharedFile {
        id: file.id,
        meta: file.meta,
        date: Timestamp::from_millis(row.get(7)?),
    })
}

/// Creates the contact for `peer` or refreshes its name (a missing name never
/// erases a known one). Returns the name known now.
pub(super) fn upsert_contact(
    conn: &Connection,
    peer: &Mailbox,
) -> Result<Option<String>, StorageError> {
    let name = conn
        .prepare_cached(
            "INSERT INTO contacts (id, address, name) VALUES (?1, ?2, ?3)
             ON CONFLICT (address) DO UPDATE SET name = COALESCE(excluded.name, contacts.name)
             RETURNING name",
        )?
        .query_row(
            params![
                ContactId::new().to_string(),
                peer.address.as_str(),
                peer.name
            ],
            |row| row.get(0),
        )?;
    Ok(name)
}

// `'direct'` is a literal, not a bound parameter, on purpose: SQLite only uses
// the partial index `conversations_by_peer` when the predicate matches its
// definition at prepare time.
const PRUNE_CONTACTS_SQL: &str = "\
    DELETE FROM contacts WHERE address NOT IN
        (SELECT key_value FROM conversations WHERE key_kind = 'direct'
         UNION ALL
         SELECT j.address FROM joined_addresses j
         WHERE j.main IN (SELECT key_value FROM conversations WHERE key_kind = 'direct'))";

/// Deletes contacts that no direct conversation refers to any more, not
/// even with another address of the same person.
pub(super) fn prune_contacts(conn: &Connection) -> Result<(), StorageError> {
    conn.execute(PRUNE_CONTACTS_SQL, [])?;
    Ok(())
}
