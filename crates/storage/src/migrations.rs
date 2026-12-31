//! Schema migrations, tracked in `PRAGMA user_version`.
//!
//! To change the schema, add `migrations/NNNN_name.sql` to [`MIGRATIONS`].
//! Never edit a migration that has been released.
//!
//! Rules for migration files:
//! - No `BEGIN`/`COMMIT`: the runner wraps each file in a transaction.
//! - `PRAGMA foreign_keys` cannot be changed inside a transaction (SQLite
//!   ignores it), so a migration that rebuilds tables must not rely on it.

use rusqlite::Connection;

use crate::StorageError;
use crate::search_fold::register_search_fold;

/// Every migration, in order. Index + 1 is the schema version it produces.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_mail_data.sql"),
    include_str!("../migrations/0003_bcc.sql"),
    include_str!("../migrations/0004_sync.sql"),
    include_str!("../migrations/0005_drafts.sql"),
    include_str!("../migrations/0006_unreadable_retry.sql"),
    include_str!("../migrations/0007_settings.sql"),
    include_str!("../migrations/0008_attachment_cache.sql"),
    include_str!("../migrations/0009_seen_push.sql"),
    include_str!("../migrations/0010_account_deletion.sql"),
    include_str!("../migrations/0011_pending_choices.sql"),
    include_str!("../migrations/0012_image_senders.sql"),
    include_str!("../migrations/0013_server_seen.sql"),
    include_str!("../migrations/0014_pinned_and_muted.sql"),
    include_str!("../migrations/0015_typed_text.sql"),
    include_str!("../migrations/0016_reminders.sql"),
    include_str!("../migrations/0017_send_later.sql"),
    include_str!("../migrations/0018_encryption.sql"),
    include_str!("../migrations/0019_encrypted_sending.sql"),
    include_str!("../migrations/0020_key_trust.sql"),
    include_str!("../migrations/0021_quotable.sql"),
    include_str!("../migrations/0022_own_addresses.sql"),
    include_str!("../migrations/0023_blocked_senders.sql"),
    include_str!("../migrations/0024_joined_addresses.sql"),
    include_str!("../migrations/0025_reactions.sql"),
    include_str!("../migrations/0026_confirmed_senders.sql"),
    include_str!("../migrations/0027_templates.sql"),
    include_str!("../migrations/0028_stars.sql"),
];

/// Brings the schema up to date, one transaction per migration.
///
/// Also registers the SQL functions the schema calls (`pulse_fold`): every
/// connection runs this before its first query, so none can miss them.
pub(crate) fn migrate(connection: &mut Connection) -> Result<(), StorageError> {
    register_search_fold(connection)?;
    apply(connection, MIGRATIONS)
}

