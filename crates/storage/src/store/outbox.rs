//! [`OutboxRepo`] on SQLite (spec §5).

use std::sync::LazyLock;

use async_trait::async_trait;
use pulse_core::model::{Direction, IngestBatch, MessageStatus, OutboxJob, OutboxState};
use pulse_core::ports::{OutboxRepo, QueuedSend};
use pulse_core::{BlobId, CoreResult, MessageId, OutboxJobId, Timestamp};
use rusqlite::{Connection, Row, params};

use super::SqliteStore;
use super::accounts::require_account;
use super::codec::{enum_value, first_row, limit, parse, text};
use super::messages::{existing_seq, insert_new};
use crate::StorageError;

const JOB_COLUMNS: &str = "id, account_id, conversation_id, message_id, message_id_header, \
     mime_blob, state, attempts, next_attempt_at, reconcile_checks, last_error, created_at";

static INSERT_JOB_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "INSERT INTO outbox_jobs ({JOB_COLUMNS})
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
    )
});

/// Insertion order (`rowid`) breaks ties, like the in-memory store.
static DUE_JOBS_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {JOB_COLUMNS} FROM outbox_jobs
         WHERE state IN ('queued', 'uncertain') AND next_attempt_at <= ?1
         ORDER BY next_attempt_at, created_at, rowid LIMIT ?2"
    )
});

static JOBS_IN_STATE_SQL: LazyLock<String> = LazyLock::new(|| {
    format!("SELECT {JOB_COLUMNS} FROM outbox_jobs WHERE state = ?1 ORDER BY created_at, rowid")
});

/// The compare-and-set of [`OutboxRepo::save_job`]: `?7` is the state the
/// caller expects to replace.
const SAVE_JOB_SQL: &str = "\
    UPDATE outbox_jobs SET state = ?2, attempts = ?3, next_attempt_at = ?4,
        reconcile_checks = ?5, last_error = ?6
    WHERE id = ?1 AND state = ?7";

#[async_trait]
impl OutboxRepo for SqliteStore {
    async fn enqueue(&self, send: &QueuedSend) -> CoreResult<OutboxJob> {
        let send = send.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let job = enqueue(&transaction, &send)?;
                transaction.commit()?;
                Ok(job)
            })
            .await?)
    }

    async fn outbox_job(&self, id: OutboxJobId) -> CoreResult<OutboxJob> {
        Ok(self
            .db
            .call(move |conn| {
                let sql = format!("SELECT {JOB_COLUMNS} FROM outbox_jobs WHERE id = ?1");
                first_row(
                    &mut conn.prepare_cached(&sql)?,
                    [id.to_string()],
                    job_from_row,
                )?
                .ok_or(StorageError::NotFound("outbox job"))
            })
            .await?)
    }

    async fn job_for_message(&self, message: MessageId) -> CoreResult<Option<OutboxJob>> {
        Ok(self
            .db
            .call(move |conn| {
                let sql = format!("SELECT {JOB_COLUMNS} FROM outbox_jobs WHERE message_id = ?1");
                first_row(
                    &mut conn.prepare_cached(&sql)?,
                    [message.to_string()],
                    job_from_row,
                )
            })
            .await?)
    }

    async fn due_jobs(&self, now: Timestamp, limit_count: u32) -> CoreResult<Vec<OutboxJob>> {
        Ok(self
            .db
            .call(move |conn| {
                conn.prepare_cached(&DUE_JOBS_SQL)?
                    .query_and_then(params![now.as_millis(), limit(limit_count)], job_from_row)?
                    .collect()
            })
            .await?)
    }

    async fn jobs_in_state(&self, state: OutboxState) -> CoreResult<Vec<OutboxJob>> {
        Ok(self
            .db
            .call(move |conn| {
                conn.prepare_cached(&JOBS_IN_STATE_SQL)?
                    .query_and_then([state.as_str()], job_from_row)?
                    .collect()
            })
            .await?)
    }

    async fn next_attempt_at(&self) -> CoreResult<Option<Timestamp>> {
        Ok(self
            .db
            .call(|conn| {
                let millis: Option<i64> = conn
                    .prepare_cached(
                        "SELECT min(next_attempt_at) FROM outbox_jobs
                         WHERE state IN ('queued', 'uncertain')",
                    )?
                    .query_row([], |row| row.get(0))?;
                Ok(millis.map(Timestamp::from_millis))
            })
            .await?)
    }

    async fn save_job(&self, job: &OutboxJob, expected: OutboxState) -> CoreResult<()> {
        let job = job.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                save_job(&transaction, &job, expected)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn remove_job(&self, id: OutboxJobId) -> CoreResult<BlobId> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let row: Option<(String, String)> = first_row(
                    &mut transaction
                        .prepare_cached("SELECT state, mime_blob FROM outbox_jobs WHERE id = ?1")?,
                    [id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                let (state, blob) = row.ok_or(StorageError::NotFound("outbox job"))?;
                if state != OutboxState::Accepted.as_str() {
                    return Err(StorageError::InvalidValue("outbox job not yet sent"));
                }
                transaction.execute("DELETE FROM outbox_jobs WHERE id = ?1", [id.to_string()])?;
                transaction.commit()?;
                parse(&blob, "blob id")
            })
            .await?)
    }
}

