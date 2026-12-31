//! The lock beside the composer over `FakeCore` (ADR 0027).

use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Encryption, Lock};
use pulse_core::ports::{ConversationRepo, MessageRepo};
use pulse_core::testing::FakeCore;
use pulse_core::{ConversationId, CoreResult};

use super::composer::{self, Change};
use super::forward::{self, Forward};
use super::harness::Harness;
use super::lock::ShownLock;
use super::state::Pane;
use super::tests::open_with_composer;
use super::{chats, lock, menu_commands, send_later};
use crate::i18n::EN;
use crate::view::composer::Addressed;

const ANNA: &str = "anna@pulse.example";
const BORIS: &str = "boris@pulse.example";

fn ok<T>(result: CoreResult<T>) -> T {
    result.unwrap_or_else(|error| panic!("{error:?}"))
}

/// The app with Anna's chat open, encryption on, and `text` written.
async fn writing(fake: &FakeCore, text: &str) -> (Harness, ConversationId) {
    ok(fake.core.enable_encryption(fake.world.account.id).await);
    let chat = fake.seed_incoming("m1@pulse.example", ANNA, "Hello", 1_000);
    let chat = chat.await;
    let mut app = Harness::running(fake, true);
    open_with_composer(&mut app, chat).await;
    app.act(|state| composer::apply(state, chat, Change::Text(text.into())));
    (app, chat)
}

