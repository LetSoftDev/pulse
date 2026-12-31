//! Blocking senders over `FakeCore` (ADR 0034).

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::ports::MessageRepo;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::{OWNER, addr, batch, incoming};
use pulse_core::{ConversationId, EmailAddress};

use super::blocked::Blocking;
use super::chat_actions_tests::list_of;
use super::harness::Harness;
use super::state::AppState;
use super::tests::{draft_text, open_with_composer, two_chats, type_text};
use super::{blocked, chat_actions, chats, menu_commands};
use crate::i18n::EN;
use crate::view::blocked::BlockOffer;
use crate::view::chat_menu::ChatAction;

const ANNA: &str = "anna@pulse.example";

fn choose(app: &Harness, fake: &FakeCore, chat: ConversationId, action: ChatAction) {
    let core = fake.core.clone();
    app.act(|state| spawn(chat_actions::run(core, chat, action, state, &EN)));
}

fn answer_block(app: &Harness, fake: &FakeCore) {
    let core = fake.core.clone();
    app.act(|state| blocked::confirm(core, state, &EN));
}

/// *Block sender…* on a message from Ben in `thread`, or *Unblock sender* if
/// they are `blocked`.
fn choose_in_message(app: &Harness, thread: ConversationId, blocked: bool) {
    let sender = addr("ben@pulse.example");
    let env = app.env();
    app.act(|state| {
        blocked::handler(&env, state, thread, &EN).call(BlockOffer { sender, blocked });
    });
}

/// Opens the question about `sender` in `chat`.
async fn ask(app: &mut Harness, chat: ConversationId, sender: &str) {
    let asked = Blocking {
        chat,
        sender: addr(sender),
        joined: Vec::new(),
        in_thread: false,
    };
    app.act(|state| blocked::ask(state, asked));
    app.until("the question", |html| html.contains("alertdialog"))
        .await;
}

async fn blocked_senders(fake: &FakeCore) -> Vec<EmailAddress> {
    fake.core.blocked_senders().await.unwrap()
}

/// The chat leaves the list and has no composer; what was typed there is
/// back with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_chat_leaves_the_list_and_comes_back() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let anna = owner.0;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna).await;
    type_text(&app, owner, "Half an answer");

    choose(&app, &fake, anna, ChatAction::Block);
    let html = app
        .until("the question", |html| html.contains("Block anna@"))
        .await;
    assert!(html.contains(EN.block_question_text), "{html}");
    assert!(app.act(menu_commands::asks_something), "keys must wait");
    assert!(blocked_senders(&fake).await.is_empty(), "not agreed yet");

    answer_block(&app, &fake);
    let html = app
        .until("the line in the chat", |html| {
            html.contains(EN.blocked_line) && !list_of(html).contains(ANNA)
        })
        .await;
    assert!(!html.contains("<textarea"), "{html}");
    assert!(!html.contains(&format!(">{}<", EN.reply)), "{html}");
    assert_eq!(blocked_senders(&fake).await, [addr(ANNA)]);
    app.until_core("the draft", || async {
        draft_text(&fake, anna).await.as_deref() == Some("Half an answer")
    })
    .await;

    app.act(|state| chats::show_archive(state, true));
    let html = app
        .until("the archive", |html| list_of(html).contains(ANNA))
        .await;
    assert!(list_of(&html).contains(EN.blocked), "{html}");
    app.act(|state| chats::show_archive(state, false));

    choose(&app, &fake, anna, ChatAction::Unblock);
    app.until("the composer", |html| {
        html.contains("Half an answer") && list_of(html).contains(ANNA)
    })
    .await;
    assert!(blocked_senders(&fake).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_blocks_nobody() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna).await;
    ask(&mut app, anna, ANNA).await;
    app.act(|state: AppState| {
        let mut question = state.blocking;
        question.set(None);
    });
    // Answered already: nothing is left to agree to.
    answer_block(&app, &fake);
    app.until("no question", |html| !html.contains("alertdialog"))
        .await;
    assert!(blocked_senders(&fake).await.is_empty());
}

/// It would hide "Notes to self": the core refuses, and the chat says why.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_address_is_refused_in_words() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna).await;
    ask(&mut app, anna, OWNER).await;
    answer_block(&app, &fake);
    app.until("the reason", |html| html.contains(EN.block_own_address))
        .await;
}

/// In a thread the messages of each person offer it; the thread stays while
/// somebody else writes there.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_offers_to_block_the_sender_of_a_message() {
    let fake = FakeCore::new().await;
    let from = |id: &str, from: &str, to: &str, date| {
        let mut mail = incoming(id, from, &[OWNER, to], date);
        mail.references = vec!["t1@pulse.example".into()];
        mail
    };
    let mails = vec![
        from("t1@pulse.example", ANNA, "ben@pulse.example", 1_000),
        from("t2@pulse.example", "ben@pulse.example", ANNA, 2_000),
    ];
    let mail = batch(&fake.world.account, mails, None);
    let thread = fake.world.store.ingest(&mail).await.unwrap().conversations[0];
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, thread).await;

    choose_in_message(&app, thread, false);
    let html = app
        .until("the question", |html| html.contains("alertdialog"))
        .await;
    assert!(html.contains(EN.block_in_thread_text), "{html}");
    answer_block(&app, &fake);
    app.until_core("Ben blocked", || async {
        blocked_senders(&fake).await == [addr("ben@pulse.example")]
    })
    .await;
    let html = app
        .until("the thread without the question", |html| {
            html.contains("<textarea") && !html.contains("alertdialog")
        })
        .await;
    assert!(!html.contains(EN.blocked_line), "{html}");
    assert!(!fake.core.chat(thread).await.unwrap().archived);

    choose_in_message(&app, thread, true);
    app.until_core("Ben unblocked", || async {
        blocked_senders(&fake).await.is_empty()
    })
    .await;
}

/// Settings list whom the user blocked; *Unblock* takes them off.
#[tokio::test(flavor = "multi_thread")]
async fn settings_list_the_blocked_senders() {
    let fake = FakeCore::new().await;
    two_chats(&fake).await;
    fake.core.block_sender(addr(ANNA)).await.unwrap();
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::switch_tab(state, crate::screens::Tab::Settings));
    app.until("the sender", |html| html.contains("Unblock anna@"))
        .await;
    let core = fake.core.clone();
    app.act(|state| blocked::unblock_in_settings(core, state, addr(ANNA), &EN));
    app.until("no group", |html| !html.contains(EN.blocked_title))
        .await;
    assert!(blocked_senders(&fake).await.is_empty());
}
