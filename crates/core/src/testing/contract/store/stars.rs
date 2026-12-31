//! Star cases of the [`Store`] contract (ADR 0040): what differs from read
//! marks, which share the rest (`marks.rs`).

use super::setup;
use super::sync::located;
use crate::model::{Account, Mark, MessageFlags, MessageLocation, ServerMark};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, batch, incoming};
use crate::{ConversationId, CoreError, MessageId};

const STARRED: MessageFlags = MessageFlags {
    seen: false,
    answered: false,
    flagged: true,
    deleted: false,
    draft: false,
};

fn star(folder: &str, uidvalidity: u32, uid: u32, set: bool) -> ServerMark {
    ServerMark {
        location: MessageLocation {
            folder: folder.into(),
            uidvalidity,
            uid,
        },
        mark: Mark::Star,
        set,
    }
}

/// A chat with one message, unread, at INBOX (UIDVALIDITY 7) UID 10.
async fn chat(store: &dyn Store) -> (Account, ConversationId, MessageId) {
    let account = setup(store).await;
    let message = located("s1@pulse.example", "INBOX", 7, 10);
    let outcome = store.ingest(&batch(&account, vec![message], None)).await;
    let outcome = outcome.unwrap();
    (account, outcome.conversations[0], outcome.inserted[0])
}

async fn is_starred(store: &dyn Store, message: MessageId) -> bool {
    store.message(message).await.unwrap().starred
}

/// A star is queued for every copy, once, and leaves the read state alone;
/// taking it off queues that.
pub async fn a_star_is_queued_for_the_server(store: &dyn Store) {
    let (account, chat, message) = chat(store).await;
    let copy = located("s1@pulse.example", "Archive", 2, 5);
    let copy = batch(&account, vec![copy], None);
    store.ingest(&copy).await.unwrap();
    let queued = || async { store.marks_to_push(account.id).await.unwrap() };

    assert_eq!(store.set_starred(message, true).await.unwrap(), Some(chat));
    assert_eq!(store.set_starred(message, true).await.unwrap(), None);
    assert!(is_starred(store, message).await);
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 1);
    let on_its_way = queued().await;
    assert_eq!(
        on_its_way,
        [star("Archive", 2, 5, true), star("INBOX", 7, 10, true)]
    );

    // Taken off while the first one was on its way.
    assert_eq!(store.set_starred(message, false).await.unwrap(), Some(chat));
    store.marks_pushed(account.id, &on_its_way).await.unwrap();
    assert_eq!(
        queued().await,
        [star("Archive", 2, 5, false), star("INBOX", 7, 10, false)]
    );
    store
        .marks_pushed(account.id, &queued().await)
        .await
        .unwrap();
    assert!(queued().await.is_empty());
    assert!(matches!(
        store.set_starred(MessageId::new(), true).await,
        Err(CoreError::NotFound(_))
    ));
}

/// A read mark and a star of one message wait and are settled apart.
pub async fn a_star_and_a_read_mark_wait_apart(store: &dyn Store) {
    let (account, chat, message) = chat(store).await;
    store.mark_read(chat).await.unwrap();
    store.set_starred(message, true).await.unwrap();

    let queued = store.marks_to_push(account.id).await.unwrap();
    let marks: Vec<Mark> = queued.iter().map(|mark| mark.mark).collect();
    assert_eq!(marks, [Mark::Read, Mark::Star]);
    store.marks_pushed(account.id, &queued[..1]).await.unwrap();

    let queued = store.marks_to_push(account.id).await.unwrap();
    assert_eq!(queued, [star("INBOX", 7, 10, true)]);
    // The read mark no longer waits, so unread there is news; the star does.
    let unread = [(10, MessageFlags::default())];
    let changed = store.apply_server_flags(account.id, "INBOX", 7, &unread);
    assert_eq!(changed.await.unwrap(), [chat]);
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 1);
    assert!(is_starred(store, message).await);
}

