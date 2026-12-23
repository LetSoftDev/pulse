//! [`SyncStateRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::{
    Folder, FolderCursor, FolderRole, MessageLocation, UnreadableMessage, UnreadableReason,
};
use pulse_core::ports::SyncStateRepo;
use pulse_core::{AccountId, CoreResult, MessageId, Timestamp};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::{enum_value, first_row, parse, text, to_i64, to_u64};
use crate::StorageError;

const SELECT_CURSOR_SQL: &str = "\
    SELECT account_id, folder, uidvalidity, high_uid, low_uid, backfill_done, highest_modseq
    FROM folder_cursors WHERE account_id = ?1 AND folder = ?2";

const SAVE_CURSOR_SQL: &str = "\
    INSERT INTO folder_cursors
        (account_id, folder, uidvalidity, high_uid, low_uid, backfill_done, highest_modseq)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
    ON CONFLICT (account_id, folder) DO UPDATE SET
        uidvalidity = excluded.uidvalidity, high_uid = excluded.high_uid,
        low_uid = excluded.low_uid, backfill_done = excluded.backfill_done,
        highest_modseq = excluded.highest_modseq";

const LOCATED_IN_SQL: &str = "\
    SELECT l.uid, m.id FROM message_locations l JOIN messages m ON m.seq = l.message_seq
    WHERE l.account_id = ?1 AND l.folder = ?2 AND l.uidvalidity = ?3 ORDER BY l.uid";

#[async_trait]
impl SyncStateRepo for SqliteStore {
    async fn cursor(&self, account: AccountId, folder: &str) -> CoreResult<Option<FolderCursor>> {
        let folder = folder.to_owned();
        Ok(self
            .db
            .read(move |conn| {
                first_row(
                    &mut conn.prepare_cached(SELECT_CURSOR_SQL)?,
                    params![account.to_string(), folder],
                    |row| {
                        Ok(FolderCursor {
                            account_id: parse(&text(row, 0)?, "account id")?,
                            folder: row.get(1)?,
                            uidvalidity: row.get(2)?,
                            high_uid: row.get(3)?,
                            low_uid: row.get(4)?,
                            backfill_done: row.get(5)?,
                            highest_modseq: row
                                .get::<_, Option<i64>>(6)?
                                .map(|value| to_u64(value, "highest modseq"))
                                .transpose()?,
                        })
                    },
                )
            })
            .await?)
    }