/// The contract of [`OutboxRepo::enqueue`], inside the caller's
/// transaction: the message is filed exactly like an ingested one, then
/// marked `Sending` and given its job.
fn enqueue(conn: &Connection, send: &QueuedSend) -> Result<OutboxJob, StorageError> {
    if send.message.filing.direction != Direction::Outgoing {
        return Err(StorageError::InvalidValue("only outgoing mail is sent"));
    }
    require_account(conn, send.account_id)?;
    let header = &send.message.message_id_header;
    if existing_seq(conn, send.account_id, header)?.is_some() {
        return Err(StorageError::InvalidValue("message already stored"));
    }
    let batch = IngestBatch {
        account_id: send.account_id,
        unreadable: Vec::new(),
        messages: vec![send.message.clone()],
        cursor: None,
        received_at: send.now,
    };
    let (_, message_id, conversation_id) = insert_new(conn, &batch, &send.message)?;
    set_status(conn, message_id, MessageStatus::Sending)?;
    let job = OutboxJob::new(
        send.account_id,
        conversation_id,
        message_id,
        header.clone(),
        send.mime_blob,
        send.now,
    );
    conn.prepare_cached(&INSERT_JOB_SQL)?.execute(params![
        job.id.to_string(),
        job.account_id.to_string(),
        job.conversation_id.to_string(),
        job.message_id.to_string(),
        job.message_id_header,
        job.mime_blob.to_string(),
        job.state.as_str(),
        job.attempts,
        job.next_attempt_at.map(Timestamp::as_millis),
        job.reconcile_checks,
        job.last_error,
        job.created_at.as_millis(),
    ])?;
    Ok(job)
}

/// The contract of [`OutboxRepo::save_job`], inside the caller's
/// transaction.
fn save_job(conn: &Connection, job: &OutboxJob, expected: OutboxState) -> Result<(), StorageError> {
    if !expected.may_become(job.state) {
        return Err(StorageError::InvalidValue(
            "the outbox state machine forbids this move",
        ));
    }
    let changed = conn.prepare_cached(SAVE_JOB_SQL)?.execute(params![
        job.id.to_string(),
        job.state.as_str(),
        job.attempts,
        job.next_attempt_at.map(Timestamp::as_millis),
        job.reconcile_checks,
        job.last_error,
        expected.as_str(),
    ])?;
    if changed == 0 {
        let exists = first_row(
            &mut conn.prepare_cached("SELECT 1 FROM outbox_jobs WHERE id = ?1")?,
            [job.id.to_string()],
            |_| Ok(()),
        )?;
        return Err(match exists {
            Some(()) => StorageError::InvalidValue("outbox job changed meanwhile"),
            None => StorageError::NotFound("outbox job"),
        });
    }
    let message: String = conn
        .prepare_cached("SELECT message_id FROM outbox_jobs WHERE id = ?1")?
        .query_row([job.id.to_string()], |row| row.get(0))?;
    set_status(conn, parse(&message, "message id")?, job.message_status())
}

fn set_status(conn: &Connection, id: MessageId, status: MessageStatus) -> Result<(), StorageError> {
    conn.prepare_cached("UPDATE messages SET status = ?2 WHERE id = ?1")?
        .execute(params![id.to_string(), status.as_str()])?;
    Ok(())
}

fn job_from_row(row: &Row<'_>) -> Result<OutboxJob, StorageError> {
    Ok(OutboxJob {
        id: parse(&text(row, 0)?, "outbox job id")?,
        account_id: parse(&text(row, 1)?, "account id")?,
        conversation_id: parse(&text(row, 2)?, "conversation id")?,
        message_id: parse(&text(row, 3)?, "message id")?,
        message_id_header: row.get(4)?,
        mime_blob: parse(&text(row, 5)?, "blob id")?,
        state: enum_value(&text(row, 6)?, OutboxState::parse, "outbox state")?,
        attempts: row.get(7)?,
        next_attempt_at: row.get::<_, Option<i64>>(8)?.map(Timestamp::from_millis),
        reconcile_checks: row.get(9)?,
        last_error: row.get(10)?,
        created_at: Timestamp::from_millis(row.get(11)?),
    })
}
