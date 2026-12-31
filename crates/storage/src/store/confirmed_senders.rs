//! [`ConfirmedSenderRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::ports::ConfirmedSenderRepo;
use pulse_core::{CoreResult, EmailAddress};
use rusqlite::Connection;

use super::SqliteStore;
use super::codec::{address, text};
use crate::StorageError;

#[async_trait]
impl ConfirmedSenderRepo for SqliteStore {
    async fn confirmed_senders(&self) -> CoreResult<Vec<EmailAddress>> {
        Ok(self.db.read(all).await?)
    }

    async fn confirm_sender(&self, address: &EmailAddress) -> CoreResult<()> {
        let address = address.clone();
        Ok(self
            .db
            .call(move |conn| insert_confirmed(conn, &address))
            .await?)
    }
}

/// Every confirmed address, in order.
pub(super) fn all(conn: &Connection) -> Result<Vec<EmailAddress>, StorageError> {
    conn.prepare_cached("SELECT address FROM confirmed_senders ORDER BY address")?
        .query_and_then([], |row| address(&text(row, 0)?))?
        .collect()
}

/// Confirms `address`.
pub(super) fn insert_confirmed(
    conn: &Connection,
    address: &EmailAddress,
) -> Result<(), StorageError> {
    conn.prepare_cached("INSERT OR IGNORE INTO confirmed_senders (address) VALUES (?1)")?
        .execute([address.as_str()])?;
    Ok(())
}

/// Forgets the confirmed addresses once there is no account left.
pub(super) fn prune_confirmed(conn: &Connection) -> Result<(), StorageError> {
    conn.execute(
        "DELETE FROM confirmed_senders WHERE NOT EXISTS (SELECT 1 FROM accounts)",
        [],
    )?;
    Ok(())
}