    async fn reset_folder(&self, account: AccountId, folder: &str) -> CoreResult<()> {
        let folder = folder.to_owned();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let account = account.to_string();
                transaction.execute(
                    "DELETE FROM folder_cursors WHERE account_id = ?1 AND folder = ?2",
                    params![account, folder],
                )?;
                transaction.execute(
                    "DELETE FROM message_locations WHERE account_id = ?1 AND folder = ?2",
                    params![account, folder],
                )?;
                transaction.execute(
                    "DELETE FROM unreadable_messages WHERE account_id = ?1 AND folder = ?2",
                    params![account, folder],
                )?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn located_in(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
    ) -> CoreResult<Vec<(u32, MessageId)>> {
        let folder = folder.to_owned();
        Ok(self
            .db
            .read(move |conn| {
                conn.prepare_cached(LOCATED_IN_SQL)?
                    .query_and_then(params![account.to_string(), folder, uidvalidity], |row| {
                        Ok((row.get(0)?, parse(&text(row, 1)?, "message id")?))
                    })?
                    .collect()
            })
            .await?)
    }

    async fn move_location(
        &self,
        account: AccountId,
        from: &MessageLocation,
        to: Option<&MessageLocation>,
    ) -> CoreResult<()> {
        let (from, to) = (from.clone(), to.cloned());
        Ok(self
            .db
            .call(move |conn| move_location(conn, account, &from, to.as_ref()))
            .await?)
    }

    async fn save_folders(&self, account: AccountId, folders: &[Folder]) -> CoreResult<()> {
        Folder::check_list(folders)?;
        let folders = folders.to_vec();
        Ok(self
            .db
            .call(move |conn| save_folders(conn, account, &folders))
            .await?)
    }

    async fn folders(&self, account: AccountId) -> CoreResult<Vec<Folder>> {
        Ok(self
            .db
            .read(move |conn| {
                conn.prepare_cached(
                    "SELECT name, role FROM folders WHERE account_id = ?1 ORDER BY name",
                )?
                .query_and_then([account.to_string()], |row| {
                    let role: Option<String> = row.get(1)?;
                    Ok(Folder {
                        name: row.get(0)?,
                        role: role
                            .map(|role| enum_value(&role, FolderRole::parse, "folder role"))
                            .transpose()?,
                    })
                })?
                .collect()
            })
            .await?)
    }

    async fn unreadable_messages(&self, account: AccountId) -> CoreResult<Vec<UnreadableMessage>> {
        Ok(self
            .db
            .read(move |conn| {
                let sql = format!(
                    "SELECT {UNREADABLE_COLUMNS} FROM unreadable_messages
                     WHERE account_id = ?1 ORDER BY folder, uidvalidity, uid"
                );
                conn.prepare_cached(&sql)?
                    .query_and_then([account.to_string()], unreadable_from_row)?
                    .collect()
            })
            .await?)
    }

    async fn unreadable_due(
        &self,
        account: AccountId,
        folder: &str,
        now: Timestamp,
    ) -> CoreResult<Vec<UnreadableMessage>> {
        let folder = folder.to_owned();
        Ok(self
            .db
            .read(move |conn| {
                let sql = format!(
                    "SELECT {UNREADABLE_COLUMNS} FROM unreadable_messages
                     WHERE account_id = ?1 AND folder = ?2 AND next_retry_at <= ?3
                     ORDER BY uid"
                );
                conn.prepare_cached(&sql)?
                    .query_and_then(
                        params![account.to_string(), folder, now.as_millis()],
                        unreadable_from_row,
                    )?
                    .collect()
            })
            .await?)
    }

    async fn next_unreadable_retry(
        &self,
        account: AccountId,
        folder: &str,
        after: Timestamp,
    ) -> CoreResult<Option<Timestamp>> {
        let folder = folder.to_owned();
        Ok(self
            .db
            .read(move |conn| {
                let next: Option<i64> = conn
                    .prepare_cached(
                        "SELECT min(next_retry_at) FROM unreadable_messages
                         WHERE account_id = ?1 AND folder = ?2 AND next_retry_at > ?3",
                    )?
                    .query_row(
                        params![account.to_string(), folder, after.as_millis()],
                        |row| row.get(0),
                    )?;
                Ok(next.map(Timestamp::from_millis))
            })
            .await?)
    }

    async fn forget_unreadable(
        &self,
        account: AccountId,
        location: &MessageLocation,
    ) -> CoreResult<()> {
        let location = location.clone();
        Ok(self
            .db
            .call(move |conn| forget_unreadable(conn, account, &location))
            .await?)
    }
}

/// The contract of `SyncStateRepo::move_location`.
fn move_location(
    conn: &mut Connection,
    account: AccountId,
    from: &MessageLocation,
    to: Option<&MessageLocation>,
) -> Result<(), StorageError> {
    let transaction = conn.transaction()?;
    let account = account.to_string();
    if let Some(to) = to {
        // `OR IGNORE`: a message known at `to` stays, and `from` goes below.
        transaction.execute(
            "UPDATE OR IGNORE message_locations SET folder = ?5, uidvalidity = ?6, uid = ?7
             WHERE account_id = ?1 AND folder = ?2 AND uidvalidity = ?3 AND uid = ?4",
            params![
                account,
                from.folder,
                from.uidvalidity,
                from.uid,
                to.folder,
                to.uidvalidity,
                to.uid
            ],
        )?;
    }
    if to != Some(from) {
        transaction.execute(
            "DELETE FROM message_locations
             WHERE account_id = ?1 AND folder = ?2 AND uidvalidity = ?3 AND uid = ?4",
            params![account, from.folder, from.uidvalidity, from.uid],
        )?;
    }
    transaction.commit()?;
    Ok(())
}

const UNREADABLE_COLUMNS: &str =
    "folder, uidvalidity, uid, reason, found_at, attempts, next_retry_at, arrived";

fn unreadable_from_row(row: &rusqlite::Row<'_>) -> Result<UnreadableMessage, StorageError> {
    Ok(UnreadableMessage {
        location: MessageLocation {
            folder: row.get(0)?,
            uidvalidity: row.get(1)?,
            uid: row.get(2)?,
        },
        reason: enum_value(&text(row, 3)?, UnreadableReason::parse, "reason")?,
        found_at: Timestamp::from_millis(row.get(4)?),
        attempts: row.get(5)?,
        next_retry_at: row.get::<_, Option<i64>>(6)?.map(Timestamp::from_millis),
        arrived: row.get(7)?,
    })
}

/// Drops the unreadable record at `location`, if any: the message was
/// stored, or is gone from the server.
pub(super) fn forget_unreadable(
    conn: &Connection,
    account: AccountId,
    location: &MessageLocation,
) -> Result<(), StorageError> {
    conn.prepare_cached(
        "DELETE FROM unreadable_messages
         WHERE account_id = ?1 AND folder = ?2 AND uidvalidity = ?3 AND uid = ?4",
    )?
    .execute(params![
        account.to_string(),
        location.folder,
        location.uidvalidity,
        location.uid
    ])?;
    Ok(())
}

/// Records one unreadable message. A record at the same place is replaced
/// by a later failure of it (as many tries or more), never by a fresh
/// first failure, which would restart its retries. It keeps the time it
/// was first found (the `Unavailable` retry gap grows with its age), and
/// once found among arriving mail it stays marked so.
pub(super) fn save_unreadable(
    conn: &Connection,
    account: AccountId,
    unreadable: &UnreadableMessage,
) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO unreadable_messages
             (account_id, folder, uidvalidity, uid, reason, found_at, attempts, next_retry_at,
              arrived)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (account_id, folder, uidvalidity, uid) DO UPDATE SET
             reason = excluded.reason,
             found_at = min(excluded.found_at, unreadable_messages.found_at),
             attempts = excluded.attempts,
             next_retry_at = excluded.next_retry_at,
             arrived = max(excluded.arrived, unreadable_messages.arrived)
         WHERE excluded.attempts >= unreadable_messages.attempts",
    )?
    .execute(params![
        account.to_string(),
        unreadable.location.folder,
        unreadable.location.uidvalidity,
        unreadable.location.uid,
        unreadable.reason.as_str(),
        unreadable.found_at.as_millis(),
        unreadable.attempts,
        unreadable.next_retry_at.map(|at| at.as_millis()),
        unreadable.arrived,
    ])?;
    Ok(())
}

