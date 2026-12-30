//! End-to-end encryption over `FakeCore`: the settings, *Decrypt* and
//! forwarding (ADR 0025).

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Category, Lock};
use pulse_core::ports::MessageRepo;
use pulse_core::testing::fixtures::OWNER;
use pulse_core::testing::{FakeCore, FakeMimeCodec};
use pulse_core::views::ChatListQuery;
use pulse_core::{ConversationId, MessageId};

use super::forward::{self, Forward};
use super::harness::Harness;
use super::state::Pane;
use super::{chats, encryption};
use crate::i18n::EN;

const TEXT: &str = "The door code is 0000";

/// The app with an encrypted message from Anna that came while the keychain
/// refused the key.
async fn locked_chat(fake: &FakeCore) -> (Harness, ConversationId, MessageId) {
    let world = &fake.world;
    ok(fake.core.enable_encryption(world.account.id).await);
    let content = format!("Subject: The door\r\n\r\n{TEXT}");
    let raw = world.encrypted("e1@pulse.example", &content, None).await;
    world.secrets.set_denied(true);
    let message = world.arrive(&raw).await;
    world.secrets.set_denied(false);
    let chat = ok(world.store.message(message).await).conversation_id;
    let app = Harness::running(fake, true);
    (app, chat, message)
}

