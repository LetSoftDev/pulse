//! [`AccountRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::Account;
use pulse_core::ports::AccountRepo;
use pulse_core::{AccountId, CoreResult};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::first_row;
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

    async fn delete_account(&self, id: AccountId) -> CoreResult<()> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                // Conversations, messages, locations and cursors go with it
                // (ON DELETE CASCADE); the FTS triggers clean the index.
                if transaction.execute("DELETE FROM accounts WHERE id = ?1", [id.to_string()])? == 0
                {
                    return Err(StorageError::NotFound("account"));
                }
                prune_contacts(&transaction)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }
}

fn insert_account(conn: &Connection, a: &Account) -> Result<(), StorageError> {
    conn.execute(
        &format!(
            "INSERT INTO accounts ({ACCOUNT_COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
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
