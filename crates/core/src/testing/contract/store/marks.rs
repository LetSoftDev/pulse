//! Read-mark cases of the [`Store`] contract (ADR 0016): marks made here
//! are queued for the server, changes made there are taken over.

use super::setup;
use super::sync::located;
use crate::ConversationId;
use crate::model::{Account, Mark, MessageFlags, MessageLocation, ServerMark};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, batch, incoming};

fn mark(folder: &str, uidvalidity: u32, uid: u32, seen: bool) -> ServerMark {
    ServerMark {
        location: MessageLocation {
            folder: folder.into(),
            uidvalidity,
            uid,
        },
        mark: Mark::Read,
        set: seen,
    }
}

/// The flags of messages that are seen, or not, and nothing else.
pub(super) fn seen(flags: &[(u32, bool)]) -> Vec<(u32, MessageFlags)> {
    let flags = flags.iter().map(|(uid, seen)| {
        let flags = MessageFlags {
            seen: *seen,
            ..MessageFlags::default()
        };
        (*uid, flags)
    });
    flags.collect()
}

/// A chat with one message, unread, at INBOX (UIDVALIDITY 7) UID 10.
async fn unread_chat(store: &dyn Store) -> (Account, ConversationId) {
    let account = setup(store).await;
    let message = located("s1@pulse.example", "INBOX", 7, 10);
    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    (account, outcome.conversations[0])
}

/// The unread count, and whether the count equals the unread messages.
async fn unread(store: &dyn Store, chat: ConversationId) -> u32 {
    let count = store.conversation(chat).await.unwrap().unread_count;
    let page = store.messages_page(chat, None, 100).await.unwrap();
    let unread = page.iter().filter(|message| !message.seen).count();
    assert_eq!(
        usize::try_from(count).unwrap(),
        unread,
        "count and messages"
    );
    count
}

/// What the server says about INBOX (UIDVALIDITY 7) UID 10.
async fn server_says(store: &dyn Store, account: &Account, set: bool) -> Vec<ConversationId> {
    store
        .apply_server_flags(account.id, "INBOX", 7, &seen(&[(10, set)]))
        .await
        .unwrap()
}

/// A message read in Pulse that comes back at a new location unread on
/// the server (its folder's UIDVALIDITY changed, which dropped the queued
/// mark) gets its read mark queued again; one the server has read, or one
/// unread here, does not.
pub async fn a_read_message_found_again_unread_queues_its_mark(store: &dyn Store) {
    let account = setup(store).await;
    let first = store
        .ingest(&batch(
            &account,
            vec![
                located("r1@pulse.example", "INBOX", 7, 10),
                located("r2@pulse.example", "INBOX", 7, 11),
            ],
            None,
        ))
        .await
        .unwrap();
    store.mark_read(first.conversations[0]).await.unwrap();
    store.reset_folder(account.id, "INBOX").await.unwrap();
    let mut seen_there = located("r2@pulse.example", "INBOX", 8, 2);
    seen_there.seen = true;

    store
        .ingest(&batch(
            &account,
            vec![located("r1@pulse.example", "INBOX", 8, 1), seen_there],
            None,
        ))
        .await
        .unwrap();

    assert_eq!(
        store.marks_to_push(account.id).await.unwrap(),
        vec![mark("INBOX", 8, 1, true)]
    );
    let unread = store
        .ingest(&batch(
            &account,
            vec![located("r3@pulse.example", "INBOX", 8, 3)],
            None,
        ))
        .await
        .unwrap();
    assert_eq!(unread.inserted.len(), 1);
    store
        .ingest(&batch(
            &account,
            vec![located("r3@pulse.example", "Archive", 1, 1)],
            None,
        ))
        .await
        .unwrap();
    assert_eq!(store.marks_to_push(account.id).await.unwrap().len(), 1);
}

