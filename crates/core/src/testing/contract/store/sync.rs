//! Sync-state cases of the [`Store`] contract: cursors, locations and
//! folder lists.

use super::setup;
use crate::model::{Folder, FolderCursor, FolderRole, MessageLocation};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account_at, batch, incoming};

/// The cursor is stored with its batch; a folder reset forgets it but keeps
/// the messages.
pub async fn cursor_is_saved_with_the_batch_and_reset(store: &dyn Store) {
    let account = setup(store).await;
    let mut cursor = FolderCursor::new(account.id, "INBOX", 5, 11);
    cursor.highest_modseq = Some(u64::from(u32::MAX) + 7);
    cursor.record_backfill(3, false);
    let mut message = incoming("c1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    message.location = Some(MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 5,
        uid: 10,
    });
    store
        .ingest(&batch(
            &account,
            vec![message.clone()],
            Some(cursor.clone()),
        ))
        .await
        .unwrap();

    assert_eq!(
        store.cursor(account.id, "INBOX").await.unwrap(),
        Some(cursor)
    );
    assert_eq!(store.cursor(account.id, "Sent").await.unwrap(), None);

    store.reset_folder(account.id, "INBOX").await.unwrap();
    assert_eq!(store.cursor(account.id, "INBOX").await.unwrap(), None);
    message.location = Some(MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 6,
        uid: 1,
    });
    let again = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    assert_eq!(again.duplicates, 1, "messages survive a folder reset");
}

/// Saving a cursor replaces the one of the same folder; other folders and
/// other accounts' folders of the same name are untouched.
pub async fn cursor_is_replaced_per_account_and_folder(store: &dyn Store) {
    let first = setup(store).await;
    let second = account_at("second@pulse.example");
    store.insert_account(&second).await.unwrap();

    let inbox = FolderCursor::new(first.id, "INBOX", 5, 11);
    let sent = FolderCursor::new(first.id, "Sent", 2, 4);
    let other_inbox = FolderCursor::new(second.id, "INBOX", 9, 90);
    store
        .ingest(&batch(&first, Vec::new(), Some(inbox)))
        .await
        .unwrap();
    store
        .ingest(&batch(&first, Vec::new(), Some(sent.clone())))
        .await
        .unwrap();
    store
        .ingest(&batch(&second, Vec::new(), Some(other_inbox.clone())))
        .await
        .unwrap();

    let mut newer = FolderCursor::new(first.id, "INBOX", 5, 11);
    newer.high_uid = 40;
    store
        .ingest(&batch(&first, Vec::new(), Some(newer.clone())))
        .await
        .unwrap();

    assert_eq!(store.cursor(first.id, "INBOX").await.unwrap(), Some(newer));
    assert_eq!(store.cursor(first.id, "Sent").await.unwrap(), Some(sent));
    assert_eq!(
        store.cursor(second.id, "INBOX").await.unwrap(),
        Some(other_inbox)
    );
}

pub(super) fn located(
    id: &str,
    folder: &str,
    uidvalidity: u32,
    uid: u32,
) -> crate::model::IncomingMessage {
    let mut message = incoming(id, "anna@pulse.example", &[OWNER], 1_000);
    message.location = Some(MessageLocation {
        folder: folder.into(),
        uidvalidity,
        uid,
    });
    message
}

/// One message seen in two folders (Gmail's INBOX and All Mail) has both
/// locations, each once however often it is synced; other messages' and
/// local mail's locations stay separate.
pub async fn locations_are_listed_once_per_folder(store: &dyn Store) {
    let account = setup(store).await;
    let first = store
        .ingest(&batch(
            &account,
            vec![located("l1@pulse.example", "INBOX", 7, 10)],
            None,
        ))
        .await
        .unwrap();
    let id = first.inserted[0];
    for message in [
        located("l1@pulse.example", "[Gmail]/All Mail", 3, 99),
        located("l1@pulse.example", "INBOX", 7, 10),
        located("l2@pulse.example", "INBOX", 7, 11),
    ] {
        store
            .ingest(&batch(&account, vec![message], None))
            .await
            .unwrap();
    }
    let local = store
        .ingest(&batch(
            &account,
            vec![incoming(
                "l3@pulse.example",
                OWNER,
                &["anna@pulse.example"],
                2_000,
            )],
            None,
        ))
        .await
        .unwrap();

    let locations = store.message_locations(id).await.unwrap();
    let found: Vec<_> = locations
        .iter()
        .map(|location| (location.folder.as_str(), location.uidvalidity, location.uid))
        .collect();
    assert_eq!(found, [("INBOX", 7, 10), ("[Gmail]/All Mail", 3, 99)]);
    assert!(
        store
            .message_locations(local.inserted[0])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        store.message_locations(crate::MessageId::new()).await,
        Err(crate::CoreError::NotFound(_))
    ));
}

