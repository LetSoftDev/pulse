//! The chat menu, the archive list and *Delete from server* over
//! `FakeCore` (plan U39, U40).

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Category, FolderRole};
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::OWNER;

use super::chat_actions;
use super::chats;
use super::harness::Harness;
use super::state::AppState;
use super::tests::two_chats;
use crate::i18n::EN;
use crate::view::chat_menu::ChatAction;

/// The chat list column's HTML (the open pane may show a title too).
fn list_of(html: &str) -> &str {
    html.split(r#"class="list""#)
        .nth(1)
        .and_then(|rest| rest.split("</section>").next())
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn archiving_moves_the_chat_to_the_archive_list() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.until("both chats", |html| html.contains("boris@pulse.example"))
        .await;
    let core = fake.core.clone();
    app.act(|state| {
        spawn(chat_actions::run(
            core,
            anna,
            ChatAction::Archive,
            state,
            &EN,
        ))
    });
    let html = app
        .until("anna archived", |html| {
            !list_of(html).contains("anna@pulse.example")
        })
        .await;
    assert!(list_of(&html).contains("boris@pulse.example"), "{html}");
    assert!(list_of(&html).contains(EN.show_archive), "{html}");

    app.act(|state| chats::show_archive(state, true));
    let html = app
        .until("the archive", |html| {
            list_of(html).contains("anna@pulse.example")
        })
        .await;
    assert!(!list_of(&html).contains("boris@pulse.example"), "{html}");
    assert!(list_of(&html).contains(EN.back_to_chats), "{html}");

    let core = fake.core.clone();
    app.act(|state| {
        spawn(chat_actions::run(
            core,
            anna,
            ChatAction::Unarchive,
            state,
            &EN,
        ))
    });
    app.until("the archive empty", |html| {
        list_of(html).contains(EN.archive_empty)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_to_newsletters_changes_the_category() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.until("both chats", |html| html.contains("anna@pulse.example"))
        .await;
    let core = fake.core.clone();
    let action = ChatAction::MoveTo(Category::Newsletter);
    app.act(|state| spawn(chat_actions::run(core, anna, action, state, &EN)));
    app.until("anna moved", |html| {
        !list_of(html).contains("anna@pulse.example")
    })
    .await;
    let chat = fake.core.chat(anna).await;
    let chat = chat.unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(chat.category, Category::Newsletter);
    assert!(chat.manual_category);

    let core = fake.core.clone();
    let action = ChatAction::SortAutomatically;
    app.act(|state| spawn(chat_actions::run(core, anna, action, state, &EN)));
    app.until("anna back", |html| {
        list_of(html).contains("anna@pulse.example")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_action_that_fails_says_so_on_the_notice_line() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    let core = fake.core.clone();
    let gone = pulse_core::ConversationId::new();
    app.act(|state| {
        spawn(chat_actions::run(
            core,
            gone,
            ChatAction::Archive,
            state,
            &EN,
        ))
    });
    app.until_state("the notice", |state: AppState| {
        state.notice.peek().is_some()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_from_server_asks_then_deletes() {
    let fake = FakeCore::new().await;
    fake.world
        .server
        .add_folder(OWNER, "Trash", Some(FolderRole::Trash));
    fake.world.save_folders().await;
    let (chat, _) = fake.seed_with_attachment("d1@pulse.example", b"%PDF").await;
    let page = fake.core.conversation_page(chat, None, 10).await;
    let message = page.unwrap_or_else(|error| panic!("{error:?}"))[0]
        .message
        .id;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the message", |html| html.contains("plan.pdf"))
        .await;

    app.act(|state| chat_actions::ask_delete(state, message));
    let html = app
        .until("the question", |html| html.contains("alertdialog"))
        .await;
    assert!(html.contains(EN.delete_message_text), "{html}");
    app.act(chat_actions::cancel_delete);
    app.until("the question gone", |html| !html.contains("alertdialog"))
        .await;
    assert_eq!(fake.world.ids_on_server("INBOX"), ["d1@pulse.example"]);

    app.act(|state| chat_actions::ask_delete(state, message));
    app.until("the question", |html| html.contains("alertdialog"))
        .await;
    let core = fake.core.clone();
    app.act(|state| chat_actions::confirm_delete(core, state, &EN));
    let html = app
        .until("the message gone", |html| {
            !html.contains("plan.pdf") && !html.contains("alertdialog")
        })
        .await;
    assert!(fake.world.ids_on_server("INBOX").is_empty(), "{html}");
    assert_eq!(fake.world.ids_on_server("Trash"), ["d1@pulse.example"]);
}