/// `mark_read` queues a mark for every location of the messages it marks;
/// pushed marks are cleared, and a folder reset drops its queued marks.
pub async fn mark_read_queues_its_marks_for_the_server(store: &dyn Store) {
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
    let copy = located("s1@pulse.example", "Archive", 2, 5);
    store
        .ingest(&batch(&account, vec![copy], None))
        .await
        .unwrap();
    let queued = || async { store.marks_to_push(account.id).await.unwrap() };
    assert!(queued().await.is_empty());

    let chat = first.conversations[0];
    assert_eq!(store.mark_read(chat).await.unwrap().len(), 2);

    let archived = mark("Archive", 2, 5, true);
    let inbox = [mark("INBOX", 7, 10, true), mark("INBOX", 7, 11, true)];
    assert_eq!(
        queued().await,
        [archived.clone(), inbox[0].clone(), inbox[1].clone()]
    );
    store
        .marks_pushed(account.id, &[archived, mark("INBOX", 7, 99, true)])
        .await
        .unwrap();
    assert_eq!(queued().await, inbox);
    assert!(store.mark_read(chat).await.unwrap().is_empty());
    assert_eq!(queued().await.len(), 2);

    store.reset_folder(account.id, "INBOX").await.unwrap();
    assert!(queued().await.is_empty());
}

/// `mark_unread` marks the newest incoming message only, and queues it.
pub async fn mark_unread_marks_the_newest_incoming_message(store: &dyn Store) {
    let account = setup(store).await;
    let mut older = located("u1@pulse.example", "INBOX", 7, 10);
    older.date = crate::Timestamp::from_millis(1_000);
    let mut newer = located("u2@pulse.example", "INBOX", 7, 11);
    newer.date = crate::Timestamp::from_millis(2_000);
    let mut reply = incoming("u3@pulse.example", OWNER, &["anna@pulse.example"], 3_000);
    reply.seen = true;
    let outcome = store
        .ingest(&batch(&account, vec![newer, older, reply], None))
        .await
        .unwrap();
    let chat = outcome.conversations[0];
    assert_eq!(
        store.mark_unread(chat).await.unwrap(),
        None,
        "unread already"
    );
    store.mark_read(chat).await.unwrap();
    let marks = store.marks_to_push(account.id).await.unwrap();
    store.marks_pushed(account.id, &marks).await.unwrap();

    let marked = store.mark_unread(chat).await.unwrap();

    assert_eq!(marked, Some(outcome.inserted[0]));
    assert_eq!(unread(store, chat).await, 1);
    assert_eq!(
        store.marks_to_push(account.id).await.unwrap(),
        [mark("INBOX", 7, 11, false)]
    );
    assert_eq!(store.mark_unread(chat).await.unwrap(), None);
    assert_eq!(unread(store, chat).await, 1);
}

/// Nothing to mark unread: a chat without incoming mail, or none at all.
pub async fn mark_unread_needs_an_incoming_message(store: &dyn Store) {
    let account = setup(store).await;
    let sent = incoming("o1@pulse.example", OWNER, &["anna@pulse.example"], 1_000);
    let outcome = store
        .ingest(&batch(&account, vec![sent], None))
        .await
        .unwrap();
    let chat = outcome.conversations[0];

    assert_eq!(store.mark_unread(chat).await.unwrap(), None);
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 0);
    assert!(matches!(
        store.mark_unread(ConversationId::new()).await,
        Err(crate::CoreError::NotFound(_))
    ));
}

/// A mark changed while the previous one was on its way to the server
/// stays queued, with the new state.
pub async fn a_mark_changed_while_it_was_pushed_stays_queued(store: &dyn Store) {
    let (account, chat) = unread_chat(store).await;
    store.mark_read(chat).await.unwrap();
    let on_its_way = store.marks_to_push(account.id).await.unwrap();
    assert_eq!(on_its_way, [mark("INBOX", 7, 10, true)]);
    store.mark_unread(chat).await.unwrap();

    store.marks_pushed(account.id, &on_its_way).await.unwrap();

    assert_eq!(
        store.marks_to_push(account.id).await.unwrap(),
        [mark("INBOX", 7, 10, false)]
    );
}

