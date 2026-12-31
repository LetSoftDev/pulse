//! [`JoinedAddressRepo`] on SQLite, and what the other ports ask about
//! joined addresses. What happens to the chats is in `join_chats.rs`.

use async_trait::async_trait;
use pulse_core::model::{Account, ConversationKey, JoinedAddress};
use pulse_core::ports::JoinedAddressRepo;
use pulse_core::rules;
use pulse_core::{ConversationId, CoreResult, EmailAddress};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::{address, first_row, text};
use super::join_chats::{join, separate};
use crate::StorageError;

#[async_trait]
impl JoinedAddressRepo for SqliteStore {
    async fn joined_addresses(&self) -> CoreResult<Vec<JoinedAddress>> {
        Ok(self.db.read(all).await?)
    }

    async fn join_addresses(
        &self,
        address: &EmailAddress,
        other: &EmailAddress,
    ) -> CoreResult<Vec<ConversationId>> {
        let (address, other) = (address.clone(), other.clone());
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let changed = join(&transaction, &address, &other)?;
                transaction.commit()?;
                Ok(changed)
            })
            .await?)
    }

    async fn separate_address(&self, address: &EmailAddress) -> CoreResult<Vec<ConversationId>> {
        let address = address.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let changed = separate(&transaction, &address)?;
                transaction.commit()?;
                Ok(changed)
            })
            .await?)
    }
}

/// Every joined address, in the order they were joined.
pub(super) fn all(conn: &Connection) -> Result<Vec<JoinedAddress>, StorageError> {
    conn.prepare_cached("SELECT address, main FROM joined_addresses ORDER BY rowid")?
        .query_and_then([], |row| {
            Ok(JoinedAddress {
                address: address(&text(row, 0)?)?,
                main: address(&text(row, 1)?)?,
            })
        })?
        .collect()
}

/// Stores `joined` in place of what is there.
pub(super) fn replace_all(conn: &Connection, joined: &[JoinedAddress]) -> Result<(), StorageError> {
    conn.prepare_cached("DELETE FROM joined_addresses")?
        .execute([])?;
    let mut insert =
        conn.prepare_cached("INSERT INTO joined_addresses (address, main) VALUES (?1, ?2)")?;
    for entry in joined {
        insert.execute(params![entry.address.as_str(), entry.main.as_str()])?;
    }
    Ok(())
}

/// Every address of the person with `address`, the main one first.
pub(super) fn person(
    conn: &Connection,
    address: &EmailAddress,
) -> Result<Vec<EmailAddress>, StorageError> {
    Ok(rules::addresses_of(&all(conn)?, address))
}

/// The address that `peer` was joined to, if it was.
pub(super) fn main_of(
    conn: &Connection,
    peer: &EmailAddress,
) -> Result<Option<EmailAddress>, StorageError> {
    first_row(
        &mut conn.prepare_cached("SELECT main FROM joined_addresses WHERE address = ?1")?,
        [peer.as_str()],
        |row| address(&text(row, 0)?),
    )
}

/// `key`, or the one of the person whom its address was joined to.
pub(super) fn person_key(
    conn: &Connection,
    key: &ConversationKey,
) -> Result<ConversationKey, StorageError> {
    let main = match key.peer() {
        Some(peer) => main_of(conn, peer)?,
        None => None,
    };
    Ok(main.map_or_else(|| key.clone(), |peer| ConversationKey::Direct { peer }))
}

/// Separates the addresses of `account`, which are the user's own; in the
/// caller's transaction.
pub(super) fn separate_own(conn: &Connection, account: &Account) -> Result<(), StorageError> {
    for address in account.own_addresses() {
        separate(conn, &address)?;
    }
    Ok(())
}

/// Forgets the joined addresses once there is no account left.
pub(super) fn prune_joined(conn: &Connection) -> Result<(), StorageError> {
    conn.execute(
        "DELETE FROM joined_addresses WHERE NOT EXISTS (SELECT 1 FROM accounts)",
        [],
    )?;
    Ok(())
}
