//! Behaviour of the SQL schema itself: constraints, cascades and triggers.
//! Runs against an in-memory [`Database`]. The full-text index has its own
//! file, `fts_schema_tests.rs`, which reuses the helpers here.

use pulse_core::EmailAddress;
use pulse_core::model::{
    AuthMethod, Category, CategorySource, ConversationKey, Direction, Encryption, FolderRole, Lock,
    MessageKind, MessageStatus, OutboxState, ProviderKind, SecretRef, Security, UnreadableReason,
};

use crate::{Database, StorageError};

/// Names its columns: the migration tests insert it into databases of
/// every version, before and after `deleting` (0010) was added.
pub(crate) const ACCOUNT: &str = "INSERT INTO accounts (id, address, display_name, provider, imap_host, imap_port, imap_security, smtp_host, smtp_port, smtp_security, auth_kind, auth_secret, history_days, created_at, login) VALUES ('a','a@pulse.example',NULL,'generic','imap.pulse.example',993,'tls','smtp.pulse.example',465,'tls','password','secret-a',NULL,0,NULL)";
/// Names its columns, like [`ACCOUNT`]: 0015 added some.
const INSERT_JOB: &str = "INSERT INTO outbox_jobs (id, account_id, conversation_id, message_id, message_id_header, mime_blob, state, attempts, next_attempt_at, reconcile_checks, last_error, created_at)";
/// Names its columns, like [`ACCOUNT`]: 0014 added some.
pub(crate) const CONVERSATION: &str = "INSERT INTO conversations (id, account_id, key_kind, key_value, title, category, category_source, archived, created_at, last_message_at, unread_count, message_count, has_direct, user_sent) VALUES ('c','a','direct','b@pulse.example',NULL,'chat','auto',0,0,NULL,0,0,0,0)";

pub(crate) fn message(seq: i64, id: &str, header: &str, subject: &str, body: &str) -> String {
    format!(
        "INSERT INTO messages (seq, id, account_id, conversation_id, message_id_header, in_reply_to, references_list, direction, kind, status, from_address, from_name, date, subject, body_text, quoted_text, body_html, seen, html_omitted, partial) VALUES ({seq},'{id}','a','c','{header}',NULL,'','in','direct','received',\
         'b@pulse.example',NULL,1,'{subject}','{body}',NULL,NULL,0,0,0)"
    )
}

/// An in-memory database holding one account and one conversation.
pub(crate) async fn seeded() -> Database {
    let db = Database::open_in_memory().unwrap();
    run(&db, &format!("{ACCOUNT}; {CONVERSATION}"))
        .await
        .unwrap();
    db
}

pub(crate) async fn run(db: &Database, sql: &str) -> Result<(), StorageError> {
    let sql = sql.to_owned();
    db.call(move |conn| Ok(conn.execute_batch(&sql)?)).await
}