/// `\Seen` on the server marks the stored message read, once; unknown
/// UIDs, other UIDVALIDITYs and outgoing mail are left alone.
pub async fn seen_on_server_marks_read_once(store: &dyn Store) {
    let account = setup(store).await;
    let at = |id: &str, from: &str, to: &str, uid| {
        let mut message = incoming(id, from, &[to], 1_000);
        message.location = Some(mark("INBOX", 3, uid, true).location);
        message
    };
    let outcome = store
        .ingest(&batch(
            &account,
            vec![
                at("s1@pulse.example", "anna@pulse.example", OWNER, 1),
                at("s2@pulse.example", "anna@pulse.example", OWNER, 2),
                at("s3@pulse.example", OWNER, "anna@pulse.example", 3),
            ],
            None,
        ))
        .await
        .unwrap();
    let chat = outcome.conversations[0];
    let apply = |uidvalidity, flags: &'static [(u32, bool)]| async move {
        store
            .apply_server_flags(account.id, "INBOX", uidvalidity, &seen(flags))
            .await
            .unwrap()
    };
    let count = || async { store.conversation(chat).await.unwrap().unread_count };
    assert_eq!(count().await, 2);

    let changed = apply(3, &[(1, true), (2, false), (3, true), (99, true)]).await;
    assert_eq!(changed, vec![chat]);
    assert_eq!(count().await, 1);
    assert!(store.message(outcome.inserted[0]).await.unwrap().seen);
    assert!(!store.message(outcome.inserted[1]).await.unwrap().seen);

    assert!(apply(4, &[(2, true)]).await.is_empty(), "UIDVALIDITY");
    assert!(apply(3, &[(1, true)]).await.is_empty(), "said before");
    assert!(apply(3, &[(3, false)]).await.is_empty(), "outgoing");
    assert_eq!(count().await, 1);
}

/// A message read here and on the server, then marked unread by another
/// client, becomes unread here; read there again, it is read here.
pub async fn unread_on_server_marks_unread(store: &dyn Store) {
    let (account, chat) = unread_chat(store).await;
    store.mark_read(chat).await.unwrap();
    let marks = store.marks_to_push(account.id).await.unwrap();
    store.marks_pushed(account.id, &marks).await.unwrap();
    assert!(server_says(store, &account, true).await.is_empty());

    assert_eq!(server_says(store, &account, false).await, [chat]);
    assert_eq!(unread(store, chat).await, 1);
    assert!(server_says(store, &account, false).await.is_empty());
    assert!(
        store.marks_to_push(account.id).await.unwrap().is_empty(),
        "nothing to tell the server"
    );

    assert_eq!(server_says(store, &account, true).await, [chat]);
    assert_eq!(unread(store, chat).await, 0);
}

/// While a mark made here waits, the server's older flag changes nothing;
/// also not when it is the flag that changed meanwhile.
pub async fn a_queued_mark_wins_over_the_server(store: &dyn Store) {
    let (account, chat) = unread_chat(store).await;
    store.mark_read(chat).await.unwrap();
    assert!(server_says(store, &account, false).await.is_empty());
    assert_eq!(unread(store, chat).await, 0);
    let marks = store.marks_to_push(account.id).await.unwrap();
    store.marks_pushed(account.id, &marks).await.unwrap();

    store.mark_unread(chat).await.unwrap();
    assert!(server_says(store, &account, true).await.is_empty());
    assert_eq!(unread(store, chat).await, 1);
    assert!(server_says(store, &account, false).await.is_empty());
    assert_eq!(unread(store, chat).await, 1);

    // Read, and marked unread and read again before the next sync, while
    // another client marked it unread: read is the last word here.
    let marks = store.marks_to_push(account.id).await.unwrap();
    store.marks_pushed(account.id, &marks).await.unwrap();
    assert_eq!(server_says(store, &account, true).await, [chat]);
    store.mark_unread(chat).await.unwrap();
    store.mark_read(chat).await.unwrap();
    assert!(server_says(store, &account, false).await.is_empty());
    assert_eq!(unread(store, chat).await, 0);
    assert_eq!(
        store.marks_to_push(account.id).await.unwrap(),
        [mark("INBOX", 7, 10, true)]
    );
}