/// Resetting a folder drops its locations and keeps the message's
/// locations in other folders.
pub async fn reset_folder_drops_its_locations(store: &dyn Store) {
    let account = setup(store).await;
    let outcome = store
        .ingest(&batch(
            &account,
            vec![located("r1@pulse.example", "INBOX", 7, 10)],
            None,
        ))
        .await
        .unwrap();
    store
        .ingest(&batch(
            &account,
            vec![located("r1@pulse.example", "Archive", 2, 5)],
            None,
        ))
        .await
        .unwrap();

    store.reset_folder(account.id, "INBOX").await.unwrap();

    let locations = store.message_locations(outcome.inserted[0]).await.unwrap();
    assert_eq!(locations.len(), 1);
    assert_eq!(locations[0].folder, "Archive");
}

/// `mark_read` queues `\Seen` for every location of the messages it marks;
/// pushed marks are cleared, and a folder reset drops its queued marks.
pub async fn mark_read_queues_seen_for_the_server(store: &dyn Store) {
    let account = setup(store).await;
    let first = store
        .ingest(&batch(
            &account,
            vec![
                located("s1@pulse.example", "INBOX", 7, 10),
                located("s2@pulse.example", "INBOX", 7, 11),
            ],
            None,
        ))
        .await
        .unwrap();
    store
        .ingest(&batch(
            &account,
            vec![located("s1@pulse.example", "Archive", 2, 5)],
            None,
        ))
        .await
        .unwrap();
    assert!(store.seen_to_push(account.id).await.unwrap().is_empty());

    let chat = first.conversations[0];
    assert_eq!(store.mark_read(chat).await.unwrap().len(), 2);

    let at = |folder: &str, uidvalidity, uid| MessageLocation {
        folder: folder.into(),
        uidvalidity,
        uid,
    };
    assert_eq!(
        store.seen_to_push(account.id).await.unwrap(),
        vec![at("Archive", 2, 5), at("INBOX", 7, 10), at("INBOX", 7, 11)]
    );
    store
        .seen_pushed(account.id, &[at("Archive", 2, 5), at("INBOX", 7, 99)])
        .await
        .unwrap();
    assert_eq!(
        store.seen_to_push(account.id).await.unwrap(),
        vec![at("INBOX", 7, 10), at("INBOX", 7, 11)]
    );
    assert!(store.mark_read(chat).await.unwrap().is_empty());
    assert_eq!(store.seen_to_push(account.id).await.unwrap().len(), 2);

    store.reset_folder(account.id, "INBOX").await.unwrap();
    assert!(store.seen_to_push(account.id).await.unwrap().is_empty());
}

fn folder(name: &str, role: Option<FolderRole>) -> Folder {
    Folder {
        name: name.into(),
        role,
    }
}

/// A saved list replaces the previous one, comes back sorted by name, and
/// goes away with its account; other accounts keep theirs.
pub async fn folders_are_replaced_as_a_list(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("second@pulse.example");
    store.insert_account(&other).await.unwrap();
    assert!(store.folders(account.id).await.unwrap().is_empty());

    let first = [
        folder("Sent", Some(FolderRole::Sent)),
        folder("INBOX", Some(FolderRole::Inbox)),
        folder("Archive", None),
    ];
    store.save_folders(account.id, &first).await.unwrap();
    store
        .save_folders(other.id, &[folder("INBOX", Some(FolderRole::Inbox))])
        .await
        .unwrap();
    let names = |folders: Vec<Folder>| -> Vec<String> {
        folders.into_iter().map(|folder| folder.name).collect()
    };
    assert_eq!(
        names(store.folders(account.id).await.unwrap()),
        ["Archive", "INBOX", "Sent"]
    );

    let second = [
        folder("INBOX", Some(FolderRole::Inbox)),
        folder("Sent Items", Some(FolderRole::Sent)),
    ];
    store.save_folders(account.id, &second).await.unwrap();
    let stored = store.folders(account.id).await.unwrap();
    assert_eq!(stored, second);

    crate::testing::delete_whole(store, account.id, 2)
        .await
        .unwrap();
    assert!(store.folders(account.id).await.unwrap().is_empty());
    assert_eq!(store.folders(other.id).await.unwrap().len(), 1);
}

/// An ambiguous list is refused and the stored one kept; an unknown
/// account is `NotFound`.
pub async fn invalid_folder_lists_are_rejected(store: &dyn Store) {
    let account = setup(store).await;
    let good = [folder("Sent", Some(FolderRole::Sent))];
    store.save_folders(account.id, &good).await.unwrap();
    let two_sent = [
        folder("Sent", Some(FolderRole::Sent)),
        folder("Sent Items", Some(FolderRole::Sent)),
    ];
    assert!(matches!(
        store.save_folders(account.id, &two_sent).await,
        Err(crate::CoreError::Validation(_))
    ));
    assert_eq!(store.folders(account.id).await.unwrap(), good);
    assert!(matches!(
        store.save_folders(crate::AccountId::new(), &good).await,
        Err(crate::CoreError::NotFound(_))
    ));
}

