//! [`ImageSenderRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::CoreResult;
use pulse_core::model::ImageSender;
use pulse_core::ports::ImageSenderRepo;
use rusqlite::params;

use super::SqliteStore;
use super::accounts::require_account;
use super::codec::{address, parse, text};

#[async_trait]
impl ImageSenderRepo for SqliteStore {
    async fn image_senders(&self) -> CoreResult<Vec<ImageSender>> {
        Ok(self
            .db
            .read(|conn| {
                conn.prepare_cached(
                    "SELECT s.account_id, s.address FROM image_senders s
                     JOIN accounts a ON a.id = s.account_id
                     WHERE a.deleting = 0 ORDER BY s.address, a.created_at, a.rowid",
                )?
                .query_and_then([], |row| {
                    Ok(ImageSender {
                        account_id: parse(&text(row, 0)?, "account id")?,
                        address: address(&text(row, 1)?)?,
                    })
                })?
                .collect()
            })
            .await?)
    }

    async fn loads_images_from(&self, sender: &ImageSender) -> CoreResult<bool> {
        let sender = sender.clone();
        Ok(self
            .db
            // The writer, not the reader: it waits for a choice being
            // taken back, which the reader would not see yet.
            .call(move |conn| {
                Ok(conn
                    .prepare_cached(
                        "SELECT 1 FROM image_senders WHERE account_id = ?1 AND address = ?2",
                    )?
                    .exists(params![
                        sender.account_id.to_string(),
                        sender.address.as_str()
                    ])?)
            })
            .await?)
    }

    async fn set_loads_images_from(&self, sender: &ImageSender, load: bool) -> CoreResult<()> {
        let sender = sender.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                require_account(&transaction, sender.account_id)?;
                let sql = if load {
                    "INSERT OR IGNORE INTO image_senders (account_id, address) VALUES (?1, ?2)"
                } else {
                    "DELETE FROM image_senders WHERE account_id = ?1 AND address = ?2"
                };
                transaction.execute(
                    sql,
                    params![sender.account_id.to_string(), sender.address.as_str()],
                )?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }
}
