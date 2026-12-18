//! [`AccountRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::Account;
use pulse_core::ports::AccountRepo;
use pulse_core::{AccountId, BlobId, CoreResult};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::{first_row, parse, text};
use super::contacts::prune_contacts;
use super::rows::{ACCOUNT_COLUMNS, account_from_row};
use crate::StorageError;

#[async_trait]
impl AccountRepo for SqliteStore {
    async fn insert_account(&self, account: &Account) -> CoreResult<()> {
        let account = account.clone();
        Ok(self
            .db
            .call(move |conn| insert_account(conn, &account))
            .await?)
    }

    async fn account(&self, id: AccountId) -> CoreResult<Account> {
        Ok(self
            .db
            .call(move |conn| {
                let sql = format!("SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE id = ?1");
                first_row(
                    &mut conn.prepare_cached(&sql)?,
                    [id.to_string()],
                    account_from_row,
                )?
                .ok_or(StorageError::NotFound("account"))
            })
            .await?)
    }

    async fn accounts(&self) -> CoreResult<Vec<Account>> {
        Ok(self
            .db
            .call(|conn| {
                let sql =
                    format!("SELECT {ACCOUNT_COLUMNS} FROM accounts ORDER BY created_at, rowid");
                conn.prepare_cached(&sql)?
                    .query_and_then([], account_from_row)?
                    .collect()
            })
            .await?)
    }

    async fn update_account(&self, account: &Account) -> CoreResult<()> {
        let account = account.clone();
        Ok(self
            .db
            .call(move |conn| update_account(conn, &account))
            .await?)
    }

    async fn delete_account(&self, id: AccountId) -> CoreResult<Vec<BlobId>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let sending = first_row(
                    &mut transaction.prepare_cached(
                        "SELECT 1 FROM outbox_jobs WHERE account_id = ?1 AND state = 'sending'",
                    )?,
                    [id.to_string()],
                    |_| Ok(()),
                )?;
                if sending.is_some() {
                    return Err(StorageError::InvalidValue(
                        "a message of this account is being sent",
                    ));
                }
                let blobs = account_blobs(&transaction, id)?;
                // Conversations, messages, locations and cursors go with it
                // (ON DELETE CASCADE); the FTS triggers clean the index.
                if transaction.execute("DELETE FROM accounts WHERE id = ?1", [id.to_string()])? == 0
                {
                    return Err(StorageError::NotFound("account"));
                }
                prune_contacts(&transaction)?;
                transaction.commit()?;
                Ok(blobs)
            })
            .await?)
    }
}

/// Blobs referenced by the rows of `account`: downloaded attachments and
/// outbox MIME. Read inside the deleting transaction, before the cascade
/// removes the rows.
const ACCOUNT_BLOBS_SQL: &str = "\
    SELECT a.blob_id FROM attachments a JOIN messages m ON m.seq = a.message_seq
    WHERE m.account_id = ?1 AND a.blob_id IS NOT NULL
    UNION ALL
    SELECT mime_blob FROM outbox_jobs WHERE account_id = ?1
    UNION ALL
    SELECT a.blob_id FROM draft_attachments a JOIN drafts d USING (conversation_id)
    WHERE d.account_id = ?1";

fn account_blobs(conn: &Connection, account: AccountId) -> Result<Vec<BlobId>, StorageError> {
    conn.prepare_cached(ACCOUNT_BLOBS_SQL)?
        .query_and_then([account.to_string()], |row| {
            parse(&text(row, 0)?, "blob id")
        })?
        .collect()
}

fn insert_account(conn: &Connection, a: &Account) -> Result<(), StorageError> {
    conn.execute(
        &format!(
            "INSERT INTO accounts ({ACCOUNT_COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)"
        ),
        params![
            a.id.to_string(),
            a.address.as_str(),
            a.display_name,
            a.provider.as_str(),
            a.imap.host,
            a.imap.port,
            a.imap.security.as_str(),
            a.smtp.host,
            a.smtp.port,
            a.smtp.security.as_str(),
            a.auth.kind(),
            a.auth.secret().as_str(),
            a.history_days,
            a.created_at.as_millis(),
            a.login,
        ],
    )
    .map_err(|error| {
        // Two different collisions: the extended code tells them apart.
        let what = match &error {
            rusqlite::Error::SqliteFailure(failure, _)
                if failure.extended_code.get() == rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY =>
            {
                "this account"
            }
            _ => "an account with this address",
        };
        StorageError::conflict_or(error, what)
    })?;
    Ok(())
}

/// Every column except the identity (`id`, `address`, `created_at`).
const UPDATE_ACCOUNT_SQL: &str = "\
    UPDATE accounts SET display_name = ?2, provider = ?3, imap_host = ?4, imap_port = ?5,
        imap_security = ?6, smtp_host = ?7, smtp_port = ?8, smtp_security = ?9,
        auth_kind = ?10, auth_secret = ?11, history_days = ?12, login = ?13
    WHERE id = ?1";

/// The contract of `AccountRepo::update_account`, in one transaction so
/// the address check and the update see the same row.
fn update_account(conn: &mut Connection, a: &Account) -> Result<(), StorageError> {
    let transaction = conn.transaction()?;
    let stored: Option<String> = first_row(
        &mut transaction.prepare_cached("SELECT address FROM accounts WHERE id = ?1")?,
        [a.id.to_string()],
        |row| Ok(row.get(0)?),
    )?;
    match stored {
        None => return Err(StorageError::NotFound("account")),
        Some(address) if address != a.address.as_str() => {
            return Err(StorageError::InvalidValue("account address"));
        }
        Some(_) => {}
    }
    transaction
        .prepare_cached(UPDATE_ACCOUNT_SQL)?
        .execute(params![
            a.id.to_string(),
            a.display_name,
            a.provider.as_str(),
            a.imap.host,
            a.imap.port,
            a.imap.security.as_str(),
            a.smtp.host,
            a.smtp.port,
            a.smtp.security.as_str(),
            a.auth.kind(),
            a.auth.secret().as_str(),
            a.history_days,
            a.login,
        ])?;
    transaction.commit()?;
    Ok(())
}

/// `NotFound` unless the account exists.
pub(super) fn require_account(conn: &Connection, id: AccountId) -> Result<(), StorageError> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM accounts WHERE id = ?1)",
        [id.to_string()],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(StorageError::NotFound("account"))
    }
}
