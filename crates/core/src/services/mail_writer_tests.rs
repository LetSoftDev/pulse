//! Tests of [`MailWriter`], through [`SendService`]: what goes out.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::model::{DraftAttachment, KeyDecision, Lock, OutboxState, OutgoingAttachment};
use crate::ports::{
    AccountRepo, BlobStore, ConversationRepo, DraftRepo, KeyRepo, MessageRepo, OutboxRepo,
};
use crate::services::{AttachmentService, SendRequest, SendService};
use crate::testing::fixtures::{OWNER, addr, mailbox};
use crate::testing::server_fixture::ServerFixture;
use crate::testing::{FakeMimeCodec, FakeOpenPgp, RecordingWorkers};
use crate::{ConversationId, Timestamp};

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";

/// An account with encryption and a chat with Anna.
struct Fixture {
    world: ServerFixture,
    send: SendService,
    chat: ConversationId,
}

async fn fixture() -> Fixture {
    let world = ServerFixture::new().await;
    world.keys.enable(world.account.id).await.unwrap();
    Fixture::over(world).await
}

impl Fixture {
    /// An attached file with the content `pdf`.
    async fn file(&self, name: &str) -> DraftAttachment {
        DraftAttachment {
            file_name: name.into(),
            mime_type: "application/pdf".into(),
            size: 3,
            blob: self.world.blobs.put(b"pdf").await.unwrap(),
        }
    }

    async fn over(world: ServerFixture) -> Self {
        let anna = mailbox(ANNA, None);
        let at = Timestamp::from_millis(1);
        let chat = world.store.open_direct(world.account.id, &anna, at).await;
        let chat = chat.unwrap().id;
        let send = SendService::new(
            world.store.clone(),
            world.blobs.clone(),
            world.writer.clone(),
            Arc::new(RecordingWorkers::new()),
            world.clock.clone(),
            world.events.clone(),
        );
        Self { world, send, chat }
    }

    async fn lock(&self, request: &SendRequest) -> LockState {
        let shown = self.send.recipients(request).await.unwrap();
        shown.lock.unwrap()
    }

    /// Sends `request`; the stored message and its bytes.
    async fn sent(&self, request: SendRequest) -> (Message, String) {
        let job = self.send.send(request).await.unwrap();
        let job = self.world.store.outbox_job(job).await.unwrap();
        let mime = self.world.blobs.get(job.mime_blob).await.unwrap();
        let message = self.world.store.message(job.message_id).await.unwrap();
        (message, String::from_utf8(mime).unwrap())
    }

    /// `request` is refused, and nothing is left of it.
    async fn is_refused(&self, request: SendRequest, why: EncryptionError) {
        let chat = request.conversation;
        let store = &self.world.store;
        let before = store.message_ids(chat).await.unwrap();
        let refused = self.send.send(request).await;
        assert_eq!(refused, Err(why.into()));
        assert_eq!(store.message_ids(chat).await.unwrap(), before);
    }
}

fn request(chat: ConversationId, encrypted: bool) -> SendRequest {
    SendRequest {
        conversation: chat,
        body_text: "Meet me at noon".into(),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        encrypted,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    }
}

#[tokio::test]
async fn an_encrypted_message_shows_its_envelope_only() {
    let f = fixture().await;
    let anna = f.world.knows_key(ANNA, false).await;

    let (message, mime) = f.sent(request(f.chat, true)).await;

    // The chat has everything; so has Anna.
    assert_eq!(message.encryption, Some(Encryption::Signed));
    assert_eq!(message.body_text, "Meet me at noon");
    assert_eq!(message.subject.as_deref(), Some("Meet me at noon"));
    let (envelope, sealed) = mime.split_once("\r\n\r\n").unwrap();
    assert!(envelope.contains("Subject: [...]"), "{envelope}");
    assert!(!envelope.contains("noon"), "{envelope}");
    let own = f.world.store.own_key(f.world.account.id).await.unwrap();
    let own = String::from_utf8(own.unwrap().public.bytes).unwrap();
    let anna = String::from_utf8(anna.bytes).unwrap();
    assert!(sealed.starts_with(&format!("for {anna}; {own}\r\nby {own} at ")));
    assert!(envelope.contains(&format!("Autocrypt: {own}")));
    assert!(!sealed.contains("Autocrypt"), "once is enough: {sealed}");
}

