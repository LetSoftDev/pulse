//! [`KeyRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::{Fingerprint, OwnKey, PeerKey, PublicKey};
use pulse_core::ports::KeyRepo;
use pulse_core::{AccountId, ConversationId, CoreResult, EmailAddress, Timestamp};
use rusqlite::{Connection, Row, params};

use super::SqliteStore;
use super::accounts::require_account;
use super::codec::{first_row, text};
use crate::StorageError;

#[async_trait]
impl KeyRepo for SqliteStore {
    async fn own_key(&self, account: AccountId) -> CoreResult<Option<OwnKey>> {
        Ok(self
            .db
            .read(move |conn| {
                let key = first_row(
                    &mut conn.prepare_cached(
                        "SELECT public_key, fingerprint, created_at FROM own_keys
                         WHERE account_id = ?1",
                    )?,
                    [account.to_string()],
                    key_from_row,
                )?;
                Ok(key.map(|(public, created_at)| OwnKey {
                    account_id: account,
                    public,
                    created_at,
                }))
            })
            .await?)
    }

    async fn add_own_key(&self, key: &OwnKey) -> CoreResult<()> {
        let key = key.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                // Its secret is already gone from the keychain, or about to be.
                let staying = transaction
                    .prepare_cached("SELECT 1 FROM accounts WHERE id = ?1 AND deleting = 0")?
                    .exists([key.account_id.to_string()])?;
                if !staying {
                    return Err(StorageError::NotFound("account"));
                }
                let known = transaction
                    .prepare_cached("SELECT 1 FROM own_keys WHERE account_id = ?1")?
                    .exists([key.account_id.to_string()])?;
                if known {
                    return Err(StorageError::InvalidValue("the account has a key"));
                }
                insert_own_key(&transaction, &key)?;
                transaction.execute(CLOSE_LOCKS_SQL, [key.account_id.to_string()])?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn peer_key(
        &self,
        account: AccountId,
        address: &EmailAddress,
    ) -> CoreResult<Option<PeerKey>> {
        let address = address.clone();
        Ok(self
            .db
            .read(move |conn| {
                let key = first_row(
                    &mut conn.prepare_cached(
                        "SELECT public_key, fingerprint, first_seen, asks FROM peer_keys
                         WHERE account_id = ?1 AND address = ?2",
                    )?,
                    params![account.to_string(), address.as_str()],
                    |row| Ok((key_from_row(row)?, row.get(3)?)),
                )?;
                Ok(key.map(|((public, first_seen), asks)| PeerKey {
                    account_id: account,
                    address,
                    public,
                    first_seen,
                    asks,
                }))
            })
            .await?)
    }

    async fn add_peer_key(&self, key: &PeerKey) -> CoreResult<()> {
        let key = key.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                require_account(&transaction, key.account_id)?;
                transaction.execute(
                    "INSERT OR IGNORE INTO peer_keys
                         (account_id, address, public_key, fingerprint, first_seen, asks)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        key.account_id.to_string(),
                        key.address.as_str(),
                        key.public.bytes,
                        key.public.fingerprint.as_str(),
                        key.first_seen.as_millis(),
                        key.asks,
                    ],
                )?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn set_peer_asks(&self, account: AccountId, address: &EmailAddress) -> CoreResult<()> {
        let address = address.clone();
        Ok(self
            .db
            .call(move |conn| {
                conn.execute(
                    "UPDATE peer_keys SET asks = 1 WHERE account_id = ?1 AND address = ?2",
                    params![account.to_string(), address.as_str()],
                )?;
                Ok(())
            })
            .await?)
    }
}

/// The chats of an account that already hold encrypted mail, as
/// [`close_lock`] does it from now on.
const CLOSE_LOCKS_SQL: &str = "\
    UPDATE conversations SET lock = 'closed'
    WHERE account_id = ?1 AND lock IS NULL
      AND id IN (SELECT conversation_id FROM messages
                 WHERE account_id = ?1 AND encryption IS NOT NULL)";

/// The conversation got an encrypted message: its lock closes, unless the
/// user chose for it, or the account cannot encrypt.
pub(super) fn close_lock(
    conn: &Connection,
    conversation: ConversationId,
) -> Result<(), StorageError> {
    conn.prepare_cached(
        "UPDATE conversations SET lock = 'closed'
         WHERE id = ?1 AND lock IS NULL AND account_id IN (SELECT account_id FROM own_keys)",
    )?
    .execute([conversation.to_string()])?;
    Ok(())
}

/// Stores the user's key; the account has none yet.
pub(super) fn insert_own_key(conn: &Connection, key: &OwnKey) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO own_keys (account_id, public_key, fingerprint, created_at)
         VALUES (?1, ?2, ?3, ?4)",
    )?
    .execute(params![
        key.account_id.to_string(),
        key.public.bytes,
        key.public.fingerprint.as_str(),
        key.created_at.as_millis(),
    ])?;
    Ok(())
}

/// The columns key, fingerprint and time, in that order.
fn key_from_row(row: &Row<'_>) -> Result<(PublicKey, Timestamp), StorageError> {
    let public = PublicKey {
        bytes: row.get(0)?,
        fingerprint: Fingerprint::new(text(row, 1)?),
    };
    Ok((public, Timestamp::from_millis(row.get(2)?)))
}