/// Replaces the list in one transaction, so readers never see half of it.
fn save_folders(
    conn: &mut Connection,
    account: AccountId,
    folders: &[Folder],
) -> Result<(), StorageError> {
    let transaction = conn.transaction()?;
    let account = account.to_string();
    let exists = first_row(
        &mut transaction.prepare_cached("SELECT 1 FROM accounts WHERE id = ?1")?,
        [&account],
        |_| Ok(()),
    )?;
    if exists.is_none() {
        return Err(StorageError::NotFound("account"));
    }
    transaction.execute("DELETE FROM folders WHERE account_id = ?1", [&account])?;
    let mut insert = transaction
        .prepare_cached("INSERT INTO folders (account_id, name, role) VALUES (?1, ?2, ?3)")?;
    for folder in folders {
        insert.execute(params![
            account,
            folder.name,
            folder.role.map(|role| role.as_str())
        ])?;
    }
    drop(insert);
    transaction.commit()?;
    Ok(())
}

/// Inserts or replaces the cursor of one folder (no other table references
/// cursors, so the upsert has no cascade risk).
pub(super) fn save_cursor(conn: &Connection, cursor: &FolderCursor) -> Result<(), StorageError> {
    conn.prepare_cached(SAVE_CURSOR_SQL)?.execute(params![
        cursor.account_id.to_string(),
        cursor.folder,
        cursor.uidvalidity,
        cursor.high_uid,
        cursor.low_uid,
        cursor.backfill_done,
        cursor
            .highest_modseq
            .map(|value| to_i64(value, "highest modseq"))
            .transpose()?,
    ])?;
    Ok(())
}
