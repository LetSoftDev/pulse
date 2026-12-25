//! [`FileRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::Direction;
use pulse_core::ports::FileRepo;
use pulse_core::views::{FileItem, FileQuery, SharedFile};
use pulse_core::{CoreResult, Timestamp};
use rusqlite::Row;

use super::SqliteStore;
use super::codec::{enum_value, mailbox, parse, text};
use super::rows::attachment_from_row;
use crate::StorageError;

/// The columns `attachment_from_row` reads, then those of the message.
const FILES_SQL: &str = "\
    SELECT a.id, a.part_path, a.file_name, a.mime_type, a.size, a.blob_id,
        m.id, m.date, m.conversation_id, m.direction, m.from_address, m.from_name
    FROM attachments a
    JOIN messages m ON m.seq = a.message_seq
    WHERE (m.direction = 'in' OR m.status = 'sent')
      AND m.account_id IN (SELECT id FROM accounts WHERE deleting = 0)
    ORDER BY m.date DESC, m.seq DESC, a.position";

#[async_trait]
impl FileRepo for SqliteStore {
    async fn files(&self, query: &FileQuery) -> CoreResult<Vec<FileItem>> {
        let query = query.clone();
        Ok(self
            .db
            .read(move |conn| {
                // Filtering in Rust: SQLite's `lower()` is ASCII-only. Rows
                // are read until there are enough.
                let limit = usize::try_from(query.limit).unwrap_or(usize::MAX);
                conn.prepare_cached(FILES_SQL)?
                    .query_and_then([], file_from_row)?
                    .filter(|item| match item {
                        Ok(item) => query.matches(&item.file.meta, &item.from),
                        Err(_) => true,
                    })
                    .take(limit)
                    .collect()
            })
            .await?)
    }
}

fn file_from_row(row: &Row<'_>) -> Result<FileItem, StorageError> {
    let message_id = parse(&text(row, 6)?, "message id")?;
    let file = attachment_from_row(row, message_id)?;
    Ok(FileItem {
        file: SharedFile {
            id: file.id,
            meta: file.meta,
            date: Timestamp::from_millis(row.get(7)?),
        },
        message_id,
        conversation_id: parse(&text(row, 8)?, "conversation id")?,
        direction: enum_value(&text(row, 9)?, Direction::parse, "direction")?,
        from: mailbox(&text(row, 10)?, row.get(11)?)?,
    })
}
