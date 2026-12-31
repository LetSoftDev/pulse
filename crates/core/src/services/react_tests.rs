//! Tests of [`Pulse::react`](crate::facade::Pulse::react), over the whole
//! core.

use crate::events::CoreEvent;
use crate::facade::Pulse;
use crate::model::{Direction, Encryption, Lock, MessageStatus, OutboxState, Reaction};
use crate::ports::{AccountRepo, DraftRepo, MessageRepo, OutboxRepo};
use crate::testing::FakeCore;
use crate::testing::fixtures::{OWNER, addr, incoming, mailbox, reaction};
use crate::views::{MessageView, ReactionView};
use crate::{ConversationId, CoreError, CoreResult, EncryptionError, MessageId, OutboxJobId};

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";

/// A core with one message from Anna.
async fn asked() -> (FakeCore, ConversationId, MessageId) {
    let fake = FakeCore::new().await;
    let chat = fake.seed_incoming("q@pulse.example", ANNA, "At noon?", 1_000);
    let chat = chat.await;
    let message = only(&fake, chat).await.message.id;
    (fake, chat, message)
}

/// The one message the chat shows.
async fn only(fake: &FakeCore, chat: ConversationId) -> MessageView {
    let mut page = fake.core.conversation_page(chat, None, 10).await.unwrap();
    assert_eq!(page.len(), 1);
    page.remove(0)
}

async fn react(fake: &FakeCore, message: MessageId, emoji: &str) -> CoreResult<OutboxJobId> {
    fake.core.react(message, emoji.into()).await
}

fn is_refused<T: std::fmt::Debug>(outcome: CoreResult<T>) -> bool {
    matches!(outcome, Err(CoreError::Validation(_)))
}

fn emoji(reactions: &[ReactionView]) -> Vec<&str> {
    reactions.iter().map(|put| put.emoji.as_str()).collect()
}

async fn queued(fake: &FakeCore) -> usize {
    let jobs = fake.world.store.jobs_in_state(OutboxState::Queued).await;
    jobs.unwrap().len()
}

#[tokio::test]
async fn a_reaction_goes_out_and_shows_on_its_message() {
    let (fake, chat, message) = asked().await;
    let mut account = fake.world.account.clone();
    account.signature = Some("Regards".into());
    fake.world.store.update_account(&account).await.unwrap();
    assert!(only(&fake, chat).await.can_react);

    let job = react(&fake, message, "👍").await.unwrap();

    let view = only(&fake, chat).await;
    assert_eq!(emoji(&view.reactions), ["👍"]);
    let put = &view.reactions[0];
    assert!(put.own);
    assert_eq!(put.outbox.as_ref().unwrap().id, job);
    let mail = fake.world.store.message(put.message).await.unwrap();
    assert_eq!(mail.direction, Direction::Outgoing);
    assert_eq!(mail.status, MessageStatus::Sending);
    assert_eq!(mail.to[0].address, addr(ANNA));
    assert_eq!(mail.in_reply_to.as_deref(), Some("q@pulse.example"));
    assert_eq!(mail.reaction, Reaction::parse("👍"));
    let source = fake.core.message_source(mail.id).await.unwrap();
    let source = String::from_utf8(source).unwrap();
    assert!(!source.contains("Signature"), "{source}");
    assert_eq!(fake.world.store.draft(chat).await.unwrap(), None);

    // The first message in the chat still gets the signature.
    fake.core.reply(chat, "Yes".into()).await.unwrap();
    let page = fake.core.conversation_page(chat, None, 1).await.unwrap();
    let source = fake.core.message_source(page[0].message.id).await.unwrap();
    assert!(String::from_utf8(source).unwrap().contains("Regards"));
}

#[tokio::test]
async fn everybody_in_a_thread_gets_it() {
    let fake = FakeCore::new().await;
    let mut mail = incoming("t@pulse.example", ANNA, &[OWNER, BEN], 1_000);
    mail.cc = vec![mailbox("cleo@pulse.example", None)];
    let thread = fake.arrive(mail).await;
    let message = only(&fake, thread).await.message.id;
    react(&fake, message, "🎉").await.unwrap();
    let put = only(&fake, thread).await.reactions.remove(0);
    let mail = fake.world.store.message(put.message).await.unwrap();
    assert_eq!(mail.to[0].address, addr(ANNA));
    let cc: Vec<_> = mail.cc.iter().map(|m| m.address.as_str()).collect();
    assert_eq!(cc, [BEN, "cleo@pulse.example"]);
}

#[tokio::test]
async fn it_can_be_taken_off_before_it_goes() {
    let (fake, chat, message) = asked().await;
    let mut events = fake.world.events.subscribe();
    let job = react(&fake, message, "👍").await.unwrap();
    fake.core.cancel_outbox(job).await.unwrap();
    let view = only(&fake, chat).await;
    assert_eq!(view.reactions, []);
    assert_eq!(fake.world.store.draft(chat).await.unwrap(), None);
    assert_eq!(fake.world.blobs.count(), 0, "the mail is gone too");
    let changed = CoreEvent::MessagesChanged { conversation: chat };
    let published = std::iter::from_fn(|| events.try_recv());
    assert_eq!(published.filter(|event| *event == changed).count(), 2);
    // It may be put again.
    react(&fake, message, "👍").await.unwrap();
}