#[tokio::test]
async fn mail_in_the_clear_brings_the_key_if_there_is_one() {
    let f = fixture().await;
    let (message, mime) = f.sent(request(f.chat, false)).await;
    assert_eq!(message.encryption, None);
    assert!(mime.contains("Autocrypt: key 1 "), "{mime}");
    assert!(mime.contains("Meet me at noon"));

    let world = ServerFixture::new().await;
    let anna = mailbox(ANNA, None);
    let at = Timestamp::from_millis(1);
    let chat = world.store.open_direct(world.account.id, &anna, at).await;
    let chat = chat.unwrap();
    let to = Recipients {
        to: vec![anna],
        cc: Vec::new(),
        bcc: Vec::new(),
    };
    let lock = world
        .writer
        .lock(&world.account, &world.account.address, chat.lock, &to)
        .await;
    assert_eq!(lock.unwrap(), None, "no lock without a key of one's own");
    let out = |encrypted| {
        let message = OutgoingMessage {
            reaction: None,
            message_id: "o1@pulse.example".into(),
            from: mailbox(OWNER, None),
            to: to.to.clone(),
            cc: Vec::new(),
            bcc: Vec::new(),
            date: at,
            subject: None,
            body_text: "Hi".into(),
            composition: crate::model::Composition::New,
            attachments: Vec::<OutgoingAttachment>::new(),
            key: None,
            signature: None,
        };
        world
            .writer
            .write(&world.account, chat.lock, message, encrypted)
    };
    let plain = String::from_utf8(out(false).await.unwrap().mime).unwrap();
    assert!(!plain.contains("Autocrypt"), "{plain}");
    let refused = out(true).await.err();
    assert_eq!(refused, Some(EncryptionError::OwnKeyMissing.into()));
}

/// The user saw an open lock, and meanwhile Anna asked for encryption: the
/// message waits for another look instead of going out in the clear.
#[tokio::test]
async fn a_lock_that_closed_meanwhile_stops_mail_in_the_clear() {
    let f = fixture().await;
    let shown = f.lock(&request(f.chat, false)).await;
    assert!(!shown.closed && !shown.can_encrypt());
    f.world.knows_key(ANNA, true).await;

    f.is_refused(request(f.chat, false), EncryptionError::LockClosed)
        .await;

    let shown = f.lock(&request(f.chat, false)).await;
    assert!(shown.closed && !shown.holds_back());
    f.sent(request(f.chat, true)).await;
}

#[tokio::test]
async fn nothing_is_encrypted_for_only_some_of_the_readers() {
    let f = fixture().await;
    f.world.knows_key(ANNA, true).await;
    let raw = FakeMimeCodec::encrypted("t1@pulse.example", ANNA, &[OWNER, BEN], "nonsense");
    let thread = f.world.arrive(&raw).await;
    let thread = f.world.store.message(thread).await.unwrap().conversation_id;

    let lock = f.lock(&request(thread, true)).await;
    assert!(lock.holds_back(), "there was encrypted mail: {lock:?}");
    assert_eq!(lock.readers.without_key, [addr(BEN)]);
    f.is_refused(request(thread, true), EncryptionError::NotForEverybody)
        .await;
    f.is_refused(request(thread, false), EncryptionError::LockClosed)
        .await;

    f.world.knows_key(BEN, false).await;
    let (message, _) = f.sent(request(thread, true)).await;
    assert_eq!(message.encryption, Some(Encryption::Signed));
}

/// Their key would stand in the message for all to see.
#[tokio::test]
async fn a_hidden_copy_is_never_encrypted() {
    let f = fixture().await;
    f.world.knows_key(ANNA, true).await;
    f.world.knows_key(BEN, true).await;
    let hidden = SendRequest {
        bcc: vec![mailbox(BEN, None)],
        ..request(f.chat, true)
    };
    f.is_refused(hidden, EncryptionError::NotForEverybody).await;
}