/// Unreadable messages are recorded with the batch's cursor, listed in
/// order, replaced by a later failure at the same place, listed for a
/// retry when due, ended by storing the message or by `forget_unreadable`,
/// and forgotten with their folder.
pub async fn unreadable_messages_are_recorded_and_reset_with_the_folder(store: &dyn Store) {
    use crate::Timestamp;
    use crate::model::{UnreadableMessage, UnreadableReason};
    let account = setup(store).await;
    let location = |folder: &str, uid| MessageLocation {
        folder: folder.into(),
        uidvalidity: 3,
        uid,
    };
    let at = |folder: &str, uid| {
        UnreadableMessage::new(
            location(folder, uid),
            UnreadableReason::NotParseable,
            Timestamp::from_millis(50),
        )
    };
    let mut first = batch(
        &account,
        Vec::new(),
        Some(FolderCursor::new(account.id, "INBOX", 3, 9)),
    );
    first.unreadable = vec![at("INBOX", 7), at("INBOX", 4)];
    store.ingest(&first).await.unwrap();
    let mut again = first.clone();
    let retried = at("INBOX", 7).failed_again(
        UnreadableReason::RefusedByServer,
        Timestamp::from_millis(90),
    );
    again.unreadable = vec![retried.clone()];
    store.ingest(&again).await.unwrap();
    let mut sent = batch(&account, Vec::new(), None);
    sent.unreadable = vec![at("Sent", 1)];
    store.ingest(&sent).await.unwrap();

    assert_eq!(
        store.unreadable_messages(account.id).await.unwrap(),
        vec![at("INBOX", 4), retried.clone(), at("Sent", 1)]
    );
    let due_at = at("INBOX", 4).next_retry_at.unwrap();
    assert_eq!(
        store
            .unreadable_due(account.id, "INBOX", due_at)
            .await
            .unwrap(),
        vec![at("INBOX", 4)]
    );
    assert!(
        store
            .unreadable_due(account.id, "INBOX", Timestamp::from_millis(51))
            .await
            .unwrap()
            .is_empty()
    );

    // Read at last: storing the message ends its record.
    let mut found = incoming("found@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    found.location = Some(location("INBOX", 4));
    store
        .ingest(&batch(&account, vec![found], None))
        .await
        .unwrap();
    store
        .forget_unreadable(account.id, &location("Sent", 1))
        .await
        .unwrap();
    assert_eq!(
        store.unreadable_messages(account.id).await.unwrap(),
        vec![retried]
    );
    store.reset_folder(account.id, "INBOX").await.unwrap();
    assert!(
        store
            .unreadable_messages(account.id)
            .await
            .unwrap()
            .is_empty()
    );
}

/// A message recorded again as a first failure (found once more by a
/// later pass) keeps the tries already counted, so its retries still end
/// (review M-7); a later failure of the record itself replaces it.
pub async fn a_new_failure_keeps_the_tries_already_counted(store: &dyn Store) {
    use crate::Timestamp;
    use crate::model::{UnreadableMessage, UnreadableReason};
    let account = setup(store).await;
    let fresh = |at| {
        UnreadableMessage::new(
            MessageLocation {
                folder: "INBOX".into(),
                uidvalidity: 3,
                uid: 7,
            },
            UnreadableReason::RefusedByServer,
            Timestamp::from_millis(at),
        )
    };
    let record = |unreadable: &UnreadableMessage| {
        let mut batch = batch(&account, Vec::new(), None);
        batch.unreadable = vec![unreadable.clone()];
        batch
    };
    let tried = fresh(50)
        .failed_again(
            UnreadableReason::RefusedByServer,
            Timestamp::from_millis(60),
        )
        .failed_again(UnreadableReason::NotParseable, Timestamp::from_millis(70));
    store.ingest(&record(&tried)).await.unwrap();
    store.ingest(&record(&fresh(80))).await.unwrap();
    assert_eq!(
        store.unreadable_messages(account.id).await.unwrap(),
        vec![tried.clone()]
    );
    let last = tried.failed_again(UnreadableReason::Unavailable, Timestamp::from_millis(90));
    store.ingest(&record(&last)).await.unwrap();
    assert_eq!(
        store.unreadable_messages(account.id).await.unwrap(),
        vec![last]
    );
}

/// A record of mail the server did not send counts no tries (stored with
/// `attempts == 0`), is replaced by its later failures, and remembers that
/// it was found among arriving mail even if found again by history.
pub async fn unavailable_records_count_no_tries_and_remember_arrival(store: &dyn Store) {
    use crate::Timestamp;
    use crate::model::{UnreadableMessage, UnreadableReason};
    let account = setup(store).await;
    let record = |unreadable: &UnreadableMessage| {
        let mut batch = batch(&account, Vec::new(), None);
        batch.unreadable = vec![unreadable.clone()];
        batch
    };
    let location = MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 3,
        uid: 7,
    };
    let first = UnreadableMessage::new(
        location.clone(),
        UnreadableReason::Unavailable,
        Timestamp::from_millis(50),
    )
    .with_arrived(true);
    assert_eq!(first.attempts, 0);
    store.ingest(&record(&first)).await.unwrap();
    assert_eq!(
        store.unreadable_messages(account.id).await.unwrap(),
        vec![first.clone()]
    );
    let again = first.clone().failed_again(
        UnreadableReason::Unavailable,
        Timestamp::from_millis(70_000),
    );
    store.ingest(&record(&again)).await.unwrap();
    assert_eq!(
        store.unreadable_messages(account.id).await.unwrap(),
        vec![again.clone()]
    );
    let from_history = UnreadableMessage::new(
        location,
        UnreadableReason::Unavailable,
        Timestamp::from_millis(80_000),
    );
    store.ingest(&record(&from_history)).await.unwrap();
    let stored = store.unreadable_messages(account.id).await.unwrap();
    assert_eq!(stored.len(), 1);
    assert!(stored[0].arrived, "{stored:?}");
    // Found again: its age, which sets the retry gap, still counts from
    // the first time.
    assert_eq!(stored[0].found_at, first.found_at, "{stored:?}");
}

