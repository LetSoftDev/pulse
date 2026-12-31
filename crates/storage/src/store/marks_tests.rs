//! Copies whose flag on the server is not known: rows stored before
//! migration 0013 (0028 for stars). The rest is in the store contract.

use pulse_core::AccountId;
use pulse_core::model::{Mark, MessageFlags, MessageLocation, ServerMark};
use pulse_core::ports::MarkRepo;

use super::SqliteStore;
use crate::schema_tests::{message, run, seeded};

/// One read message at INBOX (UIDVALIDITY 3) UID 7, flag not known.
async fn upgraded() -> (SqliteStore, AccountId) {
    let account = AccountId::new();
    let db = seeded().await;
    run(
        &db,
        &format!(
            "{};
             UPDATE messages SET seen = 1;
             INSERT INTO message_locations VALUES ('a', 'INBOX', 3, 7, 1, 0, NULL, 0, NULL);",
            message(1, "m", "m1@pulse.example", "Plan", "See")
        ),
    )
    .await
    .unwrap();
    // The helpers' short ids are not ids the ports can name.
    let conversation = pulse_core::ConversationId::new();
    run(
        &db,
        &format!(
            "PRAGMA foreign_keys = OFF;
             UPDATE accounts SET id = '{account}';
             UPDATE conversations SET id = '{conversation}', account_id = '{account}';
             UPDATE messages SET account_id = '{account}', conversation_id = '{conversation}';
             UPDATE message_locations SET account_id = '{account}';
             PRAGMA foreign_keys = ON;"
        ),
    )
    .await
    .unwrap();
    (SqliteStore::new(db), account)
}

/// Whether hearing `seen` from the server changes the conversation.
async fn news(store: &SqliteStore, account: AccountId, seen: bool) -> bool {
    let flags = MessageFlags {
        seen,
        ..MessageFlags::default()
    };
    let flags = [(7, flags)];
    let changed = store.apply_server_flags(account, "INBOX", 3, &flags);
    !changed.await.unwrap().is_empty()
}

/// "Unread" heard first may be a mark the server refused long ago.
#[tokio::test]
async fn the_first_unread_changes_nothing_and_the_next_change_counts() {
    let (store, account) = upgraded().await;

    assert!(!news(&store, account, false).await);
    assert!(!news(&store, account, true).await, "read here already");
    assert!(news(&store, account, false).await);
}

/// An unread mark the server refuses is not undone by the flag it keeps.
#[tokio::test]
async fn a_refused_mark_of_an_unknown_copy_stays_here() {
    let (store, account) = upgraded().await;
    let id = store
        .db
        .read(|conn| {
            let text: String =
                conn.query_row("SELECT id FROM conversations", [], |row| row.get(0))?;
            super::parse(&text, "conversation id")
        })
        .await
        .unwrap();
    run(
        &store.db,
        &format!(
            "UPDATE messages SET id = '{}'",
            pulse_core::MessageId::new()
        ),
    )
    .await
    .unwrap();
    store.mark_unread(id).await.unwrap().unwrap();
    let marks = store.marks_to_push(account).await.unwrap();
    let location = MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 3,
        uid: 7,
    };
    let unread = ServerMark {
        location,
        mark: Mark::Read,
        set: false,
    };
    assert_eq!(marks, [unread]);

    store.marks_refused(account, &marks).await.unwrap();

    assert!(!news(&store, account, true).await);
}