/// Runs the migrations in `migrations` that the database has not seen yet.
/// Separate from [`migrate`] so tests can feed it their own list.
fn apply(connection: &mut Connection, migrations: &[&str]) -> Result<(), StorageError> {
    let current: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let current = usize::try_from(current).map_err(|_| StorageError::CorruptRow("user_version"))?;
    if current > migrations.len() {
        return Err(StorageError::SchemaTooNew {
            found: current,
            supported: migrations.len(),
        });
    }
    for (version, sql) in (1_i64..).zip(migrations).skip(current) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", version)?;
        transaction.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema_tests::{ACCOUNT, CONVERSATION, message};

    fn version(connection: &Connection) -> i64 {
        connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn migrate_is_idempotent() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        migrate(&mut connection).unwrap();
        assert_eq!(
            version(&connection),
            i64::try_from(MIGRATIONS.len()).unwrap()
        );
    }

    #[test]
    fn a_failing_migration_rolls_back_ddl_and_version() {
        let mut connection = Connection::open_in_memory().unwrap();
        let result = apply(
            &mut connection,
            &[
                "CREATE TABLE first (x TEXT);",
                "CREATE TABLE second (x TEXT); THIS IS NOT SQL;",
            ],
        );
        assert!(matches!(result, Err(StorageError::Sqlite(_))));
        assert_eq!(version(&connection), 1);
        let tables: Vec<String> = connection
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(tables, ["first"]);
    }

    /// A database written by schema version 2 (M2.2) keeps its mail
    /// through 0003-0005, including the recipients table that 0003
    /// rebuilds, with the connection set up as `Database` sets it up
    /// (review M-6).
    #[test]
    fn a_version_2_database_keeps_its_mail_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .unwrap();
        connection
            .pragma_update(None, "recursive_triggers", "ON")
            .unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..2]).unwrap();
        connection
            .execute_batch(&format!(
                "{ACCOUNT}; {CONVERSATION};
                 INSERT INTO messages (seq, id, account_id, conversation_id,
                     message_id_header, references_list, direction, kind, status,
                     from_address, date, subject, body_text, seen, html_omitted)
                 VALUES (1, 'm', 'a', 'c', 'm1@pulse.example', '', 'in', 'direct',
                     'received', 'b@pulse.example', 1, 'Quarterly plan', 'See you', 0, 0);
                 INSERT INTO message_recipients VALUES
                     (1, 'to', 0, 'a@pulse.example', 'Anna'),
                     (1, 'cc', 0, 'c@pulse.example', NULL);"
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        let recipients: Vec<(String, i64, String, Option<String>)> = connection
            .prepare(
                "SELECT role, position, address, name FROM message_recipients
                 WHERE message_seq = 1 ORDER BY role",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            recipients,
            [
                ("cc".into(), 0, "c@pulse.example".into(), None),
                (
                    "to".into(),
                    0,
                    "a@pulse.example".into(),
                    Some("Anna".into())
                ),
            ]
        );
        let (partial, found): (i64, i64) = connection
            .query_row(
                "SELECT partial, (SELECT count(*) FROM messages_fts
                     WHERE messages_fts MATCH 'quarterly') FROM messages WHERE seq = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((partial, found), (0, 1));
        // The rebuilt table still cascades from its message.
        connection
            .execute_batch("DELETE FROM messages WHERE seq = 1")
            .unwrap();
        let left: i64 = connection
            .query_row("SELECT count(*) FROM message_recipients", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
    }

    /// Unreadable records of schema version 5 survive 0006: unavailable
    /// ones start again with no tries, the rest keep theirs, none is
    /// marked as arrived, and the table still cascades from its account.
    #[test]
    fn a_version_5_database_keeps_its_unreadable_records_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..5]).unwrap();
        connection
            .execute_batch(&format!(
                "{ACCOUNT};
                 INSERT INTO unreadable_messages VALUES
                     ('a', 'INBOX', 3, 6, 'unavailable', 10, 4, 86400010),
                     ('a', 'INBOX', 3, 7, 'unavailable', 10, 4, 90),
                     ('a', 'INBOX', 3, 8, 'not_parseable', 10, 2, NULL);"
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        let rows: Vec<(i64, i64, Option<i64>, i64)> = connection
            .prepare(
                "SELECT uid, attempts, next_retry_at, arrived FROM unreadable_messages
                 ORDER BY uid",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        // Unavailable mail is due within a minute of being found (or
        // earlier, as before), not a day later on the old schedule.
        assert_eq!(
            rows,
            [
                (6, 0, Some(60_010), 0),
                (7, 0, Some(90), 0),
                (8, 2, None, 0)
            ]
        );
        connection
            .execute_batch("DELETE FROM accounts WHERE id = 'a'")
            .unwrap();
        let left: i64 = connection
            .query_row("SELECT count(*) FROM unreadable_messages", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
    }

    /// Attachments of schema version 7 survive 0008: downloaded ones keep
    /// their blob and count as zero bytes, used never (evicted first).
    #[test]
    fn a_version_7_database_keeps_its_attachments_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..7]).unwrap();
        connection
            .execute_batch(&format!(
                "{ACCOUNT}; {CONVERSATION}; {};
                 INSERT INTO attachments VALUES
                     ('t', 1, 0, '2', 'plan.pdf', 'application/pdf', 3, 'b');",
                message(1, "m", "m1@pulse.example", "Plan", "See")
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        let row: (String, i64, Option<i64>) = connection
            .query_row(
                "SELECT blob_id, blob_bytes, blob_used_at FROM attachments WHERE id = 't'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, ("b".into(), 0, None));
    }

    /// Locations of schema version 12 survive 0013 with the server's flag
    /// not known, queued marks included, and the folder's flags are read
    /// again (its HIGHESTMODSEQ is forgotten).
    #[test]
    fn a_version_12_database_keeps_its_read_marks_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..12]).unwrap();
        connection
            .execute_batch(&format!(
                "{ACCOUNT}; {CONVERSATION}; {};
                 INSERT INTO message_locations VALUES ('a', 'INBOX', 3, 7, 1, 1);
                 INSERT INTO folder_cursors VALUES ('a', 'INBOX', 3, 7, 1, 1, 42);",
                message(1, "m", "m1@pulse.example", "Plan", "See")
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        let location: (i64, Option<i64>) = connection
            .query_row(
                "SELECT seen_pending, server_seen FROM message_locations",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(location, (1, None));
        let cursor: (i64, Option<i64>) = connection
            .query_row(
                "SELECT high_uid, highest_modseq FROM folder_cursors",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(cursor, (7, None));
    }

    /// 0014 rebuilds the pending choices: those of schema version 13 stay,
    /// neither pinned nor muted, like the conversations.
    #[test]
    fn a_version_13_database_keeps_its_pending_choices_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..13]).unwrap();
        connection
            .execute_batch(&format!(
                "{ACCOUNT}; {CONVERSATION};
                 INSERT INTO conversation_choices
                     VALUES ('a', 'direct', 'z@pulse.example', 'newsletter');"
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        let choice: (String, String, bool, bool) = connection
            .query_row(
                "SELECT key_value, category, pinned, muted FROM conversation_choices",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            choice,
            ("z@pulse.example".into(), "newsletter".into(), false, false)
        );
        let marks: (bool, bool) = connection
            .query_row("SELECT pinned, muted FROM conversations", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(marks, (false, false));
    }

    #[test]
    fn a_version_15_database_keeps_its_chats_and_their_order_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..15]).unwrap();
        let newer = CONVERSATION
            .replacen("'c'", "'d'", 1)
            .replacen("b@pulse.example", "d@pulse.example", 1)
            .replacen("NULL,0,0,0,0)", "5000,0,0,0,0)", 1);
        connection
            .execute_batch(&format!("{ACCOUNT}; {CONVERSATION}; {newer}"))
            .unwrap();

        migrate(&mut connection).unwrap();

        let rows: Vec<(String, Option<i64>)> = connection
            .prepare(
                "SELECT id, remind_at FROM conversations INDEXED BY conversations_by_list
                 WHERE category = 'chat' AND archived = 0
                 ORDER BY pinned DESC, max(coalesce(last_message_at, created_at),
                     coalesce(remind_came_at, remind_at, last_message_at, created_at)) DESC",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows, [("d".into(), None), ("c".into(), None)]);
    }

    /// Before 0018 an encrypted message was stored as one with two files.
    #[test]
    fn encrypted_mail_of_a_version_17_database_is_marked() {
        let mut connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..17]).unwrap();
        let file = |id: u8, message: u8, position: u8, mime_type: &str| {
            let part = position + 1;
            format!(
                "INSERT INTO attachments (id, message_seq, position, part_path, file_name,
                     mime_type, size)
                 VALUES ('f{id}', {message}, {position}, '{part}', 'f', '{mime_type}', 1)"
            )
        };
        let sql = [
            ACCOUNT.to_owned(),
            CONVERSATION.to_owned(),
            message(1, "sealed", "1@pulse.example", "...", ""),
            file(1, 1, 0, "application/pgp-encrypted"),
            file(2, 1, 1, "application/octet-stream"),
            message(2, "large", "2@pulse.example", "...", ""),
            "UPDATE messages SET partial = 1 WHERE seq = 2".to_owned(),
            file(3, 2, 0, "application/pgp-encrypted"),
            message(3, "plain", "3@pulse.example", "Plan", "See"),
            file(4, 3, 0, "application/pdf"),
            // Not the whole message was encrypted.
            message(4, "mixed", "4@pulse.example", "Plan", "See"),
            file(5, 4, 0, "application/pgp-encrypted"),
        ];
        connection.execute_batch(&sql.join(";")).unwrap();

        migrate(&mut connection).unwrap();

        let rows: Vec<(String, Option<String>, i64)> = connection
            .prepare(
                "SELECT id, encryption, (SELECT count(*) FROM attachments WHERE message_seq = seq)
                 FROM messages ORDER BY seq",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                ("sealed".into(), Some("no_key".into()), 0),
                ("large".into(), Some("not_loaded".into()), 0),
                ("plain".into(), None, 1),
                ("mixed".into(), None, 1),
            ]
        );
    }

    /// Before 0019 nobody wrote down that a chat has encrypted mail.
    #[test]
    fn a_version_18_database_closes_the_chats_with_encrypted_mail() {
        for own_key in [true, false] {
            let mut connection = Connection::open_in_memory().unwrap();
            register_search_fold(&connection).unwrap();
            apply(&mut connection, &MIGRATIONS[..18]).unwrap();
            let sealed = message(1, "sealed", "1@pulse.example", "...", "");
            let sealed = format!("{sealed}; UPDATE messages SET encryption = 'no_key'");
            let plain = CONVERSATION
                .replace("('c',", "('plain',")
                .replace("b@pulse", "c@pulse");
            connection
                .execute_batch(&format!("{ACCOUNT}; {CONVERSATION}; {plain}; {sealed}"))
                .unwrap();
            if own_key {
                let key = "INSERT INTO own_keys SELECT id, x'00', 'aa', 1 FROM accounts";
                connection.execute_batch(key).unwrap();
            }

            migrate(&mut connection).unwrap();

            let lock = |chat: &str| -> Option<String> {
                let lock = "SELECT lock FROM conversations WHERE id = ?1";
                connection
                    .query_row(lock, [chat], |row| row.get(0))
                    .unwrap()
            };
            assert_eq!(lock("c").as_deref(), own_key.then_some("closed"));
            assert_eq!(lock("plain"), None);
        }
    }

    /// What was known of a key before 0020 stays; nobody compared it yet.
    #[test]
    fn a_version_19_database_keeps_the_keys_it_knows() {
        let mut connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..19]).unwrap();
        let key =
            "INSERT INTO peer_keys SELECT id, 'b@pulse.example', x'00', 'aa', 7, 1 FROM accounts";
        connection
            .execute_batch(&format!("{ACCOUNT}; {key}"))
            .unwrap();

        migrate(&mut connection).unwrap();

        let row: (i64, i64, bool, bool, bool) = connection
            .query_row(
                "SELECT first_seen, since, asks, verified,
                        declined = '' AND NOT EXISTS (SELECT 1 FROM offered_keys)
                 FROM peer_keys",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(row, (7, 7, true, false, true));
    }

    /// Nobody chose anything before 0019, and nobody was known to ask.
    #[test]
    fn a_version_18_database_has_no_lock_set_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..18]).unwrap();
        let key =
            "INSERT INTO peer_keys SELECT id, 'b@pulse.example', x'00', 'aa', 1 FROM accounts";
        connection
            .execute_batch(&format!("{ACCOUNT}; {CONVERSATION}; {key}"))
            .unwrap();

        migrate(&mut connection).unwrap();

        let row: (Option<String>, bool) = connection
            .query_row(
                "SELECT lock, asks FROM conversations, peer_keys",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(row, (None, false));
    }

    /// An account had one address and no signature before 0022.
    #[test]
    fn a_version_21_account_has_one_address_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..21]).unwrap();
        connection.execute_batch(ACCOUNT).unwrap();

        migrate(&mut connection).unwrap();

        let row: (String, Option<String>) = connection
            .query_row("SELECT aliases, signature FROM accounts", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(row, (String::new(), None));
    }

    /// 0028: nothing has a star yet, and the folder's flags are read again
    /// (its HIGHESTMODSEQ is forgotten), so those on the server come.
    #[test]
    fn a_version_27_database_reads_the_stars_when_upgraded() {
        let mut connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        apply(&mut connection, &MIGRATIONS[..27]).unwrap();
        connection
            .execute_batch(&format!(
                "{ACCOUNT}; {CONVERSATION}; {};
                 INSERT INTO message_locations VALUES ('a', 'INBOX', 3, 7, 1, 0, 1);
                 INSERT INTO folder_cursors VALUES ('a', 'INBOX', 3, 7, 1, 1, 42);",
                message(1, "m", "m1@pulse.example", "Plan", "See")
            ))
            .unwrap();

        migrate(&mut connection).unwrap();

        let row: (i64, i64, Option<i64>, i64, Option<i64>, Option<i64>) = connection
            .query_row(
                "SELECT m.starred, star_pending, server_starred, server_seen, high_uid,
                        highest_modseq
                 FROM messages m, message_locations, folder_cursors",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(row, (0, 0, None, 1, Some(7), None));
    }

    #[test]
    fn newer_schema_is_refused() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(
            migrate(&mut connection),
            Err(StorageError::SchemaTooNew { found: 99, .. })
        ));
    }
}
