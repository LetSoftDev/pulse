//! Tests of how a [`SendRequest`] becomes a message.

use super::*;
use crate::model::{FiledMessage, OutboxJob, OutboxState};
use crate::ports::{
    AccountRepo, ConversationRepo, JoinedAddressRepo, MessageRepo, OutboxRepo, QueuedSend,
};
use crate::testing::fixtures::{OWNER, account, addr, batch, incoming, mailbox};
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

    /// A message to `to` that answers `parent` and waits for its time.
    async fn scheduled(&self, id: &str, to: &[&str], parent: Option<&str>) -> OutboxJob {
        let mut mail = incoming(id, OWNER, to, 5_000);
        mail.subject = parent.is_none().then(|| "The surprise".to_owned());
        mail.references = parent.into_iter().map(str::to_owned).collect();
        mail.body_text = "The surprise is on Monday".into();
        let at = Timestamp::from_millis(90_000);
        let send = QueuedSend {
            account_id: self.account.id,
            message: FiledMessage::new(&self.account.own_addresses(), mail),
            mime_blob: crate::BlobId::new(),
            now: Timestamp::from_millis(5_000),
            due: at,
            send_at: Some(at),
            clears_draft: None,
            typed: None,
        };
        self.store.enqueue(&send).await.unwrap()
    }

    async fn compose(&self, conversation: ConversationId, text: &str) -> OutgoingMessage {
        self.compose_request(&request(conversation, text)).await
    }

    async fn compose_request(&self, request: &SendRequest) -> OutgoingMessage {
        let chat = self.store.conversation(request.conversation).await.unwrap();
        let blobs = InMemoryBlobStore::new();
        let now = Timestamp::from_millis(9_000);
        outgoing(
            &self.store,
            &blobs,
            request,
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
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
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
    let shown = shown(&f.store, &request(thread, ""))
        .await
        .unwrap()
        .recipients;
    let message = f.compose(thread, "Fine").await;
    assert_eq!((&shown.to, &shown.cc), (&message.to, &message.cc));
    assert_eq!(shown.to[0].address.as_str(), ANNA);
    assert_eq!(shown.cc[0].address.as_str(), BEN);
}

/// What waits for Monday must not get out with today's message: neither
/// quoted, nor as a subject, nor may it choose the recipients.
#[tokio::test]
async fn a_message_that_waits_is_not_quoted_in_a_thread() {
    let f = fixture().await;
    let thread = f
        .received("t1@pulse.example", &[OWNER, BEN], "Plan", 1_000)
        .await;
    // More than `latest` reads at once.
    for n in 0..=LOOK_BACK {
        let id = format!("later{n}@pulse.example");
        let mut job = f
            .scheduled(&id, &[ANNA, BEN], Some("t1@pulse.example"))
            .await;
        assert_eq!(job.conversation_id, thread);
        if n == 0 {
            // Its time passed and it was not sent: still nobody has it.
            job.miss().unwrap();
            f.store.save_job(&job, OutboxState::Queued).await.unwrap();
        }
    }
    let message = f.compose(thread, "Lunch today?").await;
    let Composition::Reply {
        original,
        in_reply_to,
        ..
    } = &message.composition
    else {
        panic!("{:?}", message.composition);
    };
    let original = original.as_ref().unwrap();
    assert!(!original.body_text.contains("surprise"));
    assert_eq!(in_reply_to.as_deref(), Some("t1@pulse.example"));
    assert_eq!(message.subject.as_deref(), Some("Re: Plan"));
    assert_eq!(message.cc[0].address.as_str(), BEN, "everybody is asked");
}

#[tokio::test]
async fn a_message_that_waits_does_not_name_the_chat() {
    let f = fixture().await;
    let job = f.scheduled("later@pulse.example", &[ANNA], None).await;
    let message = f.compose(job.conversation_id, "Are you free today?").await;
    assert_eq!(message.subject.as_deref(), Some("Are you free today?"));
    assert_eq!(message.composition, Composition::New);
}

/// The subject of an encrypted message was hidden; mail that follows it in
/// the open must not name it.
#[tokio::test]
async fn an_encrypted_subject_is_not_repeated() {
    for (to, n) in [(&[OWNER][..], 1), (&[OWNER, BEN][..], 2)] {
        let f = fixture().await;
        let mut mail = incoming(&format!("e{n}@pulse.example"), ANNA, to, 1_000);
        mail.subject = Some("The secret plan".into());
        mail.encryption = Some(crate::model::Encryption::Signed);
        mail.quotable = true;
        let stored = f.store.ingest(&batch(&f.account, vec![mail], None)).await;
        let stored = stored.unwrap();
        let chat = stored.conversations[0];

        let next = f.compose(chat, "See you").await;

        assert_eq!(next.subject.as_deref(), Some("See you"));
        let reply = SendRequest {
            reply_to: Some(stored.inserted[0]),
            ..request(chat, "Agreed")
        };
        let reply = f.compose_request(&reply).await;
        assert_eq!(reply.subject.as_deref(), Some("Agreed"));
    }
}

/// An encrypted answer quotes the encrypted message, to a message chosen or
/// to the last one of a thread; one in the clear never does.
#[tokio::test]
async fn only_an_encrypted_answer_quotes_an_encrypted_message() {
    let f = fixture().await;
    let mut mail = incoming("e1@pulse.example", ANNA, &[OWNER, BEN], 1_000);
    mail.encryption = Some(crate::model::Encryption::Signed);
    mail.quotable = true;
    let stored = f.store.ingest(&batch(&f.account, vec![mail], None)).await;
    let stored = stored.unwrap();
    let thread = stored.conversations[0];
    for reply_to in [None, Some(stored.inserted[0])] {
        for encrypted in [true, false] {
            let request = SendRequest {
                reply_to,
                encrypted,
                ..request(thread, "Agreed")
            };
            let message = f.compose_request(&request).await;
            let Composition::Reply { original, .. } = message.composition else {
                panic!("not a reply");
            };
            assert_eq!(original.is_some(), encrypted, "{reply_to:?}");
        }
    }
}

const WORK: &str = "me@work.example";

/// Like [`fixture`]; the user also has the address `WORK` and a signature.
async fn signed_fixture() -> Fixture {
    let mut f = fixture().await;
    f.account.aliases = vec![addr(WORK)];
    f.account.signature = Some("Me, Pulse".into());
    f.store.update_account(&f.account).await.unwrap();
    f
}

/// The answer goes out from where the message came to, unless the user
/// chooses; what the composer shows is what is used.
#[tokio::test]
async fn an_answer_goes_from_the_address_that_was_written_to() {
    let f = signed_fixture().await;
    let to_main = f.received("s1@pulse.example", &[OWNER], "Hi", 1_000).await;
    let message = f.compose(to_main, "Hi").await;
    assert_eq!(message.from.address.as_str(), OWNER);
    let chat = f.received("s2@pulse.example", &[WORK], "Hi", 2_000).await;
    assert_eq!(chat, to_main);
    let mut asked = request(chat, "Hi");
    for (chosen, expected) in [(None, WORK), (Some(OWNER), OWNER), (Some(WORK), WORK)] {
        asked.from = chosen.map(addr);
        assert_eq!(
            shown(&f.store, &asked).await.unwrap().from.as_str(),
            expected
        );
        let message = f.compose_request(&asked).await;
        assert_eq!(message.from.address.as_str(), expected);
        assert_eq!(message.from.name, f.account.display_name);
        let host = expected.split('@').next_back().unwrap();
        assert!(message.message_id.ends_with(host), "{}", message.message_id);
    }
}

/// The address the user saw was taken away meanwhile: the message does not
/// go out from another one, and the composer shows the one there is.
#[tokio::test]
async fn an_address_that_is_gone_is_not_replaced_in_silence() {
    let f = signed_fixture().await;
    let chat = f.received("g1@pulse.example", &[OWNER], "Hi", 1_000).await;
    let mut asked = request(chat, "Hi");
    asked.from = Some(addr("me@gone.example"));
    let shown = shown(&f.store, &asked).await.unwrap();
    assert_eq!(shown.from.as_str(), OWNER);
    let conversation = f.store.conversation(chat).await.unwrap();
    let blobs = InMemoryBlobStore::new();
    let now = Timestamp::from_millis(9_000);
    let sent = outgoing(
        &f.store,
        &blobs,
        &asked,
        &conversation,
        &f.account,
        now,
        Vec::new(),
    );
    let refused = sent.await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
}

/// A forward goes from where the forwarded message came to.
#[tokio::test]
async fn a_forward_goes_from_the_address_the_message_came_to() {
    let f = signed_fixture().await;
    let from_anna = f.received("f1@pulse.example", &[WORK], "Hi", 1_000).await;
    let original = f.store.message_ids(from_anna).await.unwrap()[0];
    let ben = mailbox(BEN, None);
    let at = Timestamp::from_millis(1);
    let to_ben = f
        .store
        .open_direct(f.account.id, &ben, at)
        .await
        .unwrap()
        .id;
    let mut forward = request(to_ben, "Look");
    forward.forward_of = Some(original);
    let message = f.compose_request(&forward).await;
    assert_eq!(message.from.address.as_str(), WORK);
    assert_eq!(message.signature, None, "a forward needs none");
}

/// A chat is not a pile of signatures: the first message has it.
#[tokio::test]
async fn only_the_first_message_in_a_chat_is_signed() {
    let f = signed_fixture().await;
    let chat = f.received("n1@pulse.example", &[OWNER], "Hi", 1_000).await;
    let asked = request(chat, "Hi");
    let offered = shown(&f.store, &asked).await.unwrap().signature;
    assert_eq!(offered.as_deref(), Some("Me, Pulse"));
    assert_eq!(f.compose(chat, "Hi").await.signature, offered);
    let unsigned = SendRequest {
        unsigned: true,
        ..asked.clone()
    };
    assert_eq!(f.compose_request(&unsigned).await.signature, None);
    let still = shown(&f.store, &unsigned).await.unwrap().signature;
    assert_eq!(still, offered, "it can be put back");

    f.scheduled("n2@pulse.example", &[ANNA], None).await;
    assert_eq!(f.compose(chat, "Hi").await.signature, None);
    assert_eq!(shown(&f.store, &asked).await.unwrap().signature, None);
}

#[tokio::test]
async fn a_note_to_self_is_not_signed() {
    let f = signed_fixture().await;
    let me = mailbox(OWNER, None);
    let at = Timestamp::from_millis(1);
    let notes = f.store.open_direct(f.account.id, &me, at).await.unwrap().id;
    assert_eq!(f.compose(notes, "Milk").await.signature, None);
}

/// Anna writes from two addresses: the answer goes where the letter came
/// from, or to the one the user chose.
#[tokio::test]
async fn an_answer_goes_to_the_address_that_wrote() {
    let f = fixture().await;
    let chat = f.received("j1@pulse.example", &[OWNER], "Hi", 1_000).await;
    let home = addr("anna@home.example");
    let mail = incoming("j2@home.example", home.as_str(), &[OWNER], 2_000);
    let stored = f.store.ingest(&batch(&f.account, vec![mail], None)).await;
    let from_home = stored.unwrap().inserted[0];
    let from_anna = f.store.message_ids(chat).await.unwrap()[0];
    f.store.join_addresses(&addr(ANNA), &home).await.unwrap();

    let goes_to = async |asked: &SendRequest| {
        let shown = shown(&f.store, asked).await.unwrap();
        let sent = f.compose_request(asked).await.to;
        assert_eq!(sent, shown.recipients.to);
        assert_eq!(shown.to.as_ref(), Some(&sent[0].address));
        sent[0].address.clone()
    };
    assert_eq!(goes_to(&request(chat, "Hi")).await, home, "the newest");
    let mut answer = request(chat, "Hi");
    answer.reply_to = Some(from_anna);
    assert_eq!(goes_to(&answer).await, addr(ANNA));
    answer.to = Some(home.clone());
    assert_eq!(goes_to(&answer).await, home);
    answer.reply_to = Some(from_home);
    answer.to = Some(addr(ANNA));
    assert_eq!(goes_to(&answer).await, addr(ANNA));
}

/// It must not reach another address than the user saw.
#[tokio::test]
async fn a_message_to_an_address_that_left_the_chat_is_refused() {
    let f = fixture().await;
    let chat = f.received("j1@pulse.example", &[OWNER], "Hi", 1_000).await;
    let group = [OWNER, BEN];
    let thread = f.received("j2@pulse.example", &group, "Hi", 1_000).await;
    for conversation in [chat, thread] {
        let mut asked = request(conversation, "Hi");
        asked.to = Some(addr("anna@home.example"));
        let chat = f.store.conversation(conversation).await.unwrap();
        let blobs = InMemoryBlobStore::new();
        let now = Timestamp::from_millis(9_000);
        let refused = outgoing(&f.store, &blobs, &asked, &chat, &f.account, now, Vec::new());
        let refused = refused.await;
        assert!(matches!(refused, Err(CoreError::Validation(_))));
    }
}