pub(crate) async fn count(db: &Database, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    db.call(move |conn| Ok(conn.query_row(&sql, [], |row| row.get(0))?))
        .await
        .unwrap()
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
         INSERT INTO message_locations VALUES ('a','INBOX',1,7,1,0,NULL,0,NULL);
         INSERT INTO attachments VALUES ('att',1,0,'1.2','f.txt','text/plain',3,NULL,0,NULL);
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

/// A remembered sender (0012) needs an account, once per address, and goes
/// with it.
#[tokio::test]
async fn image_senders_are_checked_and_go_with_their_account() {
    let db = seeded().await;
    let row =
        |account: &str| format!("INSERT INTO image_senders VALUES ('{account}','b@pulse.example')");
    assert!(run(&db, &row("x")).await.is_err());
    run(&db, &row("a")).await.unwrap();
    assert!(run(&db, &row("a")).await.is_err());

    run(&db, "DELETE FROM accounts WHERE id = 'a'")
        .await
        .unwrap();
    assert_eq!(count(&db, "image_senders").await, 0);
}

/// A pending choice (0011) holds a known key kind and category, one per
/// key and account, and goes with its account.
#[tokio::test]
async fn pending_choices_are_checked_and_go_with_their_account() {
    let db = seeded().await;
    let choice = |account: &str, kind: &str, category: &str| {
        format!(
            "INSERT INTO conversation_choices VALUES ('{account}','{kind}','b@pulse.example','{category}',0,0,NULL,NULL,NULL,NULL)"
        )
    };
    assert!(run(&db, &choice("a", "group", "chat")).await.is_err());
    assert!(run(&db, &choice("a", "direct", "spam")).await.is_err());
    assert!(run(&db, &choice("x", "direct", "chat")).await.is_err());
    // A reminder without the time it was set.
    let half = choice("a", "direct", "chat").replace("NULL,NULL,NULL", "5,NULL,NULL");
    assert!(run(&db, &half).await.is_err());
    // One that came without being set.
    let came = choice("a", "direct", "chat").replace("NULL,NULL,NULL", "NULL,NULL,5");
    assert!(run(&db, &came).await.is_err());
    let ajar = choice("a", "direct", "chat")
        .replace("0,0,NULL,NULL,NULL,NULL", "0,0,NULL,NULL,NULL,'ajar'");
    assert!(run(&db, &ajar).await.is_err());
    run(&db, &choice("a", "direct", "chat")).await.unwrap();
    assert!(
        run(&db, &choice("a", "direct", "newsletter"))
            .await
            .is_err()
    );

    run(&db, "DELETE FROM accounts WHERE id = 'a'")
        .await
        .unwrap();
    assert_eq!(count(&db, "conversation_choices").await, 0);
}

#[tokio::test]
async fn a_message_must_belong_to_its_conversations_account() {
    let db = seeded().await;
    run(
        &db,
        "INSERT INTO accounts VALUES ('b','b@pulse.example',NULL,'generic','imap.pulse.example',993,'tls','smtp.pulse.example',465,'tls','password','secret-b',NULL,0,NULL,0,'',NULL)",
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
        "INSERT INTO attachments VALUES ('x1',1,0,'1','a.txt','text/plain',1,NULL,0,NULL)",
    )
    .await
    .unwrap();
    assert!(
        run(
            &db,
            "INSERT INTO attachments VALUES ('x2',1,0,'2','b.txt','text/plain',1,NULL,0,NULL)"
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
        ",NULL,NULL,0,0,0)",
        ",NULL,NULL,2,0)",
        1,
    );
    assert!(run(&db, &bad_seen).await.is_err());
    let bad_omitted = message(1, "m1", "<1@pulse.example>", "Hi", "body").replacen(
        ",NULL,NULL,0,0,0)",
        ",NULL,NULL,0,2)",
        1,
    );
    assert!(run(&db, &bad_omitted).await.is_err());
    // Omitted HTML is not also stored.
    let omitted_but_stored = message(1, "m1", "<1@pulse.example>", "Hi", "body").replacen(
        ",NULL,NULL,0,0,0)",
        ",NULL,'<p>Hi</p>',0,1)",
        1,
    );
    assert!(run(&db, &omitted_but_stored).await.is_err());
    run(&db, &message(1, "m1", "<1@pulse.example>", "Hi", "body"))
        .await
        .unwrap();
    assert!(
        run(
            &db,
            "INSERT INTO message_recipients VALUES (1,'from',0,'c@pulse.example',NULL)"
        )
        .await
        .is_err()
    );
    // Migration 0003: Bcc is kept locally.
    run(
        &db,
        "INSERT INTO message_recipients VALUES (1,'bcc',0,'c@pulse.example',NULL)",
    )
    .await
    .unwrap();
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
    assert!(sql[0].contains("max(coalesce(last_message_at, created_at)"));
    assert!(sql[1].contains("WHERE key_kind = 'direct'"));
}

/// Lists every variant of a `string_enum!` enum. The `match` has no `_` arm,
/// so adding a variant fails to compile here.
///
/// A new variant needs a storage migration that widens this column's CHECK
/// list; then add it below.
macro_rules! all_variants {
    ($ty:ident: $($variant:ident),+ $(,)?) => {{
        #[allow(dead_code, reason = "exists only so the match is checked for exhaustiveness")]
        fn exhaustive(value: $ty) {
            match value {
                $( $ty::$variant )|+ => {}
            }
        }
        [$( $ty::$variant.as_str() ),+]
    }};
}

/// Stored forms of `AuthMethod` and `ConversationKey`, which carry data and
/// so cannot use `all_variants!`. Same rule: no `_` arm, and a new variant
/// needs a storage migration that widens this column's CHECK list.
fn auth_and_key_kinds() -> (Vec<&'static str>, Vec<&'static str>) {
    #[allow(
        dead_code,
        reason = "exists only so the matches are checked for exhaustiveness"
    )]
    fn exhaustive(auth: &AuthMethod, key: &ConversationKey) {
        match auth {
            AuthMethod::Password(_) | AuthMethod::OAuth2(_) => {}
        }
        match key {
            ConversationKey::Direct { .. } | ConversationKey::Thread { .. } => {}
        }
    }
    let secret = || SecretRef::new("secret");
    let peer = EmailAddress::parse("peer@pulse.example").unwrap();
    (
        vec![
            AuthMethod::Password(secret()).kind(),
            AuthMethod::OAuth2(secret()).kind(),
        ],
        vec![
            ConversationKey::Direct { peer }.kind_str(),
            ConversationKey::Thread {
                root: "root".to_owned(),
            }
            .kind_str(),
        ],
    )
}

