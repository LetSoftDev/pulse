//! *Send later* over `FakeCore` (ADR 0022). Its clock stands at 10 s after
//! the epoch, a Thursday.

use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;

use super::composer::{self, Change};
use super::harness::Harness;
use super::tests::{open_with_composer, two_chats};
use super::{chats, menu_commands, send_later};
use crate::i18n::EN;
use crate::view::send_later::send_later_view;

/// The open dialog's HTML.
fn dialog_of(html: &str) -> &str {
    html.split(r#"role="dialog""#).nth(1).unwrap_or_default()
}

/// Anna's chat with `text` in the composer, and the dialog open.
async fn asked(fake: &FakeCore, text: &str) -> (Harness, [ConversationId; 2]) {
    let ((anna, _), boris) = two_chats(fake).await;
    let mut app = Harness::running(fake, true);
    open_with_composer(&mut app, anna).await;
    let later = format!(r#"aria-label="{}""#, EN.send_later);
    app.until("nothing to send", |html| !html.contains(&later))
        .await;
    app.act(|state| composer::apply(state, anna, Change::Text(text.into())));
    app.until("the button", |html| html.contains(&later)).await;
    app.act(|state| send_later::ask(state, anna));
    app.until("the dialog", |html| {
        dialog_of(html).contains(EN.send_later_note)
    })
    .await;
    (app, [anna, boris])
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_waits_for_the_chosen_time_and_can_be_taken_back() {
    let fake = FakeCore::new().await;
    let (mut app, [anna, _]) = asked(&fake, "Good morning").await;
    assert!(app.act(menu_commands::asks_something));
    app.act(|state| {
        send_later::pick(state, |open| open.day = "1970-01-05".into());
        send_later::pick(state, |open| open.time = "14:30".into());
    });
    app.until("the picked time", |html| {
        dialog_of(html).contains("5 Jan, 14:30")
    })
    .await;
    let env = app.env();
    let (now, tz) = (env.clock.now(), env.time_zone.clone());
    let view = send_later_view("1970-01-05", "14:30", now, &tz, &EN);
    let (at, _) = view.day.choice.unwrap_or_else(|| panic!("it is ahead"));
    app.act(|state| send_later::choose(&env, state, at, &EN));
    let html = app
        .until("the bubble", |html| html.contains("Goes out 5 Jan, 14:30"))
        .await;
    assert_eq!(dialog_of(&html), "");
    assert!(html.contains(EN.undo));
    assert!(app.act(|state| state.composer.peek().text.is_empty()));

    let page = fake.core.conversation_page(anna, None, 10).await;
    let page = page.unwrap_or_else(|error| panic!("{error:?}"));
    let job = page.iter().find_map(|view| view.outbox.clone());
    let job = job.unwrap_or_else(|| panic!("a job"));
    assert_eq!(job.send_at, Some(at));
    fake.core
        .cancel_outbox(job.id)
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));
    app.until("gone", |html| !html.contains("Goes out")).await;
    let draft = fake.core.draft(anna).await.ok().flatten();
    assert_eq!(
        draft.map(|draft| draft.body_text),
        Some("Good morning".into())
    );
}

/// The dialog may stay open past the time it offered.
#[tokio::test(flavor = "multi_thread")]
async fn a_time_that_passed_meanwhile_keeps_the_text_and_says_so() {
    let fake = FakeCore::new().await;
    let (mut app, _) = asked(&fake, "Good morning").await;
    let env = app.env();
    let now = env.clock.now();
    app.act(|state| send_later::choose(&env, state, now, &EN));
    app.until("the line", |html| html.contains(EN.when_passed))
        .await;
    assert_eq!(
        app.act(|state| state.composer.peek().text.clone()),
        "Good morning"
    );
}

/// A clicked notification opens another chat under the dialog.
#[tokio::test(flavor = "multi_thread")]
async fn another_chat_closes_the_dialog() {
    let fake = FakeCore::new().await;
    let (app, [_, boris]) = asked(&fake, "Good morning").await;
    app.act(|state| chats::open(state, boris));
    assert!(app.act(|state| state.sending_later.peek().is_none()));
}
