//! [`BlobRefRepo`] on SQLite: the attachment cache (spec §6).

use async_trait::async_trait;
use pulse_core::ports::BlobRefRepo;
use pulse_core::{AttachmentId, BlobId, CoreResult};
use rusqlite::params;

use super::SqliteStore;
use super::codec::{id_list, parse, text, to_i64};

/// Downloaded attachments past the cache limit: a running sum of their
/// sizes from the kept ones (`?2`, a JSON array of ids) and then the most
/// recently used down, ties by id, as the in-memory store orders them.
/// Kept ones are never returned. `?1` is the limit in bytes.
const OVER_THE_LIMIT_SQL: &str = "\
    WITH listed AS (
        SELECT id, blob_id, blob_bytes, blob_used_at,
               id IN (SELECT value FROM json_each(?2)) AS pinned
        FROM attachments WHERE blob_id IS NOT NULL),
    cached AS (
        SELECT id, blob_id, pinned, SUM(blob_bytes) OVER (
            ORDER BY pinned DESC, blob_used_at DESC, id DESC
            ROWS UNBOUNDED PRECEDING) AS kept
        FROM listed)
    SELECT id, blob_id FROM cached WHERE kept > ?1 AND NOT pinned";

/// Every blob a row refers to, of every account.
const BLOBS_IN_USE_SQL: &str = "\
    SELECT blob_id FROM attachments WHERE blob_id IS NOT NULL
    UNION ALL SELECT mime_blob FROM outbox_jobs
    UNION ALL SELECT blob_id FROM draft_attachments";

#[async_trait]
impl BlobRefRepo for SqliteStore {
    async fn blobs_in_use(&self) -> CoreResult<Vec<BlobId>> {
        Ok(self
            .db
            .read(|conn| {
                conn.prepare_cached(BLOBS_IN_USE_SQL)?
                    .query_and_then([], |row| parse(&text(row, 0)?, "blob id"))?
                    .collect()
            })
            .await?)
    }

    async fn evict_attachments(
        &self,
        max_bytes: u64,
        keep: &[AttachmentId],
    ) -> CoreResult<Vec<BlobId>> {
        let max_bytes = to_i64(max_bytes, "cache limit").unwrap_or(i64::MAX);
        let keep = id_list(keep);
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let evicted: Vec<(String, String)> = transaction
                    .prepare_cached(OVER_THE_LIMIT_SQL)?
                    .query_map(params![max_bytes, keep], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })?
                    .collect::<Result<_, _>>()?;
                let mut forget = transaction.prepare_cached(
                    "UPDATE attachments SET blob_id = NULL, blob_bytes = 0, blob_used_at = NULL
                     WHERE id = ?1",
                )?;
                let mut blobs = Vec::with_capacity(evicted.len());
                for (id, blob) in &evicted {
                    forget.execute(params![id])?;
                    blobs.push(parse(blob, "blob id")?);
                }
                drop(forget);
                transaction.commit()?;
                Ok(blobs)
            })
            .await?)
    }
}
