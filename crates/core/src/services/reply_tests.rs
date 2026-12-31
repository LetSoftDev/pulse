//! Tests of [`Pulse::reply`](crate::facade::Pulse::reply), over the whole
//! core.

use crate::facade::Pulse;
use crate::model::{
    Category, Direction, Draft, Lock, Notice, NotificationContent, OutboxState, SendProblem,
    Settings,
};
use crate::ports::{AccountRepo, DraftRepo, MessageRepo, OutboxRepo, SettingsRepo};
use crate::testing::FakeCore;
use crate::testing::fixtures::{OWNER, addr, incoming};
use crate::views::ChatListQuery;
use crate::{ConversationId, EncryptionError, Timestamp};

const ANNA: &str = "anna@pulse.example";

/// A core with one unread message from Anna.
async fn asked() -> (FakeCore, ConversationId) {
    let fake = FakeCore::new().await;
    let chat = fake.seed_incoming("q@pulse.example", ANNA, "At noon?", 1_000);
    let chat = chat.await;
    (fake, chat)
}

fn failed(conversation: ConversationId, recipient: Option<&str>) -> Notice {
    Notice::SendProblem {
        conversation,
        problem: SendProblem::Failed,
        recipient: recipient.map(str::to_owned),
        text: None,
    }
}

async fn queued(fake: &FakeCore) -> usize {
    let jobs = fake.world.store.jobs_in_state(OutboxState::Queued).await;
    jobs.unwrap().len()
}

#[tokio::test]
async fn a_reply_goes_out_like_a_message_from_the_chat() {
    let (fake, chat) = asked().await;
    let mut account = fake.world.account.clone();
    account.signature = Some("Regards".into());
    fake.world.store.update_account(&account).await.unwrap();

    fake.core.reply(chat, "Yes".into()).await.unwrap();

    let sent = fake.world.store.messages_page(chat, None, 1).await.unwrap();
    assert_eq!(sent[0].direction, Direction::Outgoing);
    assert_eq!(sent[0].to[0].address, addr(ANNA));
    assert_eq!(sent[0].body_text, "Yes");
    let source = fake.core.message_source(sent[0].id).await.unwrap();
    let source = String::from_utf8(source).unwrap();
    assert!(source.contains("Signature: Regards"), "the first message");
    assert_eq!(queued(&fake).await, 1);
    assert_eq!(fake.core.chat(chat).await.unwrap().unread_count, 0);
    assert_eq!(fake.notifier.notices(), []);
}

/// The user wrote to the address the mail came to, not to the main one.
#[tokio::test]
async fn it_goes_from_the_address_that_was_written_to() {
    let fake = FakeCore::new().await;
    let mail = incoming("w@pulse.example", ANNA, &["me@work.example"], 1_000);
    fake.arrive(mail).await;
    let mut account = fake.world.account.clone();
    account.aliases = vec![addr("me@work.example")];
    // Files the mail anew: in the chat with Anna.
    fake.world.store.update_account(&account).await.unwrap();
    let chats = fake.core.chat_list(ChatListQuery::new(Category::Chat));
    let chat = chats.await.unwrap()[0].conversation_id;
    fake.core.reply(chat, "Yes".into()).await.unwrap();
    let sent = fake.world.store.messages_page(chat, None, 1).await.unwrap();
    assert_eq!(sent[0].from.address, addr("me@work.example"));
}

#[tokio::test]
async fn the_draft_of_the_chat_stays() {
    let (fake, chat) = asked().await;
    let draft = Draft {
        conversation_id: chat,
        account_id: fake.world.account.id,
        body_text: "A longer answer".into(),
        reply_to: None,
        bcc: Vec::new(),
        attachments: Vec::new(),
        from: None,
        to: None,
        unsigned: false,
        updated_at: Timestamp::from_millis(2_000),
    };
    fake.core.save_draft(draft.clone()).await.unwrap();
    fake.core.reply(chat, "Yes".into()).await.unwrap();
    assert_eq!(fake.world.store.draft(chat).await.unwrap(), Some(draft));
}

#[tokio::test]
async fn a_closed_lock_encrypts_the_reply() {
    let (fake, chat) = asked().await;
    let account = fake.world.account.id;
    fake.core.enable_encryption(account).await.unwrap();
    fake.world.knows_key(ANNA, false).await;
    fake.core.set_lock(chat, Lock::Closed).await.unwrap();
    fake.core.reply(chat, "Yes".into()).await.unwrap();
    let sent = fake.world.store.messages_page(chat, None, 1).await.unwrap();
    assert!(sent[0].encryption.is_some());
}

/// Never in the clear, and nobody looks at a window that could say so.
#[tokio::test]
async fn a_lock_that_cannot_encrypt_holds_it_back_and_says_so() {
    let (fake, chat) = asked().await;
    let account = fake.world.account.id;
    fake.core.enable_encryption(account).await.unwrap();
    fake.core.set_lock(chat, Lock::Closed).await.unwrap();
    let error = fake.core.reply(chat, "secret".into()).await.unwrap_err();
    assert!(EncryptionError::of(&error).is_some());
    assert_eq!(queued(&fake).await, 0);
    assert_eq!(fake.core.chat(chat).await.unwrap().unread_count, 1);
    assert_eq!(fake.notifier.notices(), [failed(chat, Some(ANNA))]);
}

#[tokio::test]
async fn the_notice_of_a_failure_says_no_more_than_the_user_allows() {
    let (fake, chat) = asked().await;
    let mut settings = Settings::default();
    settings.notifications.content = NotificationContent::Nothing;
    fake.world.store.save_settings(&settings).await.unwrap();
    fake.core.reply(chat, " ".into()).await.unwrap_err();
    // A chat that is gone; a thread, whose title is its subject.
    let gone = ConversationId::new();
    fake.core.reply(gone, "Yes".into()).await.unwrap_err();
    settings.notifications.content = NotificationContent::SenderOnly;
    fake.world.store.save_settings(&settings).await.unwrap();
    let mut mail = incoming("t@pulse.example", ANNA, &[OWNER, "bo@pulse.example"], 1_000);
    mail.subject = Some("Secret plan".into());
    let thread = fake.arrive(mail).await;
    fake.core.reply(thread, " ".into()).await.unwrap_err();
    assert_eq!(
        fake.notifier.notices(),
        [failed(chat, None), failed(gone, None), failed(thread, None)]
    );
}