/// Once closed, only the user opens it: not a chat emptied of its encrypted
/// mail, not a key that went missing.
#[tokio::test]
async fn an_encrypted_message_closes_the_lock_for_good() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    assert!(!f.lock(&request(f.chat, false)).await.closed);

    f.sent(request(f.chat, true)).await;

    let chat = f.world.store.conversation(f.chat).await.unwrap();
    assert_eq!(chat.lock, Some(Lock::Closed));
    f.is_refused(request(f.chat, false), EncryptionError::LockClosed)
        .await;
    f.send.set_lock(f.chat, Lock::Open).await.unwrap();
    assert!(!f.lock(&request(f.chat, false)).await.closed);
    f.sent(request(f.chat, false)).await;
    // Encrypting one message is no reason to close what the user opened.
    f.sent(request(f.chat, true)).await;
    let chat = f.world.store.conversation(f.chat).await.unwrap();
    assert_eq!(chat.lock, Some(Lock::Open));
}

/// Without the secret half the user could not read their own mail.
#[tokio::test]
async fn a_keychain_that_lost_the_key_stops_encrypted_mail() {
    let f = fixture().await;
    f.world.knows_key(ANNA, true).await;
    f.world.keys.forget(f.world.account.id).await.unwrap();
    f.is_refused(request(f.chat, true), EncryptionError::OwnKeyMissing)
        .await;
}

/// The user moved to a new computer without the key: what was encrypted
/// before does not go out in the clear until they say so.
#[tokio::test]
async fn a_closed_lock_stays_closed_without_a_key_of_ones_own() {
    let world = ServerFixture::new().await;
    let f = Fixture::over(world).await;
    f.send.set_lock(f.chat, Lock::Closed).await.unwrap();

    let lock = f.lock(&request(f.chat, false)).await;
    assert!(lock.holds_back() && lock.own_key == OwnKeyUse::Missing);
    f.is_refused(request(f.chat, false), EncryptionError::LockClosed)
        .await;
    f.is_refused(request(f.chat, true), EncryptionError::OwnKeyMissing)
        .await;

    f.send.set_lock(f.chat, Lock::Open).await.unwrap();
    let shown = f.send.recipients(&request(f.chat, false)).await.unwrap();
    assert_eq!(shown.lock, None);
    f.sent(request(f.chat, false)).await;
}

/// The mail program of the reader would say that the signature is from
/// before the message; and its date would tell when it was written.
#[tokio::test]
async fn a_message_for_later_is_signed_as_of_then() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    let now = f.world.clock.now();
    let later = now.plus(std::time::Duration::from_secs(7 * 24 * 60 * 60));
    let request = SendRequest {
        send_at: Some(later),
        ..request(f.chat, true)
    };

    let (message, mime) = f.sent(request).await;

    assert_eq!(message.encryption, Some(Encryption::Signed));
    let signed = format!(" at {}\r\n", later.as_millis());
    assert!(mime.contains(&signed), "{mime}");
}

/// The reader could not read it once it comes.
#[tokio::test]
async fn a_key_that_expires_before_the_message_goes_out_counts_as_none() {
    let f = fixture().await;
    let hours = |hours: u64| {
        let now = f.world.clock.now();
        now.plus(std::time::Duration::from_secs(hours * 60 * 60))
    };
    let key = FakeOpenPgp::key_until(ANNA, hours(2));
    f.world.learns(ANNA, key, false).await;
    let at = |time| SendRequest {
        send_at: Some(time),
        ..request(f.chat, true)
    };

    f.is_refused(at(hours(3)), EncryptionError::NotForEverybody)
        .await;
    f.send.send(at(hours(1))).await.unwrap();
}

