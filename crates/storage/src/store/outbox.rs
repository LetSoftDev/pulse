//! [`OutboxRepo`] on SQLite (spec §5).

use std::sync::LazyLock;

use async_trait::async_trait;
use pulse_core::model::{Direction, Draft, IngestBatch, MessageStatus, OutboxJob, OutboxState};
use pulse_core::ports::{OutboxRepo, QueuedSend, Typed};
use pulse_core::{AccountId, BlobId, CoreResult, MessageId, OutboxJobId, Timestamp};
use rusqlite::{Connection, Row, params};

use super::SqliteStore;
use super::accounts::require_account;
use super::codec::{enum_value, first_row, id_list, limit, parse, text};
use super::drafts::{check_draft, draft_updated_at, load_draft, replace_draft, take_draft};
use super::ingest::{existing_seq, insert_new};
use crate::StorageError;

const JOB_COLUMNS: &str = "id, account_id, conversation_id, message_id, message_id_header, \
     mime_blob, state, attempts, next_attempt_at, reconcile_checks, last_error, created_at, send_at";

static INSERT_JOB_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "INSERT INTO outbox_jobs ({JOB_COLUMNS})
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"
    )
});

/// Insertion order (`rowid`) breaks ties, like the in-memory store.
static DUE_JOBS_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {JOB_COLUMNS} FROM outbox_jobs
         WHERE state IN ('queued', 'uncertain') AND next_attempt_at <= ?1
           AND account_id IN (SELECT value FROM json_each(?3))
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
        reconcile_checks = ?5, last_error = ?6, send_at = ?8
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
            .read(move |conn| {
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

    async fn jobs_for_messages(&self, ids: &[MessageId]) -> CoreResult<Vec<OutboxJob>> {
        let ids = id_list(ids);
        Ok(self
            .db
            .read(move |conn| {
                let sql = format!(
                    "SELECT {JOB_COLUMNS} FROM outbox_jobs
                     WHERE message_id IN (SELECT value FROM json_each(?1))"
                );
                conn.prepare_cached(&sql)?
                    .query_and_then([ids], job_from_row)?
                    .collect()
            })
            .await?)
    }

    async fn job_for_message(&self, message: MessageId) -> CoreResult<Option<OutboxJob>> {
        Ok(self
            .db
            .read(move |conn| {
                let sql = format!("SELECT {JOB_COLUMNS} FROM outbox_jobs WHERE message_id = ?1");
                first_row(
                    &mut conn.prepare_cached(&sql)?,
                    [message.to_string()],
                    job_from_row,
                )
            })
            .await?)
    }

    async fn due_jobs(
        &self,
        now: Timestamp,
        limit_count: u32,
        accounts: &[AccountId],
    ) -> CoreResult<Vec<OutboxJob>> {
        let accounts = id_list(accounts);
        Ok(self
            .db
            .read(move |conn| {
                conn.prepare_cached(&DUE_JOBS_SQL)?
                    .query_and_then(
                        params![now.as_millis(), limit(limit_count), accounts],
                        job_from_row,
                    )?
                    .collect()
            })
            .await?)
    }

    async fn jobs_in_state(&self, state: OutboxState) -> CoreResult<Vec<OutboxJob>> {
        Ok(self
            .db
            .read(move |conn| {
                conn.prepare_cached(&JOBS_IN_STATE_SQL)?
                    .query_and_then([state.as_str()], job_from_row)?
                    .collect()
            })
            .await?)
    }

    async fn next_attempt_at(&self, accounts: &[AccountId]) -> CoreResult<Option<Timestamp>> {
        let accounts = id_list(accounts);
        Ok(self
            .db
            .read(move |conn| {
                let millis: Option<i64> = conn
                    .prepare_cached(
                        "SELECT min(next_attempt_at) FROM outbox_jobs
                         WHERE state IN ('queued', 'uncertain')
                           AND account_id IN (SELECT value FROM json_each(?1))",
                    )?
                    .query_row([accounts], |row| row.get(0))?;
                Ok(millis.map(Timestamp::from_millis))
            })
            .await?)
    }

    async fn count_jobs(&self, account: AccountId, state: OutboxState) -> CoreResult<u32> {
        Ok(self
            .db
            .read(move |conn| {
                let count: i64 = conn
                    .prepare_cached(
                        "SELECT count(*) FROM outbox_jobs WHERE account_id = ?1 AND state = ?2",
                    )?
                    .query_row(params![account.to_string(), state.as_str()], |row| {
                        row.get(0)
                    })?;
                Ok(u32::try_from(count).unwrap_or(u32::MAX))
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

    async fn cancel_job(&self, id: OutboxJobId, returned: &Draft) -> CoreResult<BlobId> {
        let mut returned = returned.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let sql = format!("SELECT {JOB_COLUMNS} FROM outbox_jobs WHERE id = ?1");
                let job = first_row(
                    &mut transaction.prepare_cached(&sql)?,
                    [id.to_string()],
                    job_from_row,
                )?
                .ok_or(StorageError::NotFound("outbox job"))?;
                if !job.can_cancel() {
                    return Err(StorageError::InvalidValue(
                        "the message may already be on its way",
                    ));
                }
                if returned.conversation_id != job.conversation_id {
                    return Err(StorageError::InvalidValue(
                        "the draft belongs to another conversation",
                    ));
                }
                if let Some(typed) = typed(&transaction, &job)? {
                    returned.body_text = typed.text;
                    returned.reply_to = typed.reply_to;
                }
                // Merged here, in the transaction: a draft saved between a
                // caller's read and this write is never overwritten.
                let mut draft = match load_draft(&transaction, job.conversation_id)? {
                    Some(current) => current.merged_with(returned),
                    None => returned,
                };
                if draft.reply_to == Some(job.message_id) {
                    draft.reply_to = None;
                }
                check_draft(&transaction, &draft)?;
                replace_draft(&transaction, &draft)?;
                // The job, recipients, attachments and the index entry go
                // with the message (ON DELETE CASCADE, FTS trigger).
                transaction.execute(
                    "DELETE FROM messages WHERE id = ?1",
                    [job.message_id.to_string()],
                )?;
                transaction.execute(FORGET_MESSAGE_SQL, [job.conversation_id.to_string()])?;
                transaction.commit()?;
                Ok(job.mime_blob)
            })
            .await?)
    }
}

/// What the user typed for `job`, if it was kept. A reply target that was
/// deleted meanwhile is `NULL` (its foreign key).
fn typed(conn: &Connection, job: &OutboxJob) -> Result<Option<Typed>, StorageError> {
    first_row(
        &mut conn.prepare_cached(
            "SELECT typed_text, typed_reply_to FROM outbox_jobs
             WHERE id = ?1 AND typed_text IS NOT NULL",
        )?,
        [job.id.to_string()],
        |row| {
            let reply_to: Option<String> = row.get(1)?;
            Ok(Typed {
                text: text(row, 0)?,
                reply_to: reply_to.map(|id| parse(&id, "message id")).transpose()?,
            })
        },
    )
}

/// A scheduled message's own date, and its conversation's last date with it
/// ([`OutboxJob::message_date`]).
fn set_date(conn: &Connection, message: MessageId, date: Timestamp) -> Result<(), StorageError> {
    let message = message.to_string();
    conn.prepare_cached("UPDATE messages SET date = ?2 WHERE id = ?1")?
        .execute(params![message, date.as_millis()])?;
    conn.prepare_cached(
        "UPDATE conversations SET last_message_at =
             (SELECT max(date) FROM messages WHERE conversation_id = conversations.id)
         WHERE id = (SELECT conversation_id FROM messages WHERE id = ?1)",
    )?
    .execute([message])?;
    Ok(())
}

/// A conversation's counters after one of its messages was deleted.
/// `has_direct` and `user_sent` stay: they only ever decide the category
/// towards "Chat", which writing to someone asked for anyway.
const FORGET_MESSAGE_SQL: &str = "\
    UPDATE conversations SET message_count = message_count - 1,
        last_message_at = (SELECT max(date) FROM messages WHERE conversation_id = ?1)
    WHERE id = ?1";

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
    if let Some(updated_at) = send.clears_draft
        && draft_updated_at(conn, conversation_id)? == Some(updated_at)
    {
        take_draft(conn, conversation_id)?;
    }
    set_status(conn, message_id, MessageStatus::Sending)?;
    let job = OutboxJob::new(
        send.account_id,
        conversation_id,
        message_id,
        header.clone(),
        send.mime_blob,
        send.now,
    )
    .due_at(send.due)
    .scheduled_at(send.send_at);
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
        job.send_at.map(Timestamp::as_millis),
    ])?;
    if let Some(typed) = &send.typed {
        conn.execute(
            "UPDATE outbox_jobs SET typed_text = ?2,
                 typed_reply_to = (SELECT id FROM messages WHERE id = ?3)
             WHERE id = ?1",
            params![
                job.id.to_string(),
                typed.text,
                typed.reply_to.map(|id| id.to_string()),
            ],
        )?;
    }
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
        job.send_at.map(Timestamp::as_millis),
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
    let message = parse(&message, "message id")?;
    set_status(conn, message, job.message_status())?;
    match job.message_date() {
        Some(date) => set_date(conn, message, date),
        None => Ok(()),
    }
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
        send_at: row.get::<_, Option<i64>>(12)?.map(Timestamp::from_millis),
    })
}
