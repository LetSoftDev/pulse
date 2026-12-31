//! [`AccountRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::{Account, DeletionStep};
use pulse_core::ports::AccountRepo;
use pulse_core::{AccountId, BlobId, CoreResult, EmailAddress, MessageId};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::blocked_senders::unblock_own;
use super::codec::{address, decode_addresses, encode_addresses, first_row, parse, text};
use super::confirmed_senders::prune_confirmed;
use super::contacts::prune_contacts;
use super::deletion::remove_messages;
use super::joined_addresses::{prune_joined, separate_own};
use super::refile::refile_account;
use super::rows::{ACCOUNT_COLUMNS, account_from_row};
use crate::StorageError;

#[async_trait]
impl AccountRepo for SqliteStore {
    async fn insert_account(&self, account: &Account) -> CoreResult<()> {
        let account = account.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                insert_account(&transaction, &account)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn account(&self, id: AccountId) -> CoreResult<Account> {
        Ok(self.db.read(move |conn| stored_account(conn, id)).await?)
    }

    async fn accounts(&self) -> CoreResult<Vec<Account>> {
        Ok(self
            .db
            .read(|conn| {
                let sql = format!(
                    "SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE deleting = 0
                     ORDER BY created_at, rowid"
                );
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

    async fn begin_account_deletion(&self, id: AccountId) -> CoreResult<u32> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                require_account(&transaction, id)?;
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
                transaction.execute(
                    "UPDATE accounts SET deleting = 1 WHERE id = ?1",
                    [id.to_string()],
                )?;
                let count = message_count(&transaction, id)?;
                transaction.commit()?;
                Ok(count)
            })
            .await?)
    }

    async fn delete_account_batch(&self, id: AccountId, limit: u32) -> CoreResult<DeletionStep> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let step = delete_account_batch(&transaction, id, limit)?;
                transaction.commit()?;
                Ok(step)
            })
            .await?)
    }

    async fn accounts_being_deleted(&self) -> CoreResult<Vec<AccountId>> {
        Ok(self
            .db
            .read(|conn| {
                conn.prepare_cached(
                    "SELECT id FROM accounts WHERE deleting = 1 ORDER BY created_at, rowid",
                )?
                .query_and_then([], |row| parse(&text(row, 0)?, "account id"))?
                .collect()
            })
            .await?)
    }
}

/// The next `limit` messages of the account (oldest rows first), with
/// everything that hangs off them; at none left, the account itself.
fn delete_account_batch(
    conn: &Connection,
    id: AccountId,
    limit: u32,
) -> Result<DeletionStep, StorageError> {
    let deleting: Option<bool> = first_row(
        &mut conn.prepare_cached("SELECT deleting FROM accounts WHERE id = ?1")?,
        [id.to_string()],
        |row| Ok(row.get(0)?),
    )?;
    match deleting {
        None => return Err(StorageError::NotFound("account")),
        Some(false) => {
            return Err(StorageError::InvalidValue(
                "the account's deletion was not begun",
            ));
        }
        Some(true) => {}
    }
    if limit == 0 {
        return Err(StorageError::InvalidValue("a batch needs a limit"));
    }
    let batch: Vec<MessageId> = conn
        .prepare_cached("SELECT id FROM messages WHERE account_id = ?1 ORDER BY seq LIMIT ?2")?
        .query_and_then(params![id.to_string(), i64::from(limit)], |row| {
            parse(&text(row, 0)?, "message id")
        })?
        .collect::<Result<_, StorageError>>()?;
    let mut blobs = remove_messages(conn, &batch)?;
    let remaining = message_count(conn, id)?;
    if remaining == 0 {
        // Conversations, drafts, folders, cursors and unreadable records go
        // with it (ON DELETE CASCADE).
        blobs.extend(draft_blobs(conn, id)?);
        conn.execute("DELETE FROM accounts WHERE id = ?1", [id.to_string()])?;
        prune_contacts(conn)?;
        prune_joined(conn)?;
        prune_confirmed(conn)?;
    }
    Ok(DeletionStep {
        blobs,
        remaining,
        done: remaining == 0,
    })
}

