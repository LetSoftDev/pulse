//! Leaving a newsletter over `FakeCore` (ADR 0020).

use dioxus::prelude::*;
use pulse_core::testing::FakeCore;
use pulse_core::{ConversationId, CoreError};

use super::chat_actions;
use super::harness::Harness;
use super::state::{AppState, Pane};
use super::tests::two_chats;
use super::{chats, menu_commands, unsubscribe};
use crate::i18n::EN;
use crate::view::chat_menu::ChatAction;
use crate::view::unsubscribe::UnsubscribeStep;

const LINK: &str = "https://news.example/u";

/// The app with the newsletter's chat open.
async fn with_newsletter(
    fake: &FakeCore,
    links: &str,
    one_click: bool,
) -> (Harness, ConversationId) {
    let chat = fake.seed_newsletter("n1@shop.example", links, one_click);
    let chat = chat.await;
    let mut app = Harness::running(fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the chat", |html| html.contains("conversation-header"))
        .await;
    (app, chat)
}

/// *Unsubscribe* in the menu or the header.
fn ask(app: &Harness, fake: &FakeCore, chat: ConversationId) {
    let core = fake.core.clone();
    let action = ChatAction::Unsubscribe;
    app.act(|state| spawn(chat_actions::run(core, chat, action, state, &EN)));
}

/// The open dialog's HTML.
fn dialog_of(html: &str) -> &str {
    html.split("alertdialog").nth(1).unwrap_or_default()
}

fn confirm(app: &Harness) {
    let env = app.env();
    app.act(|state| unsubscribe::confirm(&env, state));
}

fn is_closed(state: AppState) -> bool {
    state.unsubscribing.peek().is_none()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_newsletter_has_the_button() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let (mut app, _) = with_newsletter(&fake, LINK, true).await;
    let button = format!(">{}<", EN.unsubscribe);
    app.until("the button", |html| html.contains(&button)).await;
    app.act(|state| chats::open(state, anna));
    let html = app
        .until("Anna's chat", |html| {
            html.split("conversation-header")
                .nth(1)
                .is_some_and(|pane| pane.contains("anna@pulse.example"))
        })
        .await;
    assert!(!html.contains(&button), "{html}");
}

/// The sender is asked once, after the user saw the host and agreed; then
/// the chat can be deleted, which asks again.
#[tokio::test(flavor = "multi_thread")]
async fn one_click_goes_out_after_the_answer() {
    let fake = FakeCore::new().await;
    let (mut app, chat) = with_newsletter(&fake, LINK, true).await;
    ask(&app, &fake, chat);
    let html = app
        .until("the question", |html| {
            dialog_of(html).contains("news.example")
        })
        .await;
    assert!(dialog_of(&html).contains("Weekly offers"), "{html}");
    assert!(dialog_of(&html).contains(EN.unsubscribe_warning), "{html}");
    assert_eq!(fake.unsubscriber.asked(), [""; 0], "nothing went out yet");

    confirm(&app);
    app.until("the outcome", |html| {
        dialog_of(html).contains(EN.unsubscribe_accepted_text)
    })
    .await;
    assert_eq!(fake.unsubscriber.asked(), [LINK]);

    confirm(&app);
    assert!(app.act(is_closed));
    let html = app
        .until("the delete question", |html| {
            dialog_of(html).contains(EN.delete_chat_text)
        })
        .await;
    assert!(dialog_of(&html).contains(EN.delete), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_sends_nothing() {
    let fake = FakeCore::new().await;
    let (mut app, chat) = with_newsletter(&fake, LINK, true).await;
    ask(&app, &fake, chat);
    app.until("the question", |html| {
        dialog_of(html).contains("news.example")
    })
    .await;
    app.act(unsubscribe::cancel);
    app.until("no dialog", |html| !html.contains("alertdialog"))
        .await;
    assert_eq!(fake.unsubscriber.asked(), [""; 0]);
}

/// An answer of the mail server that comes after *Cancel* opens nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_offer_does_not_come_back() {
    let fake = FakeCore::new().await;
    let (mut app, chat) = with_newsletter(&fake, LINK, true).await;
    fake.world.sessions.hold(true);
    ask(&app, &fake, chat);
    app.until("the wait", |html| {
        dialog_of(html).contains(EN.unsubscribe_asking)
    })
    .await;
    app.act(unsubscribe::cancel);
    let before = fake.world.sessions.runs();
    fake.world.sessions.hold(false);
    app.until_core("the late answer", || async {
        fake.world.sessions.runs() > before
    })
    .await;
    app.run_for(std::time::Duration::from_millis(50)).await;
    assert!(app.act(is_closed));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_a_link_and_pulse_asks_nothing() {
    let fake = FakeCore::new().await;
    let (mut app, chat) = with_newsletter(&fake, LINK, false).await;
    ask(&app, &fake, chat);
    let link = format!(r#"href="{LINK}""#);
    let html = app
        .until("the link", |html| dialog_of(html).contains(&link))
        .await;
    assert!(dialog_of(&html).contains(EN.open_page), "{html}");
    confirm(&app);
    app.until("no dialog", |html| !html.contains("alertdialog"))
        .await;
    assert_eq!(fake.unsubscriber.asked(), [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_request_offers_the_page() {
    let fake = FakeCore::new().await;
    let (mut app, chat) = with_newsletter(&fake, LINK, true).await;
    fake.unsubscriber
        .fail_with(CoreError::Protocol("refused".into()));
    ask(&app, &fake, chat);
    app.until("the question", |html| {
        dialog_of(html).contains("news.example")
    })
    .await;
    confirm(&app);
    let html = app
        .until("the failure", |html| {
            dialog_of(html).contains(EN.unsubscribe_failed_title)
        })
        .await;
    let refused = (EN.unsubscribe_refused)("news.example");
    assert!(dialog_of(&html).contains(&refused), "{html}");
    assert!(
        dialog_of(&html).contains(&format!(r#"href="{LINK}""#)),
        "{html}"
    );
    assert_eq!(fake.unsubscriber.asked().len(), 1, "not repeated");
}

/// From the list, with another chat open: the original belongs to the
/// newsletter, so its chat opens under it.
#[tokio::test(flavor = "multi_thread")]
async fn without_an_offer_the_original_opens() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let (mut app, chat) = with_newsletter(&fake, "mailto:off@shop.example", true).await;
    app.act(|state| chats::open(state, anna));
    ask(&app, &fake, chat);
    app.until("the answer", |html| {
        dialog_of(html).contains(EN.unsubscribe_not_offered)
    })
    .await;
    confirm(&app);
    app.until_state("the original", |state| {
        *state.pane.peek() == Pane::Conversation(chat) && state.original.peek().is_some()
    })
    .await;
    assert!(app.act(is_closed));
}

#[tokio::test(flavor = "multi_thread")]
async fn mail_gone_from_the_server_is_said_where_the_user_looks() {
    let fake = FakeCore::new().await;
    let (mut app, chat) = with_newsletter(&fake, LINK, true).await;
    let login = fake.world.account.login_name();
    fake.world.server.expunge(login, "INBOX", 1);
    ask(&app, &fake, chat);
    app.until("the line", |html| html.contains(EN.unsubscribe_gone))
        .await;
    assert!(app.act(is_closed));
}

/// Another chat opened from a notification closes the question; and the
/// menu bar changes nothing behind a dialog.
#[tokio::test(flavor = "multi_thread")]
async fn the_question_does_not_outlive_its_chat() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let (mut app, chat) = with_newsletter(&fake, LINK, true).await;
    ask(&app, &fake, chat);
    app.until_state("the question", |state| {
        let open = state.unsubscribing.peek();
        open.as_ref()
            .is_some_and(|open| matches!(open.step, UnsubscribeStep::Offered(_)))
    })
    .await;
    assert!(app.act(menu_commands::asks_something));
    app.act(|state| chats::open(state, anna));
    assert!(app.act(is_closed));
}

/// A request on its way can be neither cancelled nor sent twice, and what
/// came of it is told even over another chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_on_its_way_is_seen_through() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let (mut app, chat) = with_newsletter(&fake, LINK, true).await;
    fake.unsubscriber.hold(true);
    fake.unsubscriber
        .fail_with(CoreError::Network("silent".into()));
    ask(&app, &fake, chat);
    app.until("the question", |html| {
        dialog_of(html).contains("news.example")
    })
    .await;
    confirm(&app);
    app.until("the wait", |html| dialog_of(html).contains("aria-busy"))
        .await;
    confirm(&app);
    app.act(unsubscribe::cancel);
    app.act(|state| chats::open(state, anna));
    assert!(!app.act(is_closed));

    fake.unsubscriber.hold(false);
    let unanswered = (EN.unsubscribe_unanswered)("news.example");
    app.until("the outcome", |html| dialog_of(html).contains(&unanswered))
        .await;
    assert_eq!(fake.unsubscriber.asked(), [LINK]);
}