/// The earliest retry of a folder after a given time: what the sync
/// worker waits for. Records already due then, final records and other
/// folders do not count.
pub async fn next_unreadable_retry_is_the_earliest_of_the_folder_after(store: &dyn Store) {
    use crate::Timestamp;
    use crate::model::{UnreadableMessage, UnreadableReason};
    let account = setup(store).await;
    let at = |folder: &str, uid, retry: Option<i64>| {
        let mut record = UnreadableMessage::new(
            MessageLocation {
                folder: folder.into(),
                uidvalidity: 3,
                uid,
            },
            UnreadableReason::RefusedByServer,
            Timestamp::from_millis(0),
        );
        record.next_retry_at = retry.map(Timestamp::from_millis);
        record
    };
    let mut records = batch(&account, Vec::new(), None);
    records.unreadable = vec![
        at("INBOX", 1, Some(100)),
        at("INBOX", 2, Some(500)),
        at("INBOX", 3, Some(300)),
        at("INBOX", 4, None),
        at("Sent", 5, Some(200)),
    ];
    store.ingest(&records).await.unwrap();
    let next = |folder: &'static str, after| {
        store.next_unreadable_retry(account.id, folder, Timestamp::from_millis(after))
    };
    assert_eq!(
        next("INBOX", 0).await.unwrap(),
        Some(Timestamp::from_millis(100))
    );
    assert_eq!(
        next("INBOX", 100).await.unwrap(),
        Some(Timestamp::from_millis(300))
    );
    assert_eq!(next("INBOX", 500).await.unwrap(), None);
    assert_eq!(next("Archive", 0).await.unwrap(), None);
}

/// `\Seen` on the server marks the stored message read, once; unknown
/// UIDs, other UIDVALIDITYs and outgoing mail are left alone.
pub async fn seen_on_server_marks_read_once(store: &dyn Store) {
    let account = setup(store).await;
    let located = |id: &str, from: &str, to: &str, uid| {
        let mut message = incoming(id, from, &[to], 1_000);
        message.location = Some(MessageLocation {
            folder: "INBOX".into(),
            uidvalidity: 3,
            uid,
        });
        message
    };
    let outcome = store
        .ingest(&batch(
            &account,
            vec![
                located("s1@pulse.example", "anna@pulse.example", OWNER, 1),
                located("s2@pulse.example", "anna@pulse.example", OWNER, 2),
                located("s3@pulse.example", OWNER, "anna@pulse.example", 3),
            ],
            None,
        ))
        .await
        .unwrap();
    let chat = outcome.conversations[0];
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 2);

    let changed = store
        .mark_seen_on_server(account.id, "INBOX", 3, &[1, 3, 99])
        .await
        .unwrap();
    assert_eq!(changed, vec![chat]);
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 1);
    assert!(store.message(outcome.inserted[0]).await.unwrap().seen);
    assert!(!store.message(outcome.inserted[1]).await.unwrap().seen);

    let stale = store
        .mark_seen_on_server(account.id, "INBOX", 4, &[2])
        .await
        .unwrap();
    let repeated = store
        .mark_seen_on_server(account.id, "INBOX", 3, &[1])
        .await
        .unwrap();
    assert!(stale.is_empty() && repeated.is_empty());
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 1);
}
