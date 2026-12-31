//! The app lock over `FakeCore`: what is there while Pulse is locked, and what
//! is still there afterwards.

use std::time::Duration;

use pulse_core::testing::FakeCore;
use pulse_core::{ConversationId, CoreError};

use super::*;
use crate::app::env::MenuCommand;
use crate::app::harness::Harness;
use crate::app::state::Pane;
use crate::app::tests::{draft_text, open_with_composer, two_chats, type_text};
use crate::app::wipe::WipeStep;
use crate::i18n::EN;

/// The content of the app is on the page, but neither to be seen nor reached.
fn is_hidden(html: &str) -> bool {
    let content = html.split(r#"class="app-content""#).nth(1).unwrap();
    let attributes = content.split('>').next().unwrap();
    attributes.contains("hidden") && attributes.contains(r#"inert="true""#)
}

fn is_locked(html: &str) -> bool {
    html.contains(EN.app_locked) && is_hidden(html)
}

fn is_open(html: &str) -> bool {
    !html.contains(EN.app_locked) && !is_hidden(html)
}

/// Pulse as it starts with a lock and two chats.
async fn started_locked() -> (FakeCore, ConversationId, Harness) {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    fake.set_auto_lock(AutoLock::Hour).await;
    fake.core.lock_app().await.unwrap();
    let app = Harness::running(&fake, true);
    (fake, anna.0, app)
}

fn press_unlock(app: &Harness) {
    let pulse = app.env().pulse;
    app.act(|state| unlock(pulse, state, &EN));
}

fn pick(app: &Harness, auto: AutoLock) {
    let pulse = app.env().pulse;
    app.act(|state| choose(pulse, state, auto, &EN));
}

async fn unread(fake: &FakeCore, chat: ConversationId) -> u32 {
    fake.core.chat(chat).await.unwrap().unread_count
}

#[tokio::test(flavor = "multi_thread")]
async fn it_starts_with_nothing_but_the_lock_screen() {
    let (fake, _, mut app) = started_locked().await;
    let first = dioxus_ssr::render(&app.dom);
    assert!(is_locked(&first), "the very first frame: {first}");
    app.run_for(Duration::from_millis(300)).await;
    let html = dioxus_ssr::render(&app.dom);
    assert!(is_locked(&html) && !html.contains("Anna"), "{html}");

    press_unlock(&app);
    app.until("the chats", |html| is_open(html) && html.contains("Anna"))
        .await;
    let asked = fake.owner_check.reasons();
    assert_eq!(asked.last().unwrap(), EN.app_unlock_reason);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_no_leaves_it_locked_and_a_failure_says_so() {
    let (fake, _, mut app) = started_locked().await;
    fake.owner_check.answer(OwnerAnswer::Refused);
    fake.owner_check.hold();
    press_unlock(&app);
    app.until("the question", |html| html.contains(r#"aria-busy="true""#))
        .await;
    fake.owner_check.release();
    let html = app
        .until("the answer", |html| !html.contains("aria-busy"))
        .await;
    assert!(is_locked(&html) && !html.contains(EN.app_lock_failed));

    fake.owner_check.fail_next(CoreError::Auth("broken".into()));
    press_unlock(&app);
    let html = app
        .until("the reason", |html| html.contains(EN.app_lock_failed))
        .await;
    assert!(is_locked(&html), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_password_it_opens_and_warns() {
    let (fake, _, mut app) = started_locked().await;
    fake.owner_check.answer(OwnerAnswer::Unavailable);
    press_unlock(&app);
    app.until("the warning", |html| {
        is_open(html) && html.contains(EN.app_lock_unprotected_title)
    })
    .await;
    app.act(|state| {
        let mut question = state.owner_question;
        question.set(OwnerQuestion::Idle);
    });
    app.until("no warning", |html| {
        !html.contains(EN.app_lock_unprotected_title)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_typed_is_there_after_the_lock() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    fake.set_auto_lock(AutoLock::Hour).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Half a thought");
    fake.core.lock_app().await.unwrap();
    app.until("the lock screen", is_locked).await;
    press_unlock(&app);
    app.until("the text", |html| {
        is_open(html) && html.contains("Half a thought")
    })
    .await;
    app.until_core("the draft", || async {
        draft_text(&fake, anna.0).await.as_deref() == Some("Half a thought")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_in_the_open_chat_stays_unread_until_it_is_seen() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    fake.set_auto_lock(AutoLock::Hour).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    app.until_core("read", || async { unread(&fake, anna.0).await == 0 })
        .await;
    fake.core.lock_app().await.unwrap();
    app.until("the lock screen", is_locked).await;
    fake.seed_incoming("late@pulse.example", "anna@pulse.example", "Late", 9_000)
        .await;
    app.run_for(Duration::from_millis(400)).await;
    assert_eq!(unread(&fake, anna.0).await, 1);
    press_unlock(&app);
    app.until_core("read", || async { unread(&fake, anna.0).await == 0 })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn while_it_is_locked_keys_do_nothing_and_links_wait() {
    let fake = FakeCore::new().await;
    two_chats(&fake).await;
    fake.set_auto_lock(AutoLock::Hour).await;
    let mut app = Harness::running(&fake, true);
    app.until("the chats", |html| html.contains("Anna")).await;
    fake.core.lock_app().await.unwrap();
    app.until("the lock screen", is_locked).await;
    let commands = app.env().platform.menu_commands;
    commands.send(MenuCommand::Settings).unwrap();
    app.open_link("mailto:zoe@pulse.example");
    app.run_for(Duration::from_millis(300)).await;
    app.act(|state| assert!(*state.pane.peek() == Pane::Empty));

    press_unlock(&app);
    app.until_state("New chat", |state| {
        matches!(&*state.pane.peek(), Pane::NewChat(chat) if chat.address == "zoe@pulse.example")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_on_a_notice_is_followed_once_it_opens() {
    let (_, anna, mut app) = started_locked().await;
    // Whoever clicks must not even close what is open.
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.click_notice(anna);
    app.run_for(Duration::from_millis(300)).await;
    assert!(is_locked(&dioxus_ssr::render(&app.dom)));
    app.act(|state| assert!(*state.pane.peek() == Pane::Settings));
    press_unlock(&app);
    app.until("the chat", |html| {
        is_open(html) && html.contains(EN.message_placeholder)
    })
    .await;
}

/// It is not part of what the lock screen covers.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_can_delete_everything_from_the_lock_screen() {
    let fake = FakeCore::new().await;
    two_chats(&fake).await;
    fake.set_auto_lock(AutoLock::Hour).await;
    let mut app = Harness::running(&fake, true);
    app.until("the chats", |html| html.contains("Anna")).await;
    app.act(wipe::ask);
    fake.core.lock_app().await.unwrap();
    app.until("the lock screen", is_locked).await;
    app.until_state("no question", |state| *state.wipe.peek() == WipeStep::Idle)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_change_the_lock_only_with_a_yes() {
    let fake = FakeCore::new().await;
    two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.until("the chats", |html| html.contains("Anna")).await;
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until("settings", |html| html.contains(EN.app_lock_about))
        .await;
    // The choice there is: nobody is asked.
    pick(&app, AutoLock::Off);
    assert!(fake.owner_check.reasons().is_empty());

    fake.owner_check.answer(OwnerAnswer::Unavailable);
    pick(&app, AutoLock::Hour);
    app.until("why not", |html| html.contains(EN.app_lock_no_password))
        .await;
    assert_eq!(fake.core.app_lock().auto, AutoLock::Off);

    // The user may have set one by the time they open Settings again.
    for shown in [Pane::Empty, Pane::Settings] {
        app.act(|state| {
            let mut pane = state.pane;
            pane.set(shown.clone());
        });
        app.run_for(Duration::from_millis(50)).await;
    }
    app.until("no old news", |html| html.contains(EN.app_lock_about))
        .await;

    fake.owner_check.answer(OwnerAnswer::Confirmed);
    pick(&app, AutoLock::Hour);
    app.until_state("the lock", |state| {
        state.app_lock.peek().auto == AutoLock::Hour
    })
    .await;
    assert_eq!(fake.owner_check.reasons(), [EN.app_lock_change_reason; 2]);
    let html = app
        .until("the note", |html| html.contains(EN.app_lock_about))
        .await;
    let chosen = html
        .split("<option")
        .find(|option| option.contains("selected") && option.contains(EN.app_lock_hour));
    assert!(chosen.is_some(), "{html}");

    // Turned off, it needs no password to be opened with.
    fake.owner_check.answer(OwnerAnswer::Unavailable);
    pick(&app, AutoLock::Off);
    app.until_state("no lock", |state| {
        state.app_lock.peek().auto == AutoLock::Off
    })
    .await;
    app.run_for(Duration::from_millis(100)).await;
    app.act(|state| assert_eq!(*state.owner_question.peek(), OwnerQuestion::Idle));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_in_settings_is_not_on_the_lock_screen() {
    let fake = FakeCore::new().await;
    two_chats(&fake).await;
    fake.set_auto_lock(AutoLock::Hour).await;
    let mut app = Harness::running(&fake, true);
    app.until("the chats", |html| html.contains("Anna")).await;
    let full = CoreError::Storage("full".into());
    fake.owner_check.fail_next(full);
    pick(&app, AutoLock::Minute);
    app.until_state("the reason", |state| {
        *state.owner_question.peek() == OwnerQuestion::Failed(EN.error_storage)
    })
    .await;
    fake.core.lock_app().await.unwrap();
    let html = app.until("the lock screen", is_locked).await;
    assert!(!html.contains(EN.error_storage), "{html}");
}

/// Whatever an element in it says about itself.
#[test]
fn the_style_hides_what_is_locked() {
    let rule =
        ".app-content[hidden],\n[data-locked] .app-content {\n  display: none !important;\n}";
    assert!(crate::style::stylesheet().contains(rule));
}