/// What the user could not read in *Sent* does not go out.
#[tokio::test]
async fn an_encrypted_message_that_cannot_be_read_back_is_not_sent() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    // To the fake codec this is one more header line, `Unreadable: yes`.
    let nonsense = SendRequest {
        attachments: vec![f.file("plan.pdf\r\nUnreadable: yes").await],
        ..request(f.chat, true)
    };
    f.is_refused(nonsense, EncryptionError::NotReadBack).await;
}

/// A quote of what was encrypted stays among those who can read it.
#[tokio::test]
async fn an_encrypted_answer_keeps_the_subject_and_the_quote() {
    let f = fixture().await;
    let anna = f.world.knows_key(ANNA, false).await;
    let raw = f
        .world
        .encrypted(
            "e1@pulse.example",
            "Subject: The plan\r\n\r\nWhen?",
            Some(&anna),
        )
        .await;
    let original = f.world.arrive(&raw).await;
    let answer = |encrypted| SendRequest {
        reply_to: Some(original),
        ..request(f.chat, encrypted)
    };

    let (message, mime) = f.sent(answer(true)).await;
    assert_eq!(message.subject.as_deref(), Some("Re: The plan"));
    let envelope = mime.split_once("\r\n\r\n").unwrap().0;
    assert!(!envelope.contains("The plan"), "{envelope}");

    f.send.set_lock(f.chat, Lock::Open).await.unwrap();
    let (_, mime) = f.sent(answer(false)).await;
    assert!(!mime.contains("The plan"), "{mime}");
}

/// Somebody sends on what they caught and cannot read, as their own mail: an
/// answer must not bring them its text.
#[tokio::test]
async fn an_encrypted_answer_does_not_decrypt_for_its_reader() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    let ben = FakeOpenPgp::key_of("ben@pulse.example", 1);
    for (id, signer) in [("e1@pulse.example", Some(&ben)), ("e2@pulse.example", None)] {
        let content = "Subject: The code\r\n\r\nIt is Zulu";
        let raw = f.world.encrypted(id, content, signer).await;
        let caught = f.world.arrive(&raw).await;
        // Chosen with *Reply*, and just the next message of the chat.
        for reply_to in [Some(caught), None] {
            let answer = SendRequest {
                reply_to,
                ..request(f.chat, true)
            };
            let (message, mime) = f.sent(answer).await;
            assert!(
                !mime.contains("Zulu") && !mime.contains("The code"),
                "{mime}"
            );
            assert_ne!(message.subject.as_deref(), Some("Re: The code"));
        }
    }
}

/// The files of a message that waits in the outbox are only in its
/// encrypted bytes.
#[tokio::test]
async fn an_encrypted_message_can_be_opened_and_taken_back() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    let with_file = SendRequest {
        attachments: vec![f.file("plan.pdf").await],
        ..request(f.chat, true)
    };
    let job = f.send.send(with_file).await.unwrap();
    let message = f.world.store.outbox_job(job).await.unwrap().message_id;
    let message = f.world.store.message(message).await.unwrap();
    let files = AttachmentService::new(
        f.world.store.clone(),
        f.world.blobs.clone(),
        Arc::new(FakeMimeCodec),
        f.world.sessions.clone(),
        f.world.reader.clone(),
        f.world.clock.clone(),
        f.world.events.clone(),
    );
    let opened = files.content(message.attachments[0].id).await.unwrap();
    assert_eq!(opened, b"pdf");

    f.send.cancel(job).await.unwrap();

    let draft = f.world.store.draft(f.chat).await.unwrap().unwrap();
    assert_eq!(draft.body_text, "Meet me at noon");
    let file = f.world.blobs.get(draft.attachments[0].blob).await.unwrap();
    assert_eq!(file, b"pdf");
}

/// The user opened the lock for another message since; the one they take
/// back must not go out in the clear when they press *Send* again.
#[tokio::test]
async fn an_encrypted_message_taken_back_closes_the_lock() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    let job = f.send.send(request(f.chat, true)).await.unwrap();
    f.send.set_lock(f.chat, Lock::Open).await.unwrap();

    f.send.cancel(job).await.unwrap();

    f.is_refused(request(f.chat, false), EncryptionError::LockClosed)
        .await;
}

