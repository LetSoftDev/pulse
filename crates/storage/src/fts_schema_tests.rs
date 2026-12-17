//! Behaviour of the full-text index in the schema: consistency with its
//! content, secure delete, bidi separators and folding (ADR 0005). Runs
//! against an in-memory [`Database`](crate::Database).

use rusqlite::Connection;

use crate::Database;
use crate::schema_tests::{ACCOUNT, CONVERSATION, count, message, run, seeded};

fn integrity_check(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO messages_fts(messages_fts, rank) VALUES('integrity-check', 1)",
        [],
    )
}

async fn assert_fts_consistent(db: &Database, step: &'static str) {
    db.call(move |conn| Ok(integrity_check(conn)?))
        .await
        .unwrap_or_else(|error| panic!("FTS index corrupt after {step}: {error}"));
}

#[tokio::test]
async fn fts_stays_consistent_through_every_kind_of_change() {
    let db = seeded().await;

    run(
        &db,
        &message(1, "m1", "<1@pulse.example>", "Hello", "first body"),
    )
    .await
    .unwrap();
    assert_fts_consistent(&db, "insert").await;

    run(&db, "UPDATE messages SET subject = 'Changed' WHERE seq = 1")
        .await
        .unwrap();
    assert_fts_consistent(&db, "update of subject").await;

    run(&db, "DELETE FROM messages WHERE seq = 1")
        .await
        .unwrap();
    assert_fts_consistent(&db, "delete").await;

    run(
        &db,
        &message(2, "m2", "<2@pulse.example>", "Second", "second body"),
    )
    .await
    .unwrap();
    run(&db, "DELETE FROM accounts WHERE id = 'a'")
        .await
        .unwrap();
    assert_fts_consistent(&db, "account cascade").await;

    run(&db, &format!("{ACCOUNT}; {CONVERSATION}"))
        .await
        .unwrap();
    run(
        &db,
        &message(3, "m3", "<3@pulse.example>", "Third", "third body"),
    )
    .await
    .unwrap();
    // Same (account, Message-ID) with a new id: the old row is replaced.
    let replacing = message(4, "m3b", "<3@pulse.example>", "Replaced", "other body").replacen(
        "INSERT",
        "INSERT OR REPLACE",
        1,
    );
    run(&db, &replacing).await.unwrap();
    assert_fts_consistent(&db, "INSERT OR REPLACE").await;
    assert_eq!(count(&db, "messages").await, 1);
}

#[tokio::test]
async fn fts_secure_delete_is_enabled() {
    let db = Database::open_in_memory().unwrap();
    let value: i64 = db
        .call(|conn| {
            Ok(conn.query_row(
                "SELECT v FROM messages_fts_config WHERE k = 'secure-delete'",
                [],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(value, 1);
}

/// The five bidi controls the FTS tokenizer must treat as separators. They
/// are invisible in the migrations, so an editor that strips them would
/// silently break search for names wrapped in bidi isolates. Migration 0002
/// recreates the index, so both declarations matter.
#[test]
fn migrations_declare_the_bidi_separators() {
    for migration in [
        include_str!("../migrations/0001_init.sql"),
        include_str!("../migrations/0002_mail_data.sql"),
    ] {
        assert_bidi_separators(migration);
    }
}

fn assert_bidi_separators(migration: &str) {
    for (name, character) in [
        ("ARABIC LETTER MARK U+061C", '\u{061C}'),
        ("LEFT-TO-RIGHT ISOLATE U+2066", '\u{2066}'),
        ("RIGHT-TO-LEFT ISOLATE U+2067", '\u{2067}'),
        ("FIRST STRONG ISOLATE U+2068", '\u{2068}'),
        ("POP DIRECTIONAL ISOLATE U+2069", '\u{2069}'),
    ] {
        assert!(migration.contains(character), "migration lost {name}");
    }
}

// [plan:fold-tests]
/// The index holds folded text (ADR 0005), and stays consistent with its
/// content, the `messages_search` view, through every kind of change.
#[tokio::test]
async fn the_index_is_folded_and_consistent() {
    let db = seeded().await;
    run(&db, &message(1, "m1", "<1@pulse.example>", "Отчёт", "Ώρα"))
        .await
        .unwrap();
    let hits = |word: &'static str| {
        let db = db.clone();
        async move {
            db.call(move |conn| {
                Ok(conn.query_row(
                    "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH ?1",
                    [word],
                    |row| row.get::<_, i64>(0),
                )?)
            })
            .await
            .unwrap()
        }
    };
    assert_eq!(hits("отчет").await, 1);
    assert_eq!(hits("ωρα").await, 1);
    assert_eq!(hits("отчёт").await, 0, "the index holds folded words only");
    assert_fts_consistent(&db, "insert").await;
    run(&db, "UPDATE messages SET body_text = 'ёж' WHERE seq = 1")
        .await
        .unwrap();
    assert_eq!(hits("еж").await, 1);
    assert_eq!(hits("ωρα").await, 0);
    assert_fts_consistent(&db, "update").await;
    db.call(|conn| {
        Ok(conn.execute(
            "INSERT INTO messages_fts (messages_fts) VALUES ('rebuild')",
            [],
        )?)
    })
    .await
    .unwrap();
    assert_fts_consistent(&db, "rebuild").await;
}

/// The fold table the index was last rebuilt with. Changing
/// `SEARCH_FOLDS` without a migration that rebuilds `messages_fts` would
/// leave old mail indexed under the old folding: add that migration, then
/// update this copy.
#[test]
fn the_fold_table_matches_the_last_index_rebuild() {
    let table: String = pulse_core::rules::SEARCH_FOLDS
        .iter()
        .map(|(letter, replacement)| format!("{letter}{replacement}"))
        .collect();
    assert_eq!(
        table, "ёеЁЕάαέεήηίιόούυώωϊιϋυΐιΰυΆΑΈΕΉΗΊΙΌΟΎΥΏΩΪΙΫΥ",
        "rebuilt by migration 0002"
    );
}
// [/plan:fold-tests]

/// What a connection without `pulse_fold` can still do (ADR 0005), for
/// example the `sqlcipher` shell: read every table, change columns the
/// index does not hold, and match words. Everything that reads the
/// `messages_search` view fails: storing or deleting messages, changing a
/// subject or body, deleting an account that has messages, snippets, and
/// rebuilding or checking the index.
#[tokio::test]
async fn without_pulse_fold_reads_work_and_index_writes_fail() {
    let db = seeded().await;
    run(&db, &message(1, "m1", "<1@pulse.example>", "Hello", "body"))
        .await
        .unwrap();
    db.call(|conn| Ok(conn.remove_function("pulse_fold", 1)?))
        .await
        .unwrap();

    assert_eq!(count(&db, "messages").await, 1);
    run(&db, "UPDATE messages SET status = 'failed' WHERE seq = 1")
        .await
        .unwrap();
    let matched: i64 = db
        .call(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'hello'",
                [],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(matched, 1);

    for statement in [
        message(2, "m2", "<2@pulse.example>", "Hi", "body"),
        "UPDATE messages SET body_text = 'new' WHERE seq = 1".to_owned(),
        "DELETE FROM messages WHERE seq = 1".to_owned(),
        "SELECT snippet(messages_fts, 1, '', '', '…', 8) FROM messages_fts \
         WHERE messages_fts MATCH 'hello'"
            .to_owned(),
        "INSERT INTO messages_fts (messages_fts) VALUES ('rebuild')".to_owned(),
        "DELETE FROM accounts WHERE id = 'a'".to_owned(),
    ] {
        assert!(run(&db, &statement).await.is_err(), "{statement}");
    }
}
