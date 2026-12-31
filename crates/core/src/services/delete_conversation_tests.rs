//! Tests of [`DeleteService::delete_conversation`] against the in-memory
//! server and store.

use super::tests::{gone_here, mail, request, service, with_trash};
use super::*;
use crate::Timestamp;
use crate::model::{Draft, FolderRole};
use crate::ports::{ConversationRepo, DraftRepo, MessageRepo, SyncStateRepo};
use crate::services::SendService;
use crate::testing::RecordingWorkers;
use crate::testing::fixtures::{OWNER, mailbox};
use crate::testing::server_fixture::ServerFixture;

async fn chat_of(f: &ServerFixture, message: MessageId) -> ConversationId {
    f.store.message(message).await.unwrap().conversation_id
}

async fn chat_is_gone(f: &ServerFixture, chat: ConversationId) -> bool {
    matches!(
        f.store.conversation(chat).await,
        Err(CoreError::NotFound(_))
    )
}

async fn chat_with_ben(f: &ServerFixture) -> ConversationId {
    let ben = mailbox("ben@pulse.example", None);
    let now = Timestamp::from_millis(1);
    let chat = f.store.open_direct(f.account.id, &ben, now).await;
    chat.unwrap().id
}

#[tokio::test]
async fn a_chat_goes_to_trash_with_its_draft_and_others_stay() {
    let f = with_trash().await;
    let first = f.arrive(&mail("c1@pulse.example")).await;
    let second = f.arrive(&mail("c2@pulse.example")).await;
    let (chat, other) = (chat_of(&f, first).await, chat_with_ben(&f).await);
    let blob = f.blobs.put(b"unsent").await.unwrap();
    let draft = Draft {
        conversation_id: chat,
        account_id: f.account.id,
        body_text: "Unsent".into(),
        reply_to: None,
        bcc: Vec::new(),
        attachments: vec![crate::model::DraftAttachment {
            file_name: "plan.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 6,
            blob,
        }],
        updated_at: Timestamp::from_millis(1),
        from: None,
        to: None,
        unsigned: false,
    };
    f.store.save_draft(&draft).await.unwrap();
    let mut events = f.events.subscribe();

    let outcome = service(&f).delete_conversation(chat).await.unwrap();

    assert_eq!(outcome, ConversationDeletion::Deleted);
    assert!(f.ids_on_server("INBOX").is_empty());
    assert_eq!(
        f.ids_on_server("Trash"),
        vec!["c1@pulse.example", "c2@pulse.example"]
    );
    assert!(gone_here(&f, first).await && gone_here(&f, second).await);
    assert!(chat_is_gone(&f, chat).await);
    assert!(!chat_is_gone(&f, other).await);
    assert!(f.store.draft(chat).await.unwrap().is_none());
    assert!(matches!(
        f.blobs.get(blob).await,
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(
        events.try_recv(),
        Some(CoreEvent::ConversationsChanged {
            account: f.account.id
        })
    );
}

/// An unsent message is nowhere but here: the chat is not touched at all.
#[tokio::test]
async fn an_unsent_message_keeps_the_whole_chat() {
    let f = with_trash().await;
    let received = f.arrive(&mail("c1@pulse.example")).await;
    let chat = chat_of(&f, received).await;
    let send = SendService::new(
        f.store.clone(),
        f.blobs.clone(),
        f.writer.clone(),
        Arc::new(RecordingWorkers::new()),
        f.clock.clone(),
        f.events.clone(),
    );
    send.send(request(chat)).await.unwrap();

    let result = service(&f).delete_conversation(chat).await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert_eq!(f.ids_on_server("INBOX"), vec!["c1@pulse.example"]);
    assert_eq!(f.store.message_ids(chat).await.unwrap().len(), 2);
    assert_eq!(f.sessions.runs(), 0, "nothing was sent to the server");
}

#[tokio::test]
async fn without_a_trash_folder_the_chat_stays() {
    let f = ServerFixture::new().await;
    f.save_folders().await;
    let message = f.arrive(&mail("c1@pulse.example")).await;
    let chat = chat_of(&f, message).await;

    let result = service(&f).delete_conversation(chat).await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert!(!gone_here(&f, message).await);
    assert_eq!(f.ids_on_server("INBOX"), vec!["c1@pulse.example"]);
}

/// The chat keeps what did not move, and also a message only Pulse has.
#[tokio::test]
async fn a_failure_part_way_keeps_the_chat_with_the_rest() {
    let f = with_trash().await;
    f.server.add_folder(OWNER, "Archive", None);
    f.server.add_folder(OWNER, "Old", None);
    let mut stored = Vec::new();
    for (folder, id) in [
        ("Archive", "c1@pulse.example"),
        ("Old", "c2@pulse.example"),
        ("INBOX", "c3@pulse.example"),
    ] {
        let raw = mail(id);
        let at = f.deliver(folder, &raw);
        stored.push(f.store_whole(&raw, &[at]).await);
    }
    f.store.reset_folder(f.account.id, "Old").await.unwrap();
    let chat = chat_of(&f, stored[0]).await;
    f.server.refuse_move(OWNER, "INBOX");

    let result = service(&f).delete_conversation(chat).await;

    assert!(matches!(result, Err(CoreError::Protocol(_))), "{result:?}");
    assert_eq!(f.ids_on_server("Trash"), vec!["c1@pulse.example"]);
    assert_eq!(f.store.message_ids(chat).await.unwrap(), &stored[1..]);

    let kept = f.store.message_locations(stored[2]).await.unwrap();
    assert_eq!(kept.len(), 1, "still known on the server");
}

/// What Pulse stored about the server may be out of date: a message just
/// sent has no location yet, one is in a folder numbered anew, one in a
/// folder that is gone. Those the server still has go to Trash.
#[tokio::test]
async fn mail_is_looked_up_where_the_server_has_it_now() {
    let f = with_trash().await;
    f.server.add_folder(OWNER, "Sent", Some(FolderRole::Sent));
    f.server.add_folder(OWNER, "Old", None);
    let mut stored = Vec::new();
    for (folder, id) in [
        ("Sent", "c1@pulse.example"),
        ("INBOX", "c2@pulse.example"),
        ("Old", "c3@pulse.example"),
    ] {
        let raw = mail(id);
        let at = f.deliver(folder, &raw);
        stored.push(f.store_whole(&raw, &[at]).await);
    }
    let chat = chat_of(&f, stored[0]).await;
    f.store.reset_folder(f.account.id, "Sent").await.unwrap();
    f.server.reset_uidvalidity(OWNER, "INBOX");
    f.server.remove_folder(OWNER, "Old");

    let outcome = service(&f).delete_conversation(chat).await.unwrap();

    assert_eq!(outcome, ConversationDeletion::Deleted);
    assert!(f.ids_on_server("Sent").is_empty());
    assert!(f.ids_on_server("INBOX").is_empty());
    let mut trashed = f.ids_on_server("Trash");
    trashed.sort();
    assert_eq!(trashed, vec!["c1@pulse.example", "c2@pulse.example"]);
    assert!(chat_is_gone(&f, chat).await);
}

/// Mail to oneself is in INBOX and in Sent, and sync may know only one of
/// the copies; the other would bring the chat back.
#[tokio::test]
async fn both_copies_of_mail_to_oneself_go_to_trash() {
    let f = with_trash().await;
    f.server.add_folder(OWNER, "Sent", Some(FolderRole::Sent));
    let raw = format!(
        "From: {OWNER}\r\nTo: {OWNER}\r\nSubject: Note\r\n\
         Message-ID: <n1@pulse.example>\r\nDate: 2000\r\n\r\nBuy milk"
    );
    let inbox = f.deliver("INBOX", raw.as_bytes());
    f.deliver("Sent", raw.as_bytes());
    let note = f.store_whole(raw.as_bytes(), &[inbox]).await;
    let chat = chat_of(&f, note).await;

    service(&f).delete_conversation(chat).await.unwrap();

    assert!(f.ids_on_server("INBOX").is_empty());
    assert!(f.ids_on_server("Sent").is_empty());
    assert_eq!(f.ids_on_server("Trash").len(), 2);
}

/// One of a message's two known folders was numbered anew: that copy is
/// found again, the other is moved from where it was.
#[tokio::test]
async fn a_copy_in_a_renumbered_folder_is_not_left_behind() {
    let f = with_trash().await;
    f.server.add_folder(OWNER, "Sent", Some(FolderRole::Sent));
    let raw = mail("c1@pulse.example");
    let at = [f.deliver("INBOX", &raw), f.deliver("Sent", &raw)];
    let message = f.store_whole(&raw, &at).await;
    let chat = chat_of(&f, message).await;
    f.server.reset_uidvalidity(OWNER, "INBOX");

    service(&f).delete_conversation(chat).await.unwrap();

    assert!(f.ids_on_server("INBOX").is_empty());
    assert!(f.ids_on_server("Sent").is_empty());
    assert_eq!(f.ids_on_server("Trash").len(), 2);
}

/// What moved before the failure is deleted here, batch by batch.
#[tokio::test]
async fn a_long_chat_keeps_exactly_what_did_not_move() {
    let f = with_trash().await;
    f.server.add_folder(OWNER, "Archive", None);
    for number in 0..BATCH + 2 {
        let raw = mail(&format!("a{number}@pulse.example"));
        let at = f.deliver("Archive", &raw);
        f.store_whole(&raw, &[at]).await;
    }
    let mut kept = Vec::new();
    for number in 0..3 {
        let id = f.arrive(&mail(&format!("i{number}@pulse.example"))).await;
        kept.push(id);
    }
    let chat = chat_of(&f, kept[0]).await;
    f.server.refuse_move(OWNER, "INBOX");

    let result = service(&f).delete_conversation(chat).await;

    assert!(matches!(result, Err(CoreError::Protocol(_))), "{result:?}");
    assert_eq!(f.ids_on_server("Trash").len(), BATCH + 2);
    assert_eq!(f.ids_on_server("INBOX").len(), 3);
    assert_eq!(f.store.message_ids(chat).await.unwrap(), kept);
}

#[tokio::test]
async fn an_empty_chat_needs_no_server() {
    let f = ServerFixture::new().await;
    let chat = chat_with_ben(&f).await;

    service(&f).delete_conversation(chat).await.unwrap();

    assert!(chat_is_gone(&f, chat).await);
    let again = service(&f).delete_conversation(chat).await;
    assert!(matches!(again, Err(CoreError::NotFound(_))), "{again:?}");
}

#[tokio::test]
async fn mail_that_arrives_meanwhile_keeps_the_chat() {
    let f = with_trash().await;
    let old = f.arrive(&mail("c1@pulse.example")).await;
    let chat = chat_of(&f, old).await;
    f.sessions.hold(true);
    let deleting = service(&f);
    // `join!` polls the deletion first: it lists the chat's messages and
    // waits for the server before the new mail arrives.
    let (deleted, new) = tokio::join!(deleting.delete_conversation(chat), async {
        let new = f.arrive(&mail("c2@pulse.example")).await;
        f.sessions.hold(false);
        new
    });
    assert_eq!(deleted.unwrap(), ConversationDeletion::KeptNewMail);

    assert!(gone_here(&f, old).await);
    assert_eq!(f.store.message_ids(chat).await.unwrap(), vec![new]);
    assert_eq!(f.ids_on_server("INBOX"), vec!["c2@pulse.example"]);
}

#[test]
fn long_chats_are_moved_in_batches() {
    let location = |folder: &str, uid| MessageLocation {
        folder: folder.into(),
        uidvalidity: 1,
        uid,
    };
    let located: Vec<Located> = (1..=1_201)
        .map(|uid| Located {
            id: MessageId::new(),
            locations: vec![location("INBOX", uid), location("Trash", uid)],
        })
        .collect();

    let groups = groups(&located, "Trash");

    let sizes: Vec<usize> = groups.iter().map(|group| group.members.len()).collect();
    assert_eq!(sizes, [500, 500, 201]);
    assert!(groups.iter().all(|group| group.folder == "INBOX"));
    assert_eq!(groups[1].members[0], (501, located[500].id));
}