/// Whether `wanted` is an address the user writes from, on any account.
pub(super) fn is_own(conn: &Connection, wanted: &EmailAddress) -> Result<bool, StorageError> {
    let mut accounts = conn.prepare_cached("SELECT address, aliases FROM accounts")?;
    for row in accounts.query_and_then([], |row| -> Result<_, StorageError> {
        let mut own = decode_addresses(&text(row, 1)?)?;
        own.push(address(&text(row, 0)?)?);
        Ok(own)
    })? {
        if row?.contains(wanted) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn message_count(conn: &Connection, id: AccountId) -> Result<u32, StorageError> {
    let count: i64 = conn
        .prepare_cached("SELECT count(*) FROM messages WHERE account_id = ?1")?
        .query_row([id.to_string()], |row| row.get(0))?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Files of the account's drafts: the last step returns them.
fn draft_blobs(conn: &Connection, id: AccountId) -> Result<Vec<BlobId>, StorageError> {
    conn.prepare_cached(
        "SELECT a.blob_id FROM draft_attachments a JOIN drafts d USING (conversation_id)
         WHERE d.account_id = ?1",
    )?
    .query_and_then([id.to_string()], |row| parse(&text(row, 0)?, "blob id"))?
    .collect()
}

/// Inserts the account row; `Conflict` if its id or address is taken.
pub(super) fn insert_account(conn: &Connection, a: &Account) -> Result<(), StorageError> {
    conn.execute(
        &format!(
            "INSERT INTO accounts ({ACCOUNT_COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                 ?16, ?17)"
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
            encode_addresses(&a.aliases),
            a.signature,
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
    separate_own(conn, a)?;
    unblock_own(conn, a)
}

/// Every column except the identity (`id`, `address`, `created_at`).
const UPDATE_ACCOUNT_SQL: &str = "\
    UPDATE accounts SET display_name = ?2, provider = ?3, imap_host = ?4, imap_port = ?5,
        imap_security = ?6, smtp_host = ?7, smtp_port = ?8, smtp_security = ?9,
        auth_kind = ?10, auth_secret = ?11, history_days = ?12, login = ?13,
        aliases = ?14, signature = ?15
    WHERE id = ?1";

/// The account; `NotFound` if missing.
fn stored_account(conn: &Connection, id: AccountId) -> Result<Account, StorageError> {
    let sql = format!("SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE id = ?1");
    first_row(
        &mut conn.prepare_cached(&sql)?,
        [id.to_string()],
        account_from_row,
    )?
    .ok_or(StorageError::NotFound("account"))
}

/// `FolderCursor::reopen_backfill` for every folder of the account.
const REOPEN_BACKFILL_SQL: &str = "\
    UPDATE folder_cursors SET backfill_done = (COALESCE(low_uid - 1, high_uid) <= 0)
    WHERE account_id = ?1";

/// The contract of `AccountRepo::update_account`, in one transaction so
/// the address check and the update see the same row.
fn update_account(conn: &mut Connection, a: &Account) -> Result<(), StorageError> {
    let transaction = conn.transaction()?;
    let stored = stored_account(&transaction, a.id)?;
    if stored.address != a.address {
        return Err(StorageError::InvalidValue("account address"));
    }
    if a.wants_more_history_than(&stored) {
        transaction.execute(REOPEN_BACKFILL_SQL, [a.id.to_string()])?;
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
            encode_addresses(&a.aliases),
            a.signature,
        ])?;
    separate_own(&transaction, a)?;
    unblock_own(&transaction, a)?;
    if stored.aliases != a.aliases {
        refile_account(&transaction, a, &stored.aliases)?;
    }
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
