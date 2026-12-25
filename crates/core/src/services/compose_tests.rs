//! Tests of how a [`SendRequest`] becomes a message.

use super::*;
use crate::ports::{AccountRepo, ConversationRepo, MessageRepo};
use crate::testing::fixtures::{OWNER, account, batch, incoming, mailbox};
use crate::testing::{InMemoryBlobStore, InMemoryStore};

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";

struct Fixture {
    store: InMemoryStore,
    account: Account,
}

async fn fixture() -> Fixture {
    let store = InMemoryStore::new();
    let account = account();
    store.insert_account(&account).await.unwrap();
    Fixture { store, account }
}

impl Fixture {
    /// Stores mail from Anna to `to`; returns its conversation.
    async fn received(&self, id: &str, to: &[&str], subject: &str, at: i64) -> ConversationId {
        let mut mail = incoming(id, ANNA, to, at);
        mail.subject = Some(subject.to_owned());
        let batch = batch(&self.account, vec![mail], None);
        self.store.ingest(&batch).await.unwrap().conversations[0]
    }

    async fn compose(&self, conversation: ConversationId, text: &str) -> OutgoingMessage {
        let chat = self.store.conversation(conversation).await.unwrap();
        let blobs = InMemoryBlobStore::new();
        let now = Timestamp::from_millis(9_000);
        let request = request(conversation, text);
        outgoing(
            &self.store,
            &blobs,
            &request,
            &chat,
            &self.account,
            now,
            Vec::new(),
        )
        .await
        .unwrap()
    }
}

fn request(conversation: ConversationId, text: &str) -> SendRequest {
    SendRequest {
        conversation,
        body_text: text.into(),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        draft_revision: None,
        send_at: None,
    }
}

/// The peer's mail program must not show every line of a chat as a mail of
/// its own without a subject (AC-01; audit 2026-12-23, item 20).
#[tokio::test]
async fn a_chat_message_carries_on_the_thread_without_a_quote() {
    let f = fixture().await;
    let chat = f
        .received("p1@pulse.example", &[OWNER], "Flat", 1_000)
        .await;
    let message = f.compose(chat, "Friday at ten?").await;
    assert_eq!(message.subject.as_deref(), Some("Re: Flat"));
    let Composition::Continuation { references } = message.composition else {
        panic!("{:?}", message.composition);
    };
    assert_eq!(references, ["p1@pulse.example"]);
}

#[tokio::test]
async fn the_first_message_of_a_chat_has_a_subject() {
    let f = fixture().await;
    let ben = mailbox(BEN, None);
    let chat = f
        .store
        .open_direct(f.account.id, &ben, Timestamp::from_millis(1))
        .await
        .unwrap();
    let message = f.compose(chat.id, "Hi Ben!\nAre you in?").await;
    assert_eq!(message.subject.as_deref(), Some("Hi Ben!"));
    assert_eq!(message.composition, Composition::New);
}

/// What the composer shows is what the message is sent to.
#[tokio::test]
async fn the_recipients_shown_are_the_recipients_used() {
    let f = fixture().await;
    let thread = f
        .received("t1@pulse.example", &[OWNER, BEN], "Plan", 1_000)
        .await;
    let shown = recipients_of(&f.store, &request(thread, "")).await.unwrap();
    let message = f.compose(thread, "Fine").await;
    assert_eq!((&shown.to, &shown.cc), (&message.to, &message.cc));
    assert_eq!(shown.to[0].address.as_str(), ANNA);
    assert_eq!(shown.cc[0].address.as_str(), BEN);
}
