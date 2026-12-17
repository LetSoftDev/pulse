//! Behaviour of the SQL schema itself: constraints, cascades, triggers and
//! the full-text index. Runs against an in-memory [`Database`].

use rusqlite::Connection;

use crate::{Database, StorageError};

const ACCOUNT: &str = "INSERT INTO accounts VALUES ('a','a@pulse.example',NULL,'generic','imap.pulse.example',993,'tls','smtp.pulse.example',465,'tls','password','secret-a',NULL,0)";
const CONVERSATION: &str = "INSERT INTO conversations VALUES ('c','a','direct','b@pulse.example',NULL,'chat','auto',0,0,NULL,0,0,0,0)";

fn message(seq: i64, id: &str, header: &str, subject: &str, body: &str) -> String {
    format!(
        "INSERT INTO messages VALUES ({seq},'{id}','a','c','{header}',NULL,'','in','direct','received',\
         'b@pulse.example',NULL,1,'{subject}','{body}',NULL,NULL,0)"
    )
}

/// An in-memory database holding one account and one conversation.
async fn seeded() -> Database {
    let db = Database::open_in_memory().unwrap();
    run(&db, &format!("{ACCOUNT}; {CONVERSATION}"))
        .await
        .unwrap();
    db
}

async fn run(db: &Database, sql: &str) -> Result<(), StorageError> {
    let sql = sql.to_owned();
    db.call(move |conn| Ok(conn.execute_batch(&sql)?)).await
}

async fn count(db: &Database, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    db.call(move |conn| Ok(conn.query_row(&sql, [], |row| row.get(0))?))
        .await
        .unwrap()
}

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

#[tokio::test]
async fn deleting_an_account_removes_everything_it_owns() {
    let db = seeded().await;
    run(
        &db,
        &message(1, "m1", "<1@pulse.example>", "Hello", "uniqueword body"),
    )
    .await
    .unwrap();
    run(
        &db,
        "INSERT INTO message_recipients VALUES (1,'to',0,'c@pulse.example',NULL);
         INSERT INTO message_locations VALUES ('a','INBOX',1,7,1);
         INSERT INTO attachments VALUES ('att',1,0,'1.2','f.txt','text/plain',3,NULL);
         INSERT INTO folder_cursors VALUES ('a','INBOX',1,7,NULL,0,NULL);",
    )
    .await
    .unwrap();
    let found: i64 = db
        .call(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'uniqueword'",
                [],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(found, 1);

    run(&db, "DELETE FROM accounts WHERE id = 'a'")
        .await
        .unwrap();

    for table in [
        "conversations",
        "messages",
        "message_recipients",
        "message_locations",
        "attachments",
        "folder_cursors",
    ] {
        assert_eq!(count(&db, table).await, 0, "{table} should be empty");
    }
    let found: i64 = db
        .call(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'uniqueword'",
                [],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(found, 0);
}

#[tokio::test]
async fn a_message_must_belong_to_its_conversations_account() {
    let db = seeded().await;
    run(
        &db,
        "INSERT INTO accounts VALUES ('b','b@pulse.example',NULL,'generic','imap.pulse.example',993,'tls','smtp.pulse.example',465,'tls','password','secret-b',NULL,0)",
    )
    .await
    .unwrap();
    // Conversation 'c' belongs to account 'a'; the message claims account 'b'.
    let wrong =
        message(1, "m1", "<1@pulse.example>", "Hi", "body").replacen("'a','c'", "'b','c'", 1);
    assert!(run(&db, &wrong).await.is_err());
    run(&db, &message(1, "m1", "<1@pulse.example>", "Hi", "body"))
        .await
        .unwrap();
}

#[tokio::test]
async fn attachment_positions_are_unique_per_message() {
    let db = seeded().await;
    run(&db, &message(1, "m1", "<1@pulse.example>", "Hi", "body"))
        .await
        .unwrap();
    run(
        &db,
        "INSERT INTO attachments VALUES ('x1',1,0,'1','a.txt','text/plain',1,NULL)",
    )
    .await
    .unwrap();
    assert!(
        run(
            &db,
            "INSERT INTO attachments VALUES ('x2',1,0,'2','b.txt','text/plain',1,NULL)"
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn bad_enum_and_boolean_values_are_rejected() {
    let db = seeded().await;
    let bad_kind = message(1, "m1", "<1@pulse.example>", "Hi", "body").replacen(
        "'direct','received'",
        "'weird','received'",
        1,
    );
    assert!(run(&db, &bad_kind).await.is_err());
    let bad_seen = message(1, "m1", "<1@pulse.example>", "Hi", "body").replacen(
        ",NULL,NULL,0)",
        ",NULL,NULL,2)",
        1,
    );
    assert!(run(&db, &bad_seen).await.is_err());
    run(&db, &message(1, "m1", "<1@pulse.example>", "Hi", "body"))
        .await
        .unwrap();
    assert!(
        run(
            &db,
            "INSERT INTO message_recipients VALUES (1,'bcc',0,'c@pulse.example',NULL)"
        )
        .await
        .is_err()
    );
    assert!(
        run(&db, "UPDATE conversations SET key_kind = 'other'")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn list_and_peer_indexes_exist() {
    let db = Database::open_in_memory().unwrap();
    let sql: Vec<String> = db
        .call(|conn| {
            let mut statement = conn.prepare(
                "SELECT sql FROM sqlite_master WHERE name IN ('conversations_by_list','conversations_by_peer') ORDER BY name",
            )?;
            Ok(statement.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?)
        })
        .await
        .unwrap();
    assert_eq!(sql.len(), 2);
    assert!(sql[0].contains("coalesce(last_message_at, created_at)"));
    assert!(sql[1].contains("WHERE key_kind = 'direct'"));
}
