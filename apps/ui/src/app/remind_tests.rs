//! *Remind me…* over `FakeCore` (ADR 0021). Its clock stands at 10 s after
//! the epoch, a Thursday.

use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;
use pulse_core::views::ChatListItem;

use super::harness::Harness;
use super::tests::two_chats;
use super::{chat_actions, chats, menu_commands, remind};
use crate::i18n::EN;
use crate::view::chat_menu::ChatAction;

fn run(app: &Harness, fake: &FakeCore, chat: ConversationId, action: ChatAction) {
    let core = fake.core.clone();
    app.act(|state| spawn(chat_actions::run(core, chat, action, state, &EN)));
}

/// The open dialog's HTML.
fn dialog_of(html: &str) -> &str {
    html.split(r#"role="dialog""#).nth(1).unwrap_or_default()
}

async fn chat(fake: &FakeCore, id: ConversationId) -> ChatListItem {
    let chat = fake.core.chat(id).await;
    chat.unwrap_or_else(|error| panic!("{error:?}"))
}

/// Asks about `chat` and waits for the dialog.
async fn ask(app: &mut Harness, fake: &FakeCore, chat: ConversationId) -> String {
    run(app, fake, chat, ChatAction::Remind);
    app.until("the dialog", |html| {
        dialog_of(html).contains(EN.remind_tomorrow)
    })
    .await
}

/// Picks `day` in the date field and takes the first time offered for it.
fn choose_day(app: &Harness, day: &str) {
    let env = app.env();
    app.act(|state| remind::pick_day(state, day.into()));
    let at = crate::view::remind::remind_view("", day, env.clock.now(), &env.time_zone, &EN);
    let (at, _) = at.day.choice.unwrap_or_else(|| panic!("{day} is ahead"));
    app.act(|state| remind::choose(&env, state, at, &EN));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_goes_away_until_the_chosen_day_and_can_be_brought_back() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.until("the list", |html| html.contains("Hi from Anna"))
        .await;
    let html = ask(&mut app, &fake, anna).await;
    let dialog = dialog_of(&html);
    assert!(dialog.contains("anna@pulse.example"), "{html}");
    assert!(dialog.contains("2 Jan, 09:00"), "{html}");
    assert!(dialog.contains(EN.remind_note), "{html}");
    assert!(app.act(menu_commands::asks_something));

    choose_day(&app, "1970-01-05");
    let html = app
        .until("the chat gone", |html| !html.contains("Hi from Anna"))
        .await;
    assert_eq!(dialog_of(&html), "");
    app.act(|state| {
        let mut archive = state.archive;
        archive.set(true);
    });
    app.until("until when", |html| html.contains("until 5 Jan, 09:00"))
        .await;

    run(&app, &fake, anna, ChatAction::Unarchive);
    app.until_core("back", || async { !chat(&fake, anna).await.archived })
        .await;
    assert_eq!(chat(&fake, anna).await.remind_at, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_returned_chat_is_marked_until_the_mark_is_cleared() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    ask(&mut app, &fake, anna).await;
    choose_day(&app, "1970-01-05");
    app.until_core("away", || async { chat(&fake, anna).await.archived })
        .await;
    let due = chat(&fake, anna).await.remind_at;
    let due = due.unwrap_or_else(|| panic!("a reminder"));
    fake.world.clock.set(due);
    let service = pulse_core::services::ReminderService::new(
        fake.world.store.clone(),
        fake.world.clock.clone(),
        fake.world.events.clone(),
    );
    let back = service.bring_back_due().await;
    assert_eq!(back.unwrap_or_default(), [anna]);
    let html = app
        .until("the mark", |html| html.contains("chat-tag"))
        .await;
    let (anna_at, boris_at) = (html.find("Hi from Anna"), html.find("Hi from Boris"));
    assert!(anna_at < boris_at, "above newer mail: {html}");

    run(&app, &fake, anna, ChatAction::ClearReminder);
    app.until("no mark", |html| {
        html.contains("Hi from Anna") && !html.contains("chat-tag")
    })
    .await;
}

/// The dialog may stay open past the time it offered.
#[tokio::test(flavor = "multi_thread")]
async fn a_time_that_passed_meanwhile_is_refused_with_a_line() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    ask(&mut app, &fake, anna).await;
    let env = app.env();
    let now = env.clock.now();
    app.act(|state| remind::choose(&env, state, now, &EN));
    app.until("the line", |html| html.contains(EN.remind_passed))
        .await;
    assert!(!chat(&fake, anna).await.archived);
}

/// A clicked notification opens another chat under the dialog.
#[tokio::test(flavor = "multi_thread")]
async fn another_chat_closes_the_dialog() {
    let fake = FakeCore::new().await;
    let ((anna, _), boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    ask(&mut app, &fake, anna).await;
    app.act(|state| chats::open(state, boris));
    assert!(app.act(|state| state.reminding.peek().is_none()));
    assert!(!app.act(menu_commands::asks_something));
}
