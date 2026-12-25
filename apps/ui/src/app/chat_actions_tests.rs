//! The chat menu, the archive list and *Delete from server* over
//! `FakeCore` (plan U39, U40).

use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::model::{Category, FolderRole};
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::OWNER;

use super::chat_actions::{self, DeleteTarget};
use super::chats;
use super::composer::{Change, edit_draft};
use super::harness::Harness;
use super::state::Pane;
use super::tests::{open_with_composer, two_chats};
use crate::i18n::EN;
use crate::view::chat_menu::ChatAction;

/// The chat list column's HTML (the open pane may show a title too).
pub(super) fn list_of(html: &str) -> &str {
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
async fn a_pinned_chat_moves_up_and_a_muted_one_lights_no_dot() {
    let fake = FakeCore::new().await;
    let ((anna, _), boris) = two_chats(&fake).await;
    let core: std::sync::Arc<dyn Pulse> = fake.core.clone();
    let mut app = Harness::running(&fake, true);
    let first_is_pinned = |html: &str| {
        let list = list_of(html);
        let first = list.split(r#"class="chat-row""#).nth(1).unwrap_or_default();
        first.contains(EN.pinned)
    };
    let html = app
        .until("the dot", |html| html.contains(EN.unread_chats))
        .await;
    assert!(!first_is_pinned(&html), "{html}");

    let run = |chat, action| {
        let core = core.clone();
        app.act(move |state| {
            spawn(chat_actions::run(core, chat, action, state, &EN));
        });
    };
    run(anna, ChatAction::Pin);
    run(anna, ChatAction::Mute);
    run(boris, ChatAction::Mute);
    app.until("the pinned chat first, no dot", |html| {
        first_is_pinned(html) && !html.contains(EN.unread_chats)
    })
    .await;
    assert_eq!(core.chat(anna).await.unwrap().unread_count, 1);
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
async fn an_action_that_fails_without_its_chat_open_says_so_above_the_list() {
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
    let html = app
        .until("the banner", |html| {
            html.contains(r#"class="banner danger""#)
        })
        .await;
    assert!(list_of(&html).contains(EN.dismiss), "{html}");
    app.act(|state| assert!(state.notice.peek().is_none()));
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

    app.act(|state| chat_actions::ask_delete(state, DeleteTarget::Message(message)));
    let html = app
        .until("the question", |html| html.contains("alertdialog"))
        .await;
    assert!(html.contains(EN.delete_message_text), "{html}");
    app.act(chat_actions::cancel_delete);
    app.until("the question gone", |html| !html.contains("alertdialog"))
        .await;
    assert_eq!(fake.world.ids_on_server("INBOX"), ["d1@pulse.example"]);

    app.act(|state| chat_actions::ask_delete(state, DeleteTarget::Message(message)));
    app.until("the question", |html| html.contains("alertdialog"))
        .await;
    let env = app.env();
    app.act(|state| chat_actions::confirm_delete(&env, state, &EN));
    let html = app
        .until("the message gone", |html| {
            !html.contains("plan.pdf") && !html.contains("alertdialog")
        })
        .await;
    assert!(fake.world.ids_on_server("INBOX").is_empty(), "{html}");
    assert_eq!(fake.world.ids_on_server("Trash"), ["d1@pulse.example"]);
}

/// *Delete chat from server*: nothing happens before the answer; then the
/// chat, its mail and its unsaved draft are gone and the pane closes.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_chat_asks_then_closes_it() {
    let fake = FakeCore::new().await;
    fake.world
        .server
        .add_folder(OWNER, "Trash", Some(FolderRole::Trash));
    fake.world.save_folders().await;
    let (chat, _) = fake.seed_with_attachment("d1@pulse.example", b"%PDF").await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the message", |html| html.contains("plan.pdf"))
        .await;
    app.until_state("the draft", |state| state.composer.peek().is_for(chat))
        .await;
    let env = app.env();
    let account = fake.world.account.id;
    app.act(|state| {
        let change = Change::Text("Never mind".into());
        edit_draft(&env, (chat, account), state, change);
    });

    let core = fake.core.clone();
    app.act(|state| {
        spawn(chat_actions::run(
            core,
            chat,
            ChatAction::Delete,
            state,
            &EN,
        ))
    });
    let html = app
        .until("the question", |html| html.contains("alertdialog"))
        .await;
    assert!(html.contains(EN.delete_chat_title), "{html}");
    assert!(html.contains(EN.delete_chat_warning), "{html}");
    assert_eq!(fake.world.ids_on_server("INBOX"), ["d1@pulse.example"]);

    app.act(|state| chat_actions::confirm_delete(&env, state, &EN));
    app.until_state("the pane closed", |state| {
        *state.pane.peek() == Pane::Empty && state.delete_question.peek().is_none()
    })
    .await;
    let html = app
        .until("the chat gone", |html| {
            !list_of(html).contains("anna@pulse.example")
        })
        .await;
    assert!(!html.contains("alertdialog"), "{html}");
    assert_eq!(fake.world.ids_on_server("Trash"), ["d1@pulse.example"]);
    assert!(fake.core.chat(chat).await.is_err());
    assert!(env.drafts.pending_draft().is_none(), "nothing left to save");
    app.act(|state| assert!(state.notice.peek().is_none()));
}

/// The core refuses (here: no Trash): the chat stays open and the notice
/// line says why.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_that_cannot_be_deleted_says_why() {
    let fake = FakeCore::new().await;
    fake.world.save_folders().await;
    let (chat, _) = fake.seed_with_attachment("d1@pulse.example", b"%PDF").await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the message", |html| html.contains("plan.pdf"))
        .await;

    let env = app.env();
    app.act(|state| {
        chat_actions::ask_delete(state, DeleteTarget::Chat(chat));
        chat_actions::confirm_delete(&env, state, &EN);
    });
    let html = app
        .until("the reason", |html| html.contains(EN.delete_chat_refused))
        .await;
    assert!(html.contains("plan.pdf"), "{html}");
    assert!(!html.contains("alertdialog"), "{html}");
}

/// New mail that comes while the chat is being deleted keeps the chat:
/// it stays open and shows that mail.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_kept_by_new_mail_stays_open() {
    let fake = FakeCore::new().await;
    fake.world
        .server
        .add_folder(OWNER, "Trash", Some(FolderRole::Trash));
    fake.world.save_folders().await;
    let (chat, _) = fake.seed_with_attachment("d1@pulse.example", b"%PDF").await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the message", |html| html.contains("plan.pdf"))
        .await;

    let env = app.env();
    fake.world.sessions.hold(true);
    app.act(|state| {
        chat_actions::ask_delete(state, DeleteTarget::Chat(chat));
        chat_actions::confirm_delete(&env, state, &EN);
    });
    app.until("the wait", |html| html.contains(r#"aria-busy="true""#))
        .await;
    // The core has listed the chat's messages and waits for the server.
    app.run_for(Duration::from_millis(100)).await;
    fake.seed_incoming("d2@pulse.example", "anna@pulse.example", "One more", 3_000)
        .await;
    fake.world.sessions.hold(false);
    let html = app
        .until("only the new message", |html| {
            !html.contains("alertdialog") && !html.contains("plan.pdf")
        })
        .await;

    assert!(html.contains("One more"), "{html}");
    app.act(|state| assert_eq!(state.open_conversation(), Some(chat)));
}

/// *Mark as unread* closes the chat, which would otherwise read it again.
#[tokio::test(flavor = "multi_thread")]
async fn mark_as_unread_closes_the_chat_and_it_stays_unread() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna).await;
    app.until_core("read", || async { unread(&fake, anna).await == 0 })
        .await;

    let core = fake.core.clone();
    let action = ChatAction::MarkUnread;
    app.act(|state| spawn(chat_actions::run(core, anna, action, state, &EN)));

    app.until_state("closed", |state| state.open_conversation().is_none())
        .await;
    app.run_for(Duration::from_millis(100)).await;
    assert_eq!(unread(&fake, anna).await, 1);
}

/// Marked unread in another client while it is open here: Pulse leaves it
/// so, and *Mark as read* reads it; new mail is read as it arrives.
#[tokio::test(flavor = "multi_thread")]
async fn an_open_chat_marked_unread_elsewhere_stays_unread() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna).await;
    app.until_core("read", || async { unread(&fake, anna).await == 0 })
        .await;
    app.run_for(Duration::from_millis(100)).await;

    fake.core.mark_unread(anna).await.unwrap();
    app.run_for(Duration::from_millis(300)).await;
    assert_eq!(unread(&fake, anna).await, 1);

    let core = fake.core.clone();
    app.act(|state| {
        spawn(chat_actions::run(
            core,
            anna,
            ChatAction::MarkRead,
            state,
            &EN,
        ))
    });
    app.until_core("read", || async { unread(&fake, anna).await == 0 })
        .await;

    fake.core.mark_unread(anna).await.unwrap();
    app.run_for(Duration::from_millis(100)).await;
    assert_eq!(unread(&fake, anna).await, 1);
    fake.seed_incoming("new@pulse.example", "anna@pulse.example", "One more", 9_000)
        .await;
    app.until_core("the new mail read", || async {
        unread(&fake, anna).await == 0
    })
    .await;
}

async fn unread(fake: &FakeCore, chat: ConversationId) -> u32 {
    fake.core.chat(chat).await.unwrap().unread_count
}