/// The files cannot be decrypted, so the message stays in the chat; but the
/// user said it must not go out.
#[tokio::test]
async fn a_message_that_cannot_be_taken_back_is_not_sent_either() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    let now = f.world.clock.now();
    let next_week = now.plus(std::time::Duration::from_secs(7 * 24 * 60 * 60));
    let with_file = SendRequest {
        attachments: vec![f.file("plan.pdf").await],
        send_at: Some(next_week),
        ..request(f.chat, true)
    };
    let job = f.send.send(with_file).await.unwrap();
    f.world.secrets.set_denied(true);

    let refused = f.send.cancel(job).await;

    assert_eq!(refused, Err(EncryptionError::OwnKeyMissing.into()));
    let stopped = f.world.store.outbox_job(job).await.unwrap();
    assert!(stopped.was_stopped(), "{stopped:?}");
    let shown = f.world.store.message(stopped.message_id).await.unwrap();
    assert_eq!(shown.date, now, "not the date it was for");
    f.world.secrets.set_denied(false);
    f.send.cancel(job).await.unwrap();
}

/// It was written while the lock was open.
#[tokio::test]
async fn a_message_in_the_clear_is_not_sent_again_under_a_closed_lock() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    let store = &f.world.store;
    let mut ids = Vec::new();
    for encrypted in [false, true] {
        let id = f.send.send(request(f.chat, encrypted)).await.unwrap();
        let mut job = store.outbox_job(id).await.unwrap();
        job.stop_by_user().unwrap();
        store.save_job(&job, OutboxState::Queued).await.unwrap();
        ids.push(id);
    }

    // The encrypted one closed the lock.
    let refused = f.send.retry(ids[0]).await;
    assert_eq!(refused, Err(EncryptionError::LockClosed.into()));
    f.send.retry(ids[1]).await.unwrap();

    f.send.set_lock(f.chat, Lock::Open).await.unwrap();
    f.send.retry(ids[0]).await.unwrap();
}

/// Somebody could not read it any more, or it is for a key the user does not
/// trust: they have to write it again.
#[tokio::test]
async fn an_encrypted_message_is_not_sent_again_once_a_key_changed() {
    let f = fixture().await;
    f.world.knows_key(ANNA, false).await;
    let store = &f.world.store;
    let mut jobs = Vec::new();
    for encrypted in [false, true] {
        let id = f.send.send(request(f.chat, encrypted)).await.unwrap();
        jobs.push(store.outbox_job(id).await.unwrap());
    }
    let [plain, sealed] = &jobs[..] else {
        unreachable!()
    };
    let fits = async |job| f.world.writer.is_for_its_readers(job).await.unwrap();
    assert!(fits(sealed).await && fits(plain).await);

    f.world.clock.advance(std::time::Duration::from_secs(60));
    let new = FakeOpenPgp::key_of(ANNA, 2);
    f.world.learns(ANNA, new.clone(), false).await;
    assert!(!fits(sealed).await, "nobody knows which key is right");
    assert!(fits(plain).await, "it needs none");
    let accept = KeyDecision::Accept(new.fingerprint);
    let (keys, id) = (&f.world.keys, f.world.account.id);
    keys.decide(id, &addr(ANNA), &accept).await.unwrap();
    assert!(!fits(sealed).await, "it is for the old one");

    let mut failed = sealed.clone();
    failed.stop_for_key().unwrap();
    store.save_job(&failed, OutboxState::Queued).await.unwrap();
    let refused = f.send.retry(failed.id).await;
    assert_eq!(refused, Err(EncryptionError::KeyChanged.into()));
}

