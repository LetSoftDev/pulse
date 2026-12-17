//! [`SyncStateRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::FolderCursor;
use pulse_core::ports::SyncStateRepo;
use pulse_core::{AccountId, CoreResult};
use rusqlite::{Connection, params};

use super::SqliteStore;
use super::codec::{first_row, parse, text, to_i64, to_u64};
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

#[async_trait]
impl SyncStateRepo for SqliteStore {
    async fn cursor(&self, account: AccountId, folder: &str) -> CoreResult<Option<FolderCursor>> {
        let folder = folder.to_owned();
        Ok(self
            .db
            .call(move |conn| {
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
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }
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
