//! [`ContactRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::Contact;
use pulse_core::ports::ContactRepo;
use pulse_core::{ContactId, CoreResult, Mailbox};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::rows::contact_from_row;
use crate::StorageError;

#[async_trait]
impl ContactRepo for SqliteStore {
    async fn contacts(&self, query: &str, limit: u32) -> CoreResult<Vec<Contact>> {
        let query = query.to_owned();
        Ok(self
            .db
            .call(move |conn| {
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
}

/// Creates the contact for `peer` or refreshes its name (a missing name never
/// erases a known one).
pub(super) fn upsert_contact(conn: &Connection, peer: &Mailbox) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO contacts (id, address, name) VALUES (?1, ?2, ?3)
         ON CONFLICT (address) DO UPDATE SET name = COALESCE(excluded.name, contacts.name)",
    )?
    .execute(params![
        ContactId::new().to_string(),
        peer.address.as_str(),
        peer.name
    ])?;
    Ok(())
}

// `'direct'` is a literal, not a bound parameter, on purpose: SQLite only uses
// the partial index `conversations_by_peer` when the predicate matches its
// definition at prepare time.
const PRUNE_CONTACTS_SQL: &str = "\
    DELETE FROM contacts WHERE address NOT IN
        (SELECT key_value FROM conversations WHERE key_kind = 'direct')";

/// Deletes contacts that no direct conversation refers to any more.
pub(super) fn prune_contacts(conn: &Connection) -> Result<(), StorageError> {
    conn.execute(PRUNE_CONTACTS_SQL, [])?;
    Ok(())
}
