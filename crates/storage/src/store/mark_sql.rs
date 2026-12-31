//! The statements of [`MarkRepo`](pulse_core::ports::MarkRepo) that are the
//! same for every mark but for its columns: one in `messages` (the mark
//! itself) and two in `message_locations`, for every server copy whether it
//! waits to be pushed, and the flag the server last had there (`NULL` if not
//! known).

use std::sync::LazyLock;

use pulse_core::model::Mark;

/// The statements for one mark.
pub(super) struct MarkSql {
    /// The marks of account `?1` that wait, with the message's state now.
    pub(super) queued: String,
    /// Queues the mark of every copy of the message `?1`.
    pub(super) queue_message: String,
    /// Queues the mark of one copy.
    pub(super) queue_copy: String,
    /// Takes the mark `?5` at a location off the queue, unless the message
    /// was marked the other way since.
    pub(super) settle: String,
    /// The server has the flag `?5` at a location.
    pub(super) set_server: String,
    /// A refused mark `?5`: the server keeps the flag it had. Where that was
    /// not known, it is the other one, or there was nothing to refuse.
    pub(super) keep_server: String,
    /// For a new copy at `?2` to `?4` of the known message `?1`, whose flag
    /// there is `?5`: its conversation, whether a mark of it waits, and
    /// whether its folder has an older copy last known to have the flag. No
    /// row if the flag is the message's state here, or does not count for it.
    pub(super) meet_copy: String,
    /// The message at a location, and whether the server's flag `?5` there is
    /// news: it differs from the last one (or it is the first one, and is
    /// set), it counts for the message, which is in the other state, and no
    /// mark of it waits to be pushed. No row: the flag is what is stored
    /// already, or nothing is stored there.
    pub(super) find_changed: String,
    /// Gives the message `?1` the state `?2`.
    pub(super) set: String,
}

/// The statements for `mark`.
pub(super) fn of(mark: Mark) -> &'static MarkSql {
    static READ: LazyLock<MarkSql> = LazyLock::new(|| {
        // The user's own messages are always read.
        MarkSql::new(
            "seen",
            "seen_pending",
            "server_seen",
            "AND m.direction = 'in'",
        )
    });
    static STAR: LazyLock<MarkSql> =
        LazyLock::new(|| MarkSql::new("starred", "star_pending", "server_starred", ""));
    match mark {
        Mark::Read => &READ,
        Mark::Star => &STAR,
    }
}

const AT: &str = "account_id = ?1 AND folder = ?2 AND uidvalidity = ?3 AND uid = ?4";

impl MarkSql {
    /// `state` is the column of `messages`, the other two are those of
    /// `message_locations`; `counts`: for which messages the server's flag does.
    fn new(state: &str, pending: &str, server: &str, counts: &str) -> Self {
        Self {
            // `INDEXED BY`: for the `ORDER BY`, SQLite would rather walk every
            // location of the account, on every sync pass.
            queued: format!(
                "SELECT l.folder, l.uidvalidity, l.uid, m.{state}
                 FROM message_locations l INDEXED BY message_locations_{pending}
                 JOIN messages m ON m.seq = l.message_seq
                 WHERE l.account_id = ?1 AND l.{pending} = 1
                 ORDER BY l.folder, l.uidvalidity, l.uid"
            ),
            queue_message: format!(
                "UPDATE message_locations SET {pending} = 1 WHERE message_seq = ?1"
            ),
            queue_copy: format!("UPDATE message_locations SET {pending} = 1 WHERE {AT}"),
            settle: format!(
                "UPDATE message_locations SET {pending} = 0
                 WHERE {AT} AND (SELECT {state} FROM messages WHERE seq = message_seq) = ?5"
            ),
            set_server: format!("UPDATE message_locations SET {server} = ?5 WHERE {AT}"),
            keep_server: format!(
                "UPDATE message_locations SET {server} = COALESCE({server}, NOT ?5) WHERE {AT}"
            ),
            meet_copy: format!(
                "SELECT m.conversation_id,
                        EXISTS (SELECT 1 FROM message_locations q
                                WHERE q.message_seq = m.seq AND q.{pending} = 1),
                        EXISTS (SELECT 1 FROM message_locations o
                                WHERE o.message_seq = m.seq AND o.folder = ?2
                                  AND o.uidvalidity = ?3 AND o.uid < ?4 AND o.{server} = 1)
                 FROM messages m WHERE m.seq = ?1 AND m.{state} <> ?5 {counts}"
            ),
            find_changed: format!(
                "SELECT m.seq, m.conversation_id,
                        (l.{server} IS NOT NULL OR ?5 = 1) AND m.{state} <> ?5 {counts}
                        AND NOT EXISTS (SELECT 1 FROM message_locations q
                                        WHERE q.message_seq = m.seq AND q.{pending} = 1)
                 FROM message_locations l JOIN messages m ON m.seq = l.message_seq
                 WHERE l.account_id = ?1 AND l.folder = ?2 AND l.uidvalidity = ?3 AND l.uid = ?4
                   AND l.{server} IS NOT ?5"
            ),
            set: format!("UPDATE messages SET {state} = ?2 WHERE seq = ?1"),
        }
    }
}