/// A star another client puts on a message or takes off is taken over, for
/// the user's own messages too; one Pulse's star was refused for stays.
pub async fn stars_on_the_server_are_taken_over(store: &dyn Store) {
    let (account, chat, message) = chat(store).await;
    let mut sent = incoming("o1@pulse.example", OWNER, &["anna@pulse.example"], 1_000);
    sent.location = Some(star("INBOX", 7, 11, true).location);
    let sent = store.ingest(&batch(&account, vec![sent], None)).await;
    let sent = sent.unwrap().inserted[0];
    let hear = |uid, flags| async move {
        let flags = [(uid, flags)];
        let heard = store.apply_server_flags(account.id, "INBOX", 7, &flags);
        heard.await.unwrap()
    };

    assert_eq!(hear(10, STARRED).await, [chat]);
    assert!(is_starred(store, message).await);
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 1);
    assert!(hear(10, STARRED).await.is_empty(), "said before");
    assert_eq!(hear(10, MessageFlags::default()).await, [chat]);
    assert!(!is_starred(store, message).await);
    assert_eq!(hear(11, STARRED).await, [chat]);
    assert!(is_starred(store, sent).await);
    assert!(store.marks_to_push(account.id).await.unwrap().is_empty());

    store.set_starred(message, true).await.unwrap();
    let refused = store.marks_to_push(account.id).await.unwrap();
    store.marks_refused(account.id, &refused).await.unwrap();
    assert!(hear(10, MessageFlags::default()).await.is_empty());
    assert!(is_starred(store, message).await);
}

/// New mail brings its star. A known message found with one at another place
/// gets it; found without, it keeps its own, which goes there too: also the
/// first copy of a sent message, starred before the server had any.
pub async fn a_star_follows_the_copies_of_a_message(store: &dyn Store) {
    let (account, chat, message) = chat(store).await;
    let copy = |uid, starred| {
        let mut message = located("s1@pulse.example", "Archive", 2, uid);
        message.starred = starred;
        batch(&account, vec![message], None)
    };
    let found = store.ingest(&copy(5, true)).await.unwrap();
    assert_eq!(found.remarked, [chat]);
    assert!(is_starred(store, message).await);
    assert!(store.marks_to_push(account.id).await.unwrap().is_empty());

    let found = store.ingest(&copy(6, false)).await.unwrap();
    assert!(found.remarked.is_empty());
    assert!(is_starred(store, message).await);
    let queued = store.marks_to_push(account.id).await.unwrap();
    assert_eq!(queued, [star("Archive", 2, 6, true)]);

    let mut new = located("s2@pulse.example", "INBOX", 7, 12);
    new.starred = true;
    let new = store.ingest(&batch(&account, vec![new], None)).await;
    assert!(is_starred(store, new.unwrap().inserted[0]).await);

    let sent = |location| {
        let mut sent = incoming("o1@pulse.example", OWNER, &["anna@pulse.example"], 1_000);
        sent.location = location;
        batch(&account, vec![sent], None)
    };
    let own = store.ingest(&sent(None)).await.unwrap().inserted[0];
    store.set_starred(own, true).await.unwrap();
    let at = star("Sent", 3, 1, true);
    store
        .ingest(&sent(Some(at.location.clone())))
        .await
        .unwrap();
    let queued = store.marks_to_push(account.id).await.unwrap();
    assert!(queued.contains(&at), "{queued:?}");
}

/// Another program took the star off and moved the message: at the new place
/// that is news, for what the server said last goes along.
pub async fn a_moved_message_hears_of_its_star(store: &dyn Store) {
    let (account, chat, message) = chat(store).await;
    let inbox = [(10, STARRED)];
    let changed = store
        .apply_server_flags(account.id, "INBOX", 7, &inbox)
        .await;
    assert_eq!(changed.unwrap(), [chat]);
    let from = star("INBOX", 7, 10, true).location;
    let to = star("Work", 3, 4, true).location;
    store
        .move_location(account.id, &from, Some(&to))
        .await
        .unwrap();
    assert!(is_starred(store, message).await);

    let plain = [(4, MessageFlags::default())];
    let changed = store
        .apply_server_flags(account.id, "Work", 3, &plain)
        .await;
    assert_eq!(changed.unwrap(), [chat]);
    assert!(!is_starred(store, message).await);
}