#[tokio::test]
async fn every_enum_variant_fits_its_check_list() {
    let providers = all_variants!(ProviderKind: Gmail, Outlook, Generic);
    let securities = all_variants!(Security: Tls, StartTls);
    let categories = all_variants!(Category: Chat, OtherMail, Newsletter);
    let sources = all_variants!(CategorySource: Auto, Manual);
    let directions = all_variants!(Direction: Incoming, Outgoing);
    let kinds = all_variants!(MessageKind: Direct, Multi, Bulk);
    let statuses = all_variants!(
        MessageStatus: Received, Sending, Sent, Failed, Uncertain
    );
    let encryptions = all_variants!(
        Encryption: NoKey, NotLoaded, Damaged, Unsigned, Signed, UnknownSigner, BadSignature
    );
    let roles = all_variants!(FolderRole: Inbox, Sent, All, Drafts, Archive, Trash, Junk);
    let unreadable_reasons =
        all_variants!(UnreadableReason: RefusedByServer, NotParseable, Unavailable);
    let (auth_kinds, key_kinds) = auth_and_key_kinds();
    let locks = all_variants!(Lock: Closed, Open);

    let db = Database::open_in_memory().unwrap();
    let mut sql = String::new();
    // Each column is exercised with every one of its values; the columns of
    // one table are cycled together so the statements stay few.
    let account_rows = providers.len().max(securities.len()).max(auth_kinds.len());
    for i in 0..account_rows {
        sql.push_str(&format!(
            "INSERT INTO accounts VALUES ('a{i}','a{i}@pulse.example',NULL,'{}','h',993,'{}','h',465,'{}','{}','s',NULL,0,NULL,0,'',NULL);",
            providers[i % providers.len()],
            securities[i % securities.len()],
            securities[(i + 1) % securities.len()],
            auth_kinds[i % auth_kinds.len()],
        ));
    }
    // Every security value must also appear in the *other* column.
    sql.push_str(&format!(
        "INSERT INTO accounts VALUES ('s1','s1@pulse.example',NULL,'generic','h',993,'{0}','h',465,'{1}','password','s',NULL,0,NULL,0,'',NULL);\
         INSERT INTO accounts VALUES ('s2','s2@pulse.example',NULL,'generic','h',993,'{1}','h',465,'{0}','password','s',NULL,0,NULL,0,'',NULL);",
        securities[0], securities[securities.len() - 1],
    ));
    let conversation_rows = categories
        .len()
        .max(sources.len())
        .max(key_kinds.len())
        .max(locks.len());
    for i in 0..conversation_rows {
        sql.push_str(&format!(
            "INSERT INTO conversations VALUES ('c{i}','a0','{}','k{i}',NULL,'{}','{}',0,0,NULL,0,0,0,0,0,0,NULL,NULL,NULL,'{}');",
            key_kinds[i % key_kinds.len()],
            categories[i % categories.len()],
            sources[i % sources.len()],
            locks[i % locks.len()],
        ));
    }
    for (i, category) in categories.iter().enumerate() {
        sql.push_str(&format!(
            "INSERT INTO conversation_choices VALUES ('a0','{}','p{i}','{category}',0,0,NULL,NULL,NULL,'{}');",
            key_kinds[i % key_kinds.len()],
            locks[i % locks.len()],
        ));
    }
    let message_rows = directions
        .len()
        .max(kinds.len())
        .max(statuses.len())
        .max(encryptions.len());
    for i in 0..message_rows {
        sql.push_str(&format!(
            "INSERT INTO messages VALUES ({seq},'m{i}','a0','c0','<{i}@pulse.example>',NULL,'','{}','{}','{}','b@pulse.example',NULL,1,'s','b',NULL,NULL,0,0,0,'{}',NULL,0,NULL,0);",
            directions[i % directions.len()],
            kinds[i % kinds.len()],
            statuses[i % statuses.len()],
            encryptions[i % encryptions.len()],
            seq = i + 1,
        ));
    }
    for (i, role) in roles.iter().enumerate() {
        sql.push_str(&format!(
            "INSERT INTO folders VALUES ('a0','f{i}','{role}');"
        ));
    }
    sql.push_str(&outbox_rows(message_rows));
    for (i, reason) in unreadable_reasons.iter().enumerate() {
        sql.push_str(&format!(
            "INSERT INTO unreadable_messages VALUES ('a0','INBOX',1,{i},'{reason}',0,1,NULL,0);"
        ));
    }
    run(&db, &sql).await.unwrap();
}