fn ok<T>(result: pulse_core::CoreResult<T>) -> T {
    result.unwrap_or_else(|error| panic!("{error:?}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_encryption_on_asks_and_then_shows_the_key() {
    let fake = FakeCore::new().await;
    let id = fake.world.account.id;
    let mut app = Harness::running(&fake, true);
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until("the group", |html| html.contains(EN.encryption_off))
        .await;

    app.act(|state| encryption::ask(state, id, "me@pulse.example".into(), false));

    let question = (EN.encryption_question_text)("me@pulse.example");
    app.until("the question", |html| html.contains(&question))
        .await;
    let accounts = ok(fake.core.accounts().await);
    assert_eq!(accounts[0].encryption_key, None, "nothing before the yes");

    let core = fake.core.clone();
    app.act(|state| encryption::make(core, state, &EN));

    let html = app
        .until("the key", |html| {
            html.contains(EN.encryption_on) && !html.contains(&question)
        })
        .await;
    assert!(html.contains(EN.encryption_save_copy), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_the_keychain_refuses_is_said() {
    let fake = FakeCore::new().await;
    let id = fake.world.account.id;
    let mut app = Harness::running(&fake, true);
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
        encryption::ask(state, id, "me@pulse.example".into(), false);
    });
    fake.world.secrets.set_denied(true);
    let core = fake.core.clone();
    app.act(|state| encryption::make(core, state, &EN));
    app.until_state("the reason", |state| {
        state.notice.peek().is_some() && state.making_key.peek().is_none()
    })
    .await;
    assert_eq!(ok(fake.core.accounts().await)[0].encryption_key, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_message_is_decrypted_in_place() {
    let fake = FakeCore::new().await;
    let (mut app, chat, message) = locked_chat(&fake).await;
    app.until("the list", |html| html.contains(EN.encrypted_message))
        .await;
    app.act(|state| chats::open(state, chat));
    app.until("the locked message", |html| {
        html.contains(EN.locked_no_key) && html.contains(EN.decrypt)
    })
    .await;

    let core = fake.core.clone();
    app.act(|state| encryption::decrypt(core, state, (chat, message), &EN));

    let html = app.until("the text", |html| html.contains(TEXT)).await;
    assert!(html.contains(EN.encrypted_unsigned), "{html}");
    assert!(!html.contains(EN.locked_no_key), "{html}");
    // The answer would be encrypted too, but Pulse has no key of Anna's.
    let reason = (EN.lock_no_key)("anna@pulse.example", 0);
    assert!(html.contains(&reason), "{html}");
    ok(fake.core.set_lock(chat, Lock::Open).await);
    let html = app
        .until("the warning", |html| html.contains(EN.reply_not_encrypted))
        .await;
    assert!(!html.contains(&reason), "{html}");
}

/// Anybody can write in the clear in Anna's name; the closed lock must not
/// vouch for that.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_in_the_clear_says_so_while_the_lock_is_closed() {
    let fake = FakeCore::new().await;
    let (mut app, chat, _) = locked_chat(&fake).await;
    let forged = FakeMimeCodec::mail("m1@pulse.example", "anna@pulse.example", &[OWNER], 2000);
    fake.world.arrive(&forged).await;
    app.act(|state| chats::open(state, chat));
    let line = r#"class="subject""#;
    let html = app
        .until("the mark", |html| html.contains(EN.not_encrypted))
        .await;
    assert!(!html.contains(line), "nor does its subject count: {html}");
    ok(fake.core.set_lock(chat, Lock::Open).await);
    app.until("no mark", |html| {
        html.contains("Body of m1") && !html.contains(EN.not_encrypted) && html.contains(line)
    })
    .await;
}

/// The lock is closed too if nobody touched it and Anna asks for encryption.
#[tokio::test(flavor = "multi_thread")]
async fn a_lock_that_closed_by_itself_counts_as_well() {
    let fake = FakeCore::new().await;
    let world = &fake.world;
    ok(fake.core.enable_encryption(world.account.id).await);
    world.knows_key("anna@pulse.example", true).await;
    let mail = FakeMimeCodec::mail("m1@pulse.example", "anna@pulse.example", &[OWNER], 2000);
    let message = world.arrive(&mail).await;
    let chat = ok(world.store.message(message).await).conversation_id;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the mark", |html| html.contains(EN.not_encrypted))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_stays_locked_says_why() {
    let fake = FakeCore::new().await;
    let (mut app, chat, message) = locked_chat(&fake).await;
    app.act(|state| chats::open(state, chat));
    app.until("the locked message", |html| html.contains(EN.locked_no_key))
        .await;
    fake.world.secrets.set_denied(true);
    let core = fake.core.clone();
    app.act(|state| encryption::decrypt(core, state, (chat, message), &EN));
    app.until_state("the reason", |state| {
        state.notice.peek().is_some() && state.decrypting.peek().is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_message_is_forwarded_only_with_consent() {
    let fake = FakeCore::new().await;
    let (mut app, chat, message) = locked_chat(&fake).await;
    ok(fake.core.decrypt_message(message).await);
    app.act(|state| chats::open(state, chat));
    app.until("the text", |html| html.contains(TEXT)).await;
    let page = ok(fake.core.conversation_page(chat, None, 1).await);
    let shown = app.act(|state| {
        forward::open(state, &page, message, &fake.world.account, &EN);
        match &*state.pane.peek() {
            Pane::Forward(forward) => (**forward).clone(),
            _ => panic!("the forward pane is not open"),
        }
    });
    let html = app
        .until("the pane", |html| html.contains(EN.forward_title))
        .await;
    assert!(
        !html.contains(EN.forward_reveal),
        "nobody to agree about yet"
    );
    let shown = Forward {
        to: "boris@pulse.example".into(),
        opening: shown.opening + 1,
        ..shown
    };
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Forward(Box::new(shown.clone())));
    });
    let html = app
        .until("the pane", |html| html.contains(EN.forward_reveal))
        .await;
    assert!(html.contains(EN.forward_reveal_note), "{html}");
    let send = html.rsplit("<button").next().unwrap_or_default();
    assert!(send.contains(EN.forward_send) && send.contains("disabled"));

    // The core refuses what the pane's button would not have sent.
    let to_boris = |reveals| Forward {
        reveals,
        ..shown.clone()
    };
    let core = fake.core.clone();
    app.act(|state| forward::send(core, state, to_boris(false), &EN));
    app.until_state("the refusal", |state| state.notice.peek().is_some())
        .await;
    assert_eq!(sent(&fake).await, 0);

    let core = fake.core.clone();
    app.act(|state| forward::send(core, state, to_boris(true), &EN));
    app.until_core("the forward", || async { sent(&fake).await == 1 })
        .await;
}

/// How many chats hold the text besides Anna's.
async fn sent(fake: &FakeCore) -> usize {
    let query = ChatListQuery::new(Category::Chat);
    let list = ok(fake.core.chat_list(query).await);
    let boris = list.iter().filter(|chat| {
        let peer = chat.peer.as_ref().map(ToString::to_string);
        peer.as_deref() == Some("boris@pulse.example") && chat.preview.is_some()
    });
    boris.count()
}