#[tokio::test]
async fn only_one_emoji_and_only_once() {
    let (fake, chat, message) = asked().await;
    for text in ["", "ok", "👍 🎉", "👍 ok"] {
        assert!(is_refused(react(&fake, message, text).await), "{text}");
    }
    react(&fake, message, "👍").await.unwrap();
    assert!(is_refused(react(&fake, message, "👍").await));
    let put = only(&fake, chat).await.reactions.remove(0);
    assert!(is_refused(react(&fake, put.message, "👍").await));
    for emoji in ('\u{1F600}'..'\u{1F614}').map(String::from) {
        let sent = reaction(&emoji, OWNER, &[ANNA], "q@pulse.example", &emoji, 2_000);
        fake.arrive(sent).await;
    }
    assert!(is_refused(react(&fake, message, "🎉").await), "too many");
    assert_eq!(queued(&fake).await, 1);
}

/// A second thought takes the place of the first, unless somebody may have
/// that one.
#[tokio::test]
async fn another_emoji_replaces_one_that_did_not_go_out() {
    let (fake, chat, message) = asked().await;
    react(&fake, message, "👍").await.unwrap();
    react(&fake, message, "🎉").await.unwrap();
    assert_eq!(emoji(&only(&fake, chat).await.reactions), ["🎉"]);
    assert_eq!(queued(&fake).await, 1);

    let sent = reaction("s@x", OWNER, &[ANNA], "q@pulse.example", "❤️", 2_000);
    fake.arrive(sent).await;
    react(&fake, message, "👀").await.unwrap();
    let mut put = emoji(&only(&fake, chat).await.reactions).join(" ");
    assert!(
        put.contains("❤️") && put.contains("👀") && !put.contains("🎉"),
        "{put}"
    );

    // A refused one replaces nothing.
    assert!(is_refused(react(&fake, message, "ok").await));
    put = emoji(&only(&fake, chat).await.reactions).join(" ");
    assert!(put.contains("👀"), "{put}");
}

#[tokio::test]
async fn a_newsletter_takes_none() {
    let fake = FakeCore::new().await;
    let chat = fake.seed_newsletter("n@shop.example", "https://shop.example/u", true);
    let view = only(&fake, chat.await).await;
    assert!(!view.can_react);
    assert!(is_refused(react(&fake, view.message.id, "👍").await));
    assert_eq!(queued(&fake).await, 0);
}

#[tokio::test]
async fn a_closed_lock_encrypts_it_or_holds_it_back() {
    let (fake, chat, message) = asked().await;
    let account = fake.world.account.id;
    fake.core.enable_encryption(account).await.unwrap();
    fake.core.set_lock(chat, Lock::Closed).await.unwrap();
    let error = react(&fake, message, "👍").await.unwrap_err();
    assert!(EncryptionError::of(&error).is_some());
    assert_eq!(queued(&fake).await, 0);

    fake.world.knows_key(ANNA, false).await;
    react(&fake, message, "👍").await.unwrap();
    let put = only(&fake, chat).await.reactions.remove(0);
    let mail = fake.world.store.message(put.message).await.unwrap();
    assert!(mail.encryption.is_some());
    assert_eq!(mail.reaction, Reaction::parse("👍"));
    let source = fake.core.message_source(mail.id).await.unwrap();
    let source = String::from_utf8(source).unwrap();
    let envelope = source.split("\r\n\r\n").next().unwrap();
    assert!(!envelope.contains("👍"), "{envelope}");
}

/// The keychain takes its time for the first one.
#[tokio::test]
async fn two_clicks_at_once_send_one() {
    let (fake, chat, message) = asked().await;
    let account = fake.world.account.id;
    fake.core.enable_encryption(account).await.unwrap();
    fake.core.set_lock(chat, Lock::Closed).await.unwrap();
    fake.world.knows_key(ANNA, false).await;
    fake.world.secrets.hold_reads(true);
    let release = async {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        assert_eq!(queued(&fake).await, 0, "both wait");
        fake.world.secrets.hold_reads(false);
    };
    let (first, second, ()) = tokio::join!(
        react(&fake, message, "👍"),
        react(&fake, message, "👍"),
        release
    );
    assert_ne!(first.is_ok(), second.is_ok());
    assert_eq!(queued(&fake).await, 1);
}

/// Also with the lock opened: in the clear it would not show on the message.
#[tokio::test]
async fn one_on_an_encrypted_message_is_encrypted() {
    let fake = FakeCore::new().await;
    let account = fake.world.account.id;
    fake.core.enable_encryption(account).await.unwrap();
    let mut mail = incoming("s@pulse.example", ANNA, &[OWNER], 1_000);
    mail.encryption = Some(Encryption::Signed);
    let chat = fake.arrive(mail).await;
    let message = only(&fake, chat).await.message.id;
    fake.core.set_lock(chat, Lock::Open).await.unwrap();
    let error = react(&fake, message, "👍").await.unwrap_err();
    assert!(EncryptionError::of(&error).is_some());
    fake.world.knows_key(ANNA, false).await;
    let job = react(&fake, message, "👍").await.unwrap();
    assert_eq!(emoji(&only(&fake, chat).await.reactions), ["👍"]);
    // Nothing has to be decrypted to take it off.
    fake.core.cancel_outbox(job).await.unwrap();
    assert_eq!(only(&fake, chat).await.reactions, []);
}

/// What others put is counted by person, and tells that it was not seen.
#[tokio::test]
async fn reactions_of_others_come_with_the_message() {
    let (fake, chat, _) = asked().await;
    let first = "r1@pulse.example";
    fake.seed_reaction(first, ANNA, "q@pulse.example", "👍", 2_000)
        .await;
    let view = only(&fake, chat).await;
    assert_eq!(emoji(&view.reactions), ["👍"]);
    assert!(!view.reactions[0].own);
    assert_eq!(view.unseen_reactions, [view.reactions[0].message]);
    fake.core.mark_read(chat).await.unwrap();
    assert_eq!(only(&fake, chat).await.unseen_reactions, []);
}
