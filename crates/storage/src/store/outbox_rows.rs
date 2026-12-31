//! The rows of [`OutboxRepo`](pulse_core::ports::OutboxRepo): reading a
//! job, and saving one with what follows for its message and chat.

use std::sync::LazyLock;

use pulse_core::model::{MessageStatus, OutboxJob, OutboxState};
use pulse_core::{ConversationId, MessageId, Timestamp};
use rusqlite::{Connection, Row, params};

use super::codec::{enum_value, first_row, parse, text};
use super::rows::{load_conversation, save_conversation};
use crate::StorageError;

pub(super) const JOB_COLUMNS: &str = "id, account_id, conversation_id, message_id, message_id_header, \
     mime_blob, state, attempts, next_attempt_at, reconcile_checks, last_error, created_at, send_at";

pub(super) static INSERT_JOB_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "INSERT INTO outbox_jobs ({JOB_COLUMNS})
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"
    )
});

/// The compare-and-set of [`OutboxRepo::save_job`]: `?7` is the state the
/// caller expects to replace.
const SAVE_JOB_SQL: &str = "\
    UPDATE outbox_jobs SET state = ?2, attempts = ?3, next_attempt_at = ?4,
        reconcile_checks = ?5, last_error = ?6, send_at = ?8
    WHERE id = ?1 AND state = ?7";

/// A scheduled message's own date ([`OutboxJob::message_date`]), and what
/// follows from it for its conversation.
fn set_date(conn: &Connection, job: &OutboxJob, date: Timestamp) -> Result<(), StorageError> {
    conn.prepare_cached("UPDATE messages SET date = ?2 WHERE id = ?1")?
        .execute(params![job.message_id.to_string(), date.as_millis()])?;
    // Not the job's: the message may have moved while it was on its way.
    let chat = first_row(
        &mut conn.prepare_cached("SELECT conversation_id FROM messages WHERE id = ?1")?,
        [job.message_id.to_string()],
        |row| parse(&text(row, 0)?, "conversation id"),
    )?;
    let chat: ConversationId = chat.ok_or(StorageError::NotFound("message"))?;
    let mut conversation = load_conversation(conn, chat)?;
    let last: Option<i64> = conn
        .prepare_cached("SELECT max(date) FROM messages WHERE conversation_id = ?1")?
        .query_row([chat.to_string()], |row| row.get(0))?;
    conversation.last_message_at = last.map(Timestamp::from_millis);
    if job.state == OutboxState::Accepted {
        conversation.scheduled_message_sent(date);
    }
    save_conversation(conn, &conversation)
}

/// The contract of [`OutboxRepo::save_job`], inside the caller's
/// transaction.
pub(super) fn save_job(
    conn: &Connection,
    job: &OutboxJob,
    expected: OutboxState,
) -> Result<(), StorageError> {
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
    set_status(conn, job.message_id, job.message_status())?;
    match job.message_date() {
        Some(date) => set_date(conn, job, date),
        None => Ok(()),
    }
}

pub(super) fn set_status(
    conn: &Connection,
    id: MessageId,
    status: MessageStatus,
) -> Result<(), StorageError> {
    conn.prepare_cached("UPDATE messages SET status = ?2 WHERE id = ?1")?
        .execute(params![id.to_string(), status.as_str()])?;
    Ok(())
}

pub(super) fn job_from_row(row: &Row<'_>) -> Result<OutboxJob, StorageError> {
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