/// A message read here and on the server that turns up again, unread, at a
/// higher UID of the same folder came back unread (a snooze, or moved away
/// and back): it is unread here, and the server's flag is left alone. An
/// older copy (a lower UID) says nothing new: it gets the read mark.
pub async fn a_message_that_comes_back_unread_is_unread(store: &dyn Store) {
    let (account, chat) = unread_chat(store).await;
    store.mark_read(chat).await.unwrap();
    let marks = store.marks_to_push(account.id).await.unwrap();
    store.marks_pushed(account.id, &marks).await.unwrap();
    let copy = |uid| {
        let message = located("s1@pulse.example", "INBOX", 7, uid);
        batch(&account, vec![message], None)
    };

    let older = store.ingest(&copy(4)).await.unwrap();
    assert!(older.remarked.is_empty());
    let marks = store.marks_to_push(account.id).await.unwrap();
    assert_eq!(marks, [mark("INBOX", 7, 4, true)]);
    store.marks_pushed(account.id, &marks).await.unwrap();

    let back = store.ingest(&copy(50)).await.unwrap();

    assert_eq!(back.remarked, [chat]);
    assert!(back.inserted.is_empty());
    assert_eq!(unread(store, chat).await, 1);
    let queued = store.marks_to_push(account.id).await.unwrap();
    assert!(queued.is_empty(), "{queued:?}");
}

/// A mark that waits is meant for every copy, also one found meanwhile.
pub async fn a_waiting_mark_covers_a_copy_found_meanwhile(store: &dyn Store) {
    let (account, chat) = unread_chat(store).await;
    store.mark_read(chat).await.unwrap();
    let message = located("s1@pulse.example", "INBOX", 7, 50);

    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();

    assert!(outcome.remarked.is_empty());
    assert_eq!(unread(store, chat).await, 0);
    assert_eq!(
        store.marks_to_push(account.id).await.unwrap(),
        [mark("INBOX", 7, 10, true), mark("INBOX", 7, 50, true)]
    );
}

/// A server that refuses a mark keeps its flag; hearing that flag again
/// does not undo the mark here.
pub async fn a_refused_mark_stays_here(store: &dyn Store) {
    let (account, chat) = unread_chat(store).await;
    store.mark_read(chat).await.unwrap();
    let marks = store.marks_to_push(account.id).await.unwrap();

    store.marks_refused(account.id, &marks).await.unwrap();

    assert!(store.marks_to_push(account.id).await.unwrap().is_empty());
    assert!(server_says(store, &account, false).await.is_empty());
    assert_eq!(unread(store, chat).await, 0);
}

/// Each copy of a message counts for itself: a copy that was unread all
/// along does not undo a read mark that came from another copy, and a
/// known message found at a second place already read there becomes read.
pub async fn only_a_change_of_a_copy_counts(store: &dyn Store) {
    let (account, chat) = unread_chat(store).await;
    let copy = |uid, seen| {
        let mut message = located("s1@pulse.example", "Archive", 2, uid);
        message.seen = seen;
        batch(&account, vec![message], None)
    };
    store.ingest(&copy(5, false)).await.unwrap();
    assert_eq!(server_says(store, &account, true).await, [chat]);

    let archive = |uid, set| async move {
        store
            .apply_server_flags(account.id, "Archive", 2, &seen(&[(uid, set)]))
            .await
            .unwrap()
    };
    assert!(archive(5, false).await.is_empty(), "unread all along");
    assert_eq!(unread(store, chat).await, 0);

    assert_eq!(server_says(store, &account, false).await, [chat]);
    let found = store.ingest(&copy(6, true)).await.unwrap();
    assert_eq!(found.remarked, [chat], "read at the new place");
    assert_eq!(unread(store, chat).await, 0);
}