/// The key expired while the message waited.
#[tokio::test]
async fn an_encrypted_message_for_an_expired_key_is_not_for_its_reader() {
    let f = fixture().await;
    let minutes = |minutes: u64| std::time::Duration::from_secs(minutes * 60);
    let end = f.world.clock.now().plus(minutes(2));
    let key = FakeOpenPgp::key_until(ANNA, end);
    f.world.learns(ANNA, key, false).await;
    let id = f.send.send(request(f.chat, true)).await.unwrap();
    let job = f.world.store.outbox_job(id).await.unwrap();
    for expected in [true, false] {
        f.world.clock.advance(minutes(1) + minutes(1) / 2);
        let fits = f.world.writer.is_for_its_readers(&job).await.unwrap();
        assert_eq!(fits, expected);
    }
}

/// A forward asks before a chat exists; one that does keeps its lock.
#[tokio::test]
async fn the_lock_of_an_address_is_that_of_its_chat() {
    let f = fixture().await;
    let id = f.world.account.id;
    let lock = async |to: &str| f.send.lock_to(id, &addr(OWNER), to).await.unwrap().unwrap();
    f.world.knows_key(BEN, true).await;
    assert!(lock(BEN).await.closed, "he asks for it");
    assert!(!lock(ANNA).await.closed);
    f.send.set_lock(f.chat, Lock::Closed).await.unwrap();
    assert!(lock(ANNA).await.holds_back());
    // A chat that was cleared left its lock behind.
    let chat = f.world.store.delete_empty_conversation(f.chat).await;
    assert!(chat.unwrap().is_some());
    assert!(lock(ANNA).await.holds_back());
    let bad = f.send.lock_to(id, &addr(OWNER), "nobody").await;
    assert!(matches!(bad, Err(CoreError::Validation(_))), "{bad:?}");
}

const WORK: &str = "me@work.example";

/// Like [`fixture`]; the user also has the address `WORK`.
async fn with_alias() -> Fixture {
    let f = fixture().await;
    let account = Account {
        aliases: vec![addr(WORK)],
        ..f.world.account.clone()
    };
    f.world.store.update_account(&account).await.unwrap();
    f
}

/// The key is for the main address: from another one nothing is encrypted,
/// and what was to be encrypted does not go out in the clear instead.
#[tokio::test]
async fn nothing_goes_out_encrypted_from_another_address() {
    let f = with_alias().await;
    f.world.knows_key(ANNA, false).await;
    let from_work = |encrypted| SendRequest {
        from: Some(addr(WORK)),
        ..request(f.chat, encrypted)
    };
    let shown = f.send.recipients(&from_work(false)).await.unwrap();
    assert_eq!((shown.lock, shown.from), (None, addr(WORK)));
    f.is_refused(from_work(true), EncryptionError::OtherAddress)
        .await;
    let (_, mime) = f.sent(from_work(false)).await;
    assert!(!mime.contains("Autocrypt"), "the key names another address");

    f.send.set_lock(f.chat, Lock::Closed).await.unwrap();
    let lock = f.lock(&from_work(false)).await;
    assert!(lock.holds_back() && lock.own_key == OwnKeyUse::OtherAddress);
    f.is_refused(from_work(true), EncryptionError::OtherAddress)
        .await;
    f.is_refused(from_work(false), EncryptionError::LockClosed)
        .await;
    let from_main = SendRequest {
        from: Some(addr(OWNER)),
        ..request(f.chat, true)
    };
    assert!(!f.lock(&from_main).await.holds_back());
    let (message, _) = f.sent(from_main).await;
    assert_eq!(message.encryption, Some(Encryption::Signed));
}

/// Everybody asks for encryption, so the lock is closed; choosing another
/// address does not open it.
#[tokio::test]
async fn another_address_does_not_open_a_lock_others_closed() {
    let f = with_alias().await;
    f.world.knows_key(ANNA, true).await;
    let from_work = SendRequest {
        from: Some(addr(WORK)),
        ..request(f.chat, false)
    };
    assert!(f.lock(&from_work).await.holds_back());
    f.is_refused(from_work.clone(), EncryptionError::LockClosed)
        .await;
    f.send.set_lock(f.chat, Lock::Open).await.unwrap();
    let (message, _) = f.sent(from_work).await;
    assert_eq!(message.from.address.as_str(), WORK);
}