/// One outbox job in every `OutboxState`, for messages `m0`, `m1`, … of
/// [`every_enum_variant_fits_its_check_list`] (one job per message:
/// `message_id` is unique).
fn outbox_rows(message_rows: usize) -> String {
    let outbox_states = all_variants!(OutboxState: Queued, Sending, Accepted, Failed, Uncertain);
    assert!(outbox_states.len() <= message_rows);
    outbox_states
        .iter()
        .enumerate()
        .map(|(i, state)| {
            format!(
                "{INSERT_JOB} VALUES ('j{i}','a0','c0','m{i}','<{i}@pulse.example>','b','{state}',0,NULL,0,NULL,0);"
            )
        })
        .collect()
}

/// `INSERT` of an outbox job for message `m1`, in conversation `c` of
/// account `account`.
fn outbox_job(account: &str) -> String {
    format!(
        "{INSERT_JOB} VALUES ('j1','{account}','c','m1','<1@pulse.example>','b','sending',1,NULL,0,NULL,0)"
    )
}

#[tokio::test]
async fn an_outbox_job_must_belong_to_its_conversations_account() {
    let db = seeded().await;
    run(&db, &message(1, "m1", "<1@pulse.example>", "Hi", "body"))
        .await
        .unwrap();
    run(
        &db,
        "INSERT INTO accounts VALUES ('b','b@pulse.example',NULL,'generic','imap.pulse.example',993,'tls','smtp.pulse.example',465,'tls','password','secret-b',NULL,0,NULL,0,'',NULL)",
    )
    .await
    .unwrap();
    // Conversation 'c' belongs to account 'a'.
    assert!(run(&db, &outbox_job("b")).await.is_err());
    run(&db, &outbox_job("a")).await.unwrap();
}

/// Pins the cascade the outbox relies on, and its danger: deleting a
/// message deletes its job whatever the job's state, here `sending`. Delete
/// paths must check for a live job first (M2.3).
#[tokio::test]
async fn deleting_a_message_deletes_its_outbox_job() {
    let db = seeded().await;
    run(&db, &message(1, "m1", "<1@pulse.example>", "Hi", "body"))
        .await
        .unwrap();
    run(&db, &outbox_job("a")).await.unwrap();
    run(&db, "DELETE FROM messages WHERE id = 'm1'")
        .await
        .unwrap();
    assert_eq!(count(&db, "outbox_jobs").await, 0);
}
