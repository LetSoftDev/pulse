//! The containers over `FakeCore`: the app as a user drives it, headless.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::Theme;
use pulse_core::testing::{FakeCore, WorkerCall};

use super::env::Launch;
use super::harness::{Harness, Saved};
use super::{chats, composer, conversation, settings};
use crate::i18n::EN;
use crate::screens::StartProblem;

fn pulse(fake: &FakeCore) -> Arc<dyn Pulse> {
    fake.core.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_problem_shows_its_screen() {
    let launch = Launch::Failed {
        problem: StartProblem::KeychainUnavailable,
        system_locale: Some("ru-RU".into()),
        quit: Arc::new(|| {}),
    };
    let mut app = Harness::launch(launch, Saved::default(), true);
    let html = app
        .until("the start error", |html| html.contains("связке ключей"))
        .await;
    assert!(html.contains(r#"lang="ru""#), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_accounts_shows_welcome() {
    let fake = FakeCore::empty();
    let mut app = Harness::running(&fake, true);
    app.until("welcome", |html| html.contains(EN.connect_email))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn chats_are_listed_after_mail_arrives() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    app.until("the empty list", |html| html.contains(EN.no_chats))
        .await;
    fake.seed_incoming(
        "m1@pulse.example",
        "anna@pulse.example",
        "Hi from Anna",
        1_000,
    )
    .await;
    app.until("the new chat", |html| html.contains("Hi from Anna"))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_a_conversation_marks_it_read() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming(
            "m1@pulse.example",
            "anna@pulse.example",
            "Hi from Anna",
            1_000,
        )
        .await;
    let mut app = Harness::running(&fake, true);
    app.until("the chat", |html| html.contains("Hi from Anna"))
        .await;
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains(r#"role="log""#))
        .await;
    let core = pulse(&fake);
    app.until_core("read", || {
        let core = core.clone();
        async move { core.chat(id).await.is_ok_and(|chat| chat.unread_count == 0) }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn not_marked_read_while_the_window_is_in_the_background() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming(
            "m1@pulse.example",
            "anna@pulse.example",
            "Hi from Anna",
            1_000,
        )
        .await;
    let mut app = Harness::running(&fake, false);
    app.until("the chat", |html| html.contains("Hi from Anna"))
        .await;
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains(r#"role="log""#))
        .await;
    for _ in 0..10 {
        let _ = app.until("a round", |_| true).await;
    }
    assert_eq!(
        fake.core.chat(id).await.map(|chat| chat.unread_count).ok(),
        Some(1)
    );
    let mut focus = app.focus;
    app.act(|_| focus.set(true));
    let core = pulse(&fake);
    app.until_core("read once focused", || {
        let core = core.clone();
        async move { core.chat(id).await.is_ok_and(|chat| chat.unread_count == 0) }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sending_from_the_composer_queues_the_message() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming(
            "m1@pulse.example",
            "anna@pulse.example",
            "Hi from Anna",
            1_000,
        )
        .await;
    let mut app = Harness::running(&fake, true);
    app.until("the chat", |html| html.contains("Hi from Anna"))
        .await;
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains(r#"role="log""#))
        .await;
    let core = pulse(&fake);
    app.act(|state| {
        let mut draft = state.composer;
        draft.write().text = "See you at ten".into();
        let busy = Signal::new(false);
        spawn(composer::send(core, id, state, busy, &EN));
    });
    let html = app
        .until("the sent bubble", |html| {
            html.contains("See you at ten") && html.contains(EN.status_sending)
        })
        .await;
    assert!(
        html.contains("disabled"),
        "the emptied composer cannot send"
    );
    assert!(fake.workers.calls().contains(&WorkerCall::WakeOutbox));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_theme_setting_is_saved_and_applied() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    app.until("the system theme", |html| {
        html.contains(r#"data-theme="system""#)
    })
    .await;
    let core = pulse(&fake);
    app.act(|state| {
        spawn(settings::change(core, state, |settings| {
            settings.theme = Theme::Dark
        }))
    });
    app.until("the dark app", |html| html.contains(r#"data-theme="dark""#))
        .await;
    assert_eq!(
        fake.core.settings().await.map(|s| s.theme).ok(),
        Some(Theme::Dark)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_file_is_written_through_the_platform() {
    let fake = FakeCore::new().await;
    let (id, file) = fake
        .seed_with_attachment("f1@pulse.example", b"%PDF-1.7")
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains("plan.pdf"))
        .await;
    let core = pulse(&fake);
    let save = app
        .platform
        .as_ref()
        .map(|platform| platform.save_download.clone())
        .unwrap_or_else(|| panic!("a running app has a platform"));
    app.act(|state| {
        spawn(conversation::save_attachment(
            core,
            save,
            file,
            "plan.pdf".into(),
            state,
            &EN,
        ))
    });
    app.until("the notice", |html| {
        html.contains("Saved to Downloads as plan.pdf")
    })
    .await;
    let saved = app
        .saved
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert_eq!(saved, [("plan.pdf".to_owned(), b"%PDF-1.7".to_vec())]);
}
