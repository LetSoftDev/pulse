//! `mailto:` links and the default mail app over `FakeCore` (ADR 0033).

use std::sync::atomic::Ordering;
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::Timestamp;
use pulse_core::facade::Pulse;
use pulse_core::model::Category;
use pulse_core::ports::AccountRepo;
use pulse_core::testing::FakeCore;
use pulse_core::views::ChatListQuery;

use super::harness::Harness;
use super::new_chat;
use super::state::{AppState, Pane};
use super::tests::draft_text;
use super::{default_mail, wipe};
use crate::i18n::EN;

const LINK: &str = "mailto:anna@pulse.example?subject=Order%2012&body=Where%20is%20it%3F";

async fn running(fake: &FakeCore) -> Harness {
    let mut app = Harness::running(fake, true);
    app.until("the chat list", |html| html.contains(EN.chats))
        .await;
    app
}

async fn chats(fake: &FakeCore) -> usize {
    let chats = fake
        .core
        .chat_list(ChatListQuery::new(Category::Chat))
        .await;
    chats.map(|chats| chats.len()).unwrap_or_default()
}

/// *Start chat*, as the open pane does it.
fn start(app: &Harness, fake: &FakeCore) {
    let (env, account) = (app.env(), fake.world.account.id);
    app.act_in("NewChatContainer", |state: AppState| {
        let Pane::NewChat(pane) = state.pane.peek().clone() else {
            panic!("New chat is not open");
        };
        let busy = Signal::new(false);
        let person = new_chat::Whom {
            address: pane.address,
            name: None,
            this_address: true,
        };
        new_chat::start(&env, state, busy, (account, None), person, &EN);
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_fills_in_new_chat_and_stores_nothing() {
    let fake = FakeCore::new().await;
    let mut app = running(&fake).await;
    app.open_link(LINK);
    let html = app
        .until("the text", |html| html.contains("Where is it?"))
        .await;
    assert!(html.contains(r#"value="anna@pulse.example""#), "{html}");
    assert!(html.contains("Order 12"), "{html}");
    assert!(!html.contains(EN.link_others_left_out), "{html}");
    assert_eq!(chats(&fake).await, 0);

    start(&app, &fake);
    app.until_state("both lines in the composer", |state| {
        state.composer.peek().text == "Order 12\n\nWhere is it?"
    })
    .await;
    assert_eq!(chats(&fake).await, 1);
}

/// The chat is there already, with something written in it.
#[tokio::test(flavor = "multi_thread")]
async fn the_text_comes_after_the_draft() {
    let fake = FakeCore::new().await;
    let anna = fake.seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000);
    let anna = anna.await;
    let mut app = running(&fake).await;
    let now = Timestamp::from_millis(2_000);
    let drafts = app.env().drafts;
    let written = drafts.append(&*fake.core, anna, "Mine".into(), now).await;
    assert!(written.is_ok());
    app.open_link(LINK);
    app.until("the text", |html| html.contains("Where is it?"))
        .await;
    start(&app, &fake);
    app.until_state("the chat", |state| state.open_conversation() == Some(anna))
        .await;
    let draft = draft_text(&fake, anna).await;
    assert_eq!(draft.as_deref(), Some("Mine\n\nOrder 12\n\nWhere is it?"));
}

/// Two links to the same person: the second replaces the first, also what
/// the user typed over its address.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_link_opens_the_pane_anew() {
    let fake = FakeCore::new().await;
    let mut app = running(&fake).await;
    app.open_link("mailto:anna@pulse.example?body=First");
    app.until("the first", |html| html.contains("First")).await;
    app.open_link("mailto:anna@pulse.example,boris@pulse.example?body=Second");
    let html = app
        .until("the second", |html| html.contains("Second"))
        .await;
    assert!(!html.contains("First"), "{html}");
    assert!(html.contains(EN.link_others_left_out), "{html}");
    let nth = app.act(|state| match &*state.pane.peek() {
        Pane::NewChat(pane) => pane.link,
        _ => 0,
    });
    assert_eq!(nth, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_changes_nothing_behind_a_question() {
    let fake = FakeCore::new().await;
    let mut app = running(&fake).await;
    app.act(wipe::ask);
    app.open_link(LINK);
    app.run_for(Duration::from_millis(200)).await;
    assert!(app.act(|state| *state.pane.peek() == Pane::Empty));
}

/// The chat list is not there yet, nor anybody to write from.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_waits_until_there_is_an_account() {
    let fake = FakeCore::empty();
    let mut app = Harness::running(&fake, true);
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::AddAccount);
    });
    app.open_link(LINK);
    app.run_for(Duration::from_millis(200)).await;
    assert!(app.act(|state| *state.pane.peek() == Pane::AddAccount));
    let inserted = fake.world.store.insert_account(&fake.world.account).await;
    assert!(inserted.is_ok());
    app.act(|state| {
        let mut accounts = state.accounts;
        accounts += 1;
    });
    app.until("the text", |html| html.contains("Where is it?"))
        .await;
}

/// The user goes elsewhere while the chat is being started: they stay there,
/// and the text is kept.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_pane_loses_no_text() {
    let fake = FakeCore::new().await;
    let anna = fake.seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000);
    let anna = anna.await;
    let mut app = running(&fake).await;
    app.open_link(LINK);
    app.until("the text", |html| html.contains("Where is it?"))
        .await;
    let held = app.env().drafts.lock().lock_owned().await;
    start(&app, &fake);
    app.run_for(Duration::from_millis(100)).await;
    settings(&mut app, EN.default_mail_use).await;
    drop(held);
    app.until_core("the draft", || async {
        draft_text(&fake, anna).await.is_some()
    })
    .await;
    assert!(app.act(|state| *state.pane.peek() == Pane::Settings));
}

/// The *Settings* pane, once it shows `text`.
async fn settings(app: &mut Harness, text: &str) -> String {
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until(text, |html| html.contains(text)).await
}

fn ask(app: &Harness) {
    let asked = app.env().platform.default_mail;
    let asked = asked.unwrap_or_else(|| panic!("Pulse can be the default"));
    app.act(|state| default_mail::make(asked, state, Signal::new(false), &EN));
}

#[tokio::test(flavor = "multi_thread")]
async fn pulse_becomes_the_default_mail_app_only_when_asked() {
    let fake = FakeCore::new().await;
    let mut app = running(&fake).await;
    settings(&mut app, EN.default_mail_use).await;
    assert!(!app.default_mail.0.load(Ordering::SeqCst));
    ask(&app);
    let html = settings(&mut app, "open in Pulse").await;
    assert!(!html.contains(EN.default_mail_use), "{html}");
    assert!(!html.contains(EN.default_mail_unchanged), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_is_said() {
    let fake = FakeCore::new().await;
    let mut app = running(&fake).await;
    app.default_mail.1.store(false, Ordering::SeqCst);
    settings(&mut app, EN.default_mail_use).await;
    ask(&app);
    let html = settings(&mut app, EN.default_mail_unchanged).await;
    assert!(html.contains(EN.default_mail_use), "{html}");
}