/// The lock button of `html`, up to the end of its tag.
fn lock_button(html: &str) -> Option<&str> {
    let at = html.find(&format!(r#"aria-label="{}""#, EN.lock_label))?;
    html[at..].split('>').next()
}

fn is_closed(html: &str) -> bool {
    lock_button(html).is_some_and(|button| button.contains(r#"aria-pressed="true""#))
}

/// Whether the *Send* button can be pressed.
fn can_send(html: &str) -> bool {
    let button = html
        .split("<button")
        .find(|button| button.contains(&format!(r#"aria-label="{}""#, EN.send)));
    button.is_some_and(|button| {
        let tag = button.split('>').next().unwrap_or_default();
        !tag.contains("disabled")
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn there_is_no_lock_without_a_key() {
    let fake = FakeCore::new().await;
    let (mut app, _) = writing(&fake, "Hi").await;
    let html = app.until("ready", can_send).await;
    assert_eq!(lock_button(&html), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_click_closes_the_lock_and_a_question_opens_it() {
    let fake = FakeCore::new().await;
    fake.world.knows_key(ANNA, false).await;
    let (mut app, chat) = writing(&fake, "At noon").await;
    let html = app.until("the lock", |html| lock_button(html).is_some());
    assert!(!is_closed(&html.await));

    let core = fake.core.clone();
    app.act(|state| lock::toggle(core, state, chat, &EN));
    let html = app.until("the closed lock", is_closed).await;
    assert!(html.contains(EN.encrypted_placeholder), "{html}");
    assert!(!html.contains(EN.lock_question));

    let core = fake.core.clone();
    app.act(|state| lock::toggle(core, state, chat, &EN));
    let question = |html: &str| html.contains(EN.lock_question);
    let html = app.until("the question", question).await;
    assert!(is_closed(&html), "nothing before the yes");
    assert!(app.act(menu_commands::asks_something));

    let core = fake.core.clone();
    app.act(|state| lock::open(core, state, &EN));
    app.until("the open lock", |html| {
        !question(html) && lock_button(html).is_some() && !is_closed(html)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_written_under_a_closed_lock_goes_out_encrypted() {
    let fake = FakeCore::new().await;
    fake.world.knows_key(ANNA, false).await;
    let (mut app, chat) = writing(&fake, "At noon").await;
    ok(fake.core.set_lock(chat, Lock::Closed).await);
    app.until("the closed lock", |html| is_closed(html) && can_send(html))
        .await;
    let env = app.env();
    app.act(|state| spawn(composer::send(env, chat, None, state, &EN)));
    app.until("the bubble", |html| {
        html.contains("At noon") && html.contains(EN.encrypted_signed_by_you)
    })
    .await;
}

/// *Send later* goes out as the lock says, too.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_sent_later_is_encrypted_under_a_closed_lock() {
    let fake = FakeCore::new().await;
    fake.world.knows_key(ANNA, false).await;
    let (mut app, chat) = writing(&fake, "At noon").await;
    ok(fake.core.set_lock(chat, Lock::Closed).await);
    app.until("the closed lock", |html| is_closed(html) && can_send(html))
        .await;
    let env = app.env();
    let at = env.clock.now().plus(Duration::from_secs(3_600));
    app.act(|state| {
        send_later::ask(state, chat);
        send_later::choose(&env, state, at, &EN);
    });
    app.until("the bubble", |html| {
        html.contains("Goes out") && html.contains(EN.encrypted_signed_by_you)
    })
    .await;
}

/// Until the lock is known the user cannot see how a message goes out, and
/// what is known of another chat says nothing.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_sent_before_the_lock_is_known() {
    let fake = FakeCore::new().await;
    let (mut app, chat) = writing(&fake, "At noon").await;
    let env = app.env();
    let elsewhere = ShownLock {
        chat: ConversationId::new(),
        lock: None,
        from: fake.world.account.address.clone(),
        to: None,
        asked: Addressed::default(),
    };
    for unknown in [None, Some(elsewhere)] {
        app.act(|state| {
            let mut lock = state.lock;
            lock.set(unknown.clone());
        });
        app.until("no way to send", |html| !can_send(html)).await;
        let env = env.clone();
        app.act(|state| spawn(composer::send(env, chat, None, state, &EN)));
        app.run_for(Duration::from_millis(100)).await;
    }
    let page = ok(fake.core.conversation_page(chat, None, 10).await);
    assert_eq!(page.len(), 1, "only Anna's own message");
}

/// The lock was read a while ago. The message is not sent, the composer says
/// why, and the lock is right again.
#[tokio::test(flavor = "multi_thread")]
async fn a_lock_that_is_out_of_date_is_read_again() {
    let fake = FakeCore::new().await;
    fake.world.knows_key(ANNA, false).await;
    let (mut app, chat) = writing(&fake, "At noon").await;
    // Everything the chat was opened with has been read.
    app.run_for(Duration::from_millis(200)).await;
    // Past the facade: no event says so.
    let store = &fake.world.store;
    ok(store.set_lock(chat, Lock::Closed).await);
    let env = app.env();
    app.act(|state| spawn(composer::send(env, chat, None, state, &EN)));
    let html = app.until("the closed lock", is_closed).await;
    assert!(html.contains(EN.error_lock_closed), "{html}");
    assert!(html.contains("At noon"));
}

/// What was typed and not sent is still unsaved: neither quitting nor a reply
/// put back from a notification loses it.
#[tokio::test(flavor = "multi_thread")]
async fn a_text_that_was_not_sent_is_still_to_be_saved() {
    let fake = FakeCore::new().await;
    fake.world.knows_key(ANNA, false).await;
    let (mut app, chat) = writing(&fake, "At noon").await;
    app.run_for(Duration::from_millis(200)).await;
    let (env, account) = (app.env(), fake.world.account.id);
    app.act(|state| composer::remember_pending(&env, (chat, account), state));
    ok(fake.world.store.set_lock(chat, Lock::Closed).await);
    let sending = env.clone();
    app.act(|state| spawn(composer::send(sending, chat, None, state, &EN)));
    app.until("the reason", |html| html.contains(EN.error_lock_closed))
        .await;
    let pending = env.drafts.pending_draft().map(|draft| draft.body_text);
    assert_eq!(pending.as_deref(), Some("At noon"));
    let now = env.clock.now();
    let added = env.drafts.append(&*fake.core, chat, "Reply".into(), now);
    ok(added.await);
    let draft = ok(fake.core.draft(chat).await).map(|draft| draft.body_text);
    assert_eq!(draft.as_deref(), Some("At noon\n\nReply"));
}

/// Switching encryption on changes the account, not the chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_the_account_reaches_the_lock() {
    let fake = FakeCore::new().await;
    fake.world.knows_key(ANNA, false).await;
    let chat = fake.seed_incoming("m1@pulse.example", ANNA, "Hello", 1_000);
    let chat = chat.await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    app.run_for(Duration::from_millis(200)).await;
    assert!(app.act(|state| {
        state
            .lock
            .peek()
            .as_ref()
            .is_some_and(|shown| shown.lock.is_none())
    }));
    ok(fake.core.enable_encryption(fake.world.account.id).await);
    app.until("the lock", |html| lock_button(html).is_some())
        .await;
}

/// The key of Anna is not there (any more): the text stays, with the reason.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_lock_without_a_key_holds_the_message_back() {
    let fake = FakeCore::new().await;
    let (mut app, chat) = writing(&fake, "At noon").await;
    ok(fake.core.set_lock(chat, Lock::Closed).await);
    let reason = (EN.lock_no_key)(ANNA, 0);
    let html = app.until("the reason", |html| html.contains(&reason)).await;
    assert!(is_closed(&html) && !can_send(&html), "{html}");
    assert!(html.contains("At noon"));

    // Nor is there a way past the button.
    let env = app.env();
    let later = env.clock.now().plus(Duration::from_secs(3_600));
    for at in [None, Some(later)] {
        let env = env.clone();
        app.act(|state| spawn(composer::send(env, chat, at, state, &EN)));
    }
    app.run_for(Duration::from_millis(200)).await;
    assert!(app.act(|state| state.notice.peek().is_none()), "not tried");
    let page = ok(fake.core.conversation_page(chat, None, 10).await);
    assert_eq!(page.len(), 1, "only Anna's own message");
}

/// The forward pane for an encrypted message from Anna, filled in for Boris.
async fn forwarding(fake: &FakeCore) -> (Harness, Forward) {
    ok(fake.core.enable_encryption(fake.world.account.id).await);
    let raw = fake
        .world
        .encrypted("e1@pulse.example", "Subject: Door\r\n\r\nCode 0000", None)
        .await;
    let message = fake.world.arrive(&raw).await;
    let chat = ok(fake.world.store.message(message).await).conversation_id;
    let mut app = Harness::running(fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the text", |html| html.contains("Code 0000"))
        .await;
    let page = ok(fake.core.conversation_page(chat, None, 1).await);
    let filled = app.act(|state| {
        forward::open(state, &page, message, &fake.world.account, &EN);
        let mut pane = state.pane;
        let filled = match &*pane.peek() {
            Pane::Forward(forward) => Forward {
                to: BORIS.into(),
                opening: forward.opening + 1,
                ..(**forward).clone()
            },
            _ => panic!("the forward pane is not open"),
        };
        pane.set(Pane::Forward(Box::new(filled.clone())));
        filled
    });
    (app, filled)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_message_is_forwarded_encrypted_to_who_has_a_key() {
    let fake = FakeCore::new().await;
    fake.world.knows_key(BORIS, false).await;
    let (mut app, filled) = forwarding(&fake).await;
    let html = app
        .until("the pane", |html| html.contains(EN.forward_sealed))
        .await;
    assert!(!html.contains(EN.forward_reveal), "{html}");

    let sealed = Forward {
        sealed: true,
        ..filled
    };
    let core = fake.core.clone();
    app.act(|state| forward::send(core, state, sealed, &EN));
    app.until("the chat with Boris", |html| {
        html.contains("Code 0000") && html.contains(EN.encrypted_signed_by_you)
    })
    .await;
    let account = fake.world.account.id;
    let boris = ok(fake.core.start_chat(account, BORIS.into(), None).await);
    let page = ok(fake.core.conversation_page(boris, None, 10).await);
    assert_eq!(page[0].message.encryption, Some(Encryption::Signed));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forward_into_a_closed_chat_without_a_key_is_held_back() {
    let fake = FakeCore::new().await;
    let account = fake.world.account.id;
    let boris = ok(fake.core.start_chat(account, BORIS.into(), None).await);
    ok(fake.core.set_lock(boris, Lock::Closed).await);
    let (mut app, _) = forwarding(&fake).await;
    let reason = (EN.forward_held)(BORIS);
    let html = app.until("the reason", |html| html.contains(&reason)).await;
    assert!(!html.contains(EN.forward_reveal), "{html}");
    let send = html.rsplit("<button").next().unwrap_or_default();
    assert!(send.contains(EN.forward_send) && send.contains("disabled"));
}
