//! Removing an account from Settings over `FakeCore` (plan U35, I15).

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Category, OutboxState, ProviderKind};
use pulse_core::ports::OutboxRepo;
use pulse_core::services::SendRequest;
use pulse_core::testing::FakeCore;
use pulse_core::views::ChatListQuery;
use pulse_core::{AccountId, OutboxJobId, Timestamp};

use super::conversation;
use super::harness::Harness;
use super::removal;
use super::state::{AppState, Pane};
use crate::i18n::EN;

/// Anna's chat, and the account.
async fn one_chat(fake: &FakeCore) -> AccountId {
    fake.seed_incoming(
        "m1@pulse.example",
        "anna@pulse.example",
        "Hi from Anna",
        1_000,
    )
    .await;
    fake.world.account.id
}

/// A send in Anna's chat whose result was lost: it may or may not have
/// gone out.
async fn seed_uncertain_send(fake: &FakeCore) -> OutboxJobId {
    let anna = fake
        .core
        .chat_list(ChatListQuery::new(Category::Chat))
        .await;
    let conversation = anna.unwrap_or_else(|e| panic!("{e:?}"))[0].conversation_id;
    let job = fake
        .core
        .send_message(SendRequest {
            conversation,
            body_text: "Maybe sent".into(),
            bcc: Vec::new(),
            attachments: Vec::new(),
            reply_to: None,
            forward_of: None,
            encrypted: false,
            reveals_encrypted: false,
            draft_revision: None,
            send_at: None,
            from: None,
            to: None,
            unsigned: false,
        })
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));
    let store = &fake.world.store;
    let mut uncertain = store
        .outbox_job(job)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let steps = async {
        uncertain.start_sending().map_err(|e| format!("{e:?}"))?;
        store
            .save_job(&uncertain, OutboxState::Queued)
            .await
            .map_err(|e| format!("{e:?}"))?;
        uncertain
            .recover_interrupted(Timestamp::from_millis(3_000), ProviderKind::Generic)
            .map_err(|e| format!("{e:?}"))?;
        store
            .save_job(&uncertain, OutboxState::Sending)
            .await
            .map_err(|e| format!("{e:?}"))
    };
    steps.await.unwrap_or_else(|error| panic!("{error}"));
    job
}

/// The app over `fake` with Settings open.
async fn settings_open(fake: &FakeCore) -> Harness {
    let mut app = Harness::running(fake, true);
    app.until("the chat", |html| html.contains("anna@pulse.example"))
        .await;
    app.act(|state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until("settings", |html| html.contains("me@pulse.example"))
        .await;
    app
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_an_account_asks_first_and_warns_about_uncertain_sends() {
    let fake = FakeCore::new().await;
    let account = one_chat(&fake).await;
    seed_uncertain_send(&fake).await;
    let mut app = settings_open(&fake).await;
    let core = fake.core.clone();
    app.act(|state| {
        removal::ask(
            core,
            state,
            account,
            ("me@pulse.example".into(), false),
            &EN,
        )
    });
    let html = app
        .until("the question", |html| {
            html.contains(r#"role="alertdialog""#)
        })
        .await;
    assert!(html.contains("Remove me@pulse.example?"), "{html}");
    assert!(
        html.contains((EN.uncertain_sends_warning)(1).as_str()),
        "{html}"
    );
    // Nothing is removed until the user confirms.
    assert_eq!(fake.core.accounts().await.map(|a| a.len()).ok(), Some(1));
    app.act(|state| {
        let mut question = state.removal_question;
        question.set(None);
    });
    let html = app
        .until("the question gone", |html| !html.contains("alertdialog"))
        .await;
    assert!(html.contains("me@pulse.example"), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn confirming_removes_the_account_and_shows_progress() {
    let fake = FakeCore::new().await;
    let account = one_chat(&fake).await;
    let mut app = settings_open(&fake).await;
    let core = fake.core.clone();
    app.act(|state| {
        removal::ask(
            core,
            state,
            account,
            ("me@pulse.example".into(), false),
            &EN,
        )
    });
    app.until("the question", |html| {
        html.contains(r#"role="alertdialog""#)
    })
    .await;
    let core = fake.core.clone();
    let tracked = app.act(|state| {
        removal::confirm(core, state, &EN);
        state.removals.peek().iter().any(|r| r.account == account)
    });
    assert!(
        tracked,
        "the progress row is there before the removal starts"
    );
    app.until_core("the account gone", || async {
        fake.core
            .accounts()
            .await
            .is_ok_and(|accounts| accounts.is_empty())
    })
    .await;
    app.until_state("no progress row left", |state| {
        state.removals.peek().is_empty() && state.removal_question.peek().is_none()
    })
    .await;
    app.until("welcome", |html| html.contains(EN.connect_email))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_keychain_says_the_removal_finishes_later() {
    let fake = FakeCore::new().await;
    let account = one_chat(&fake).await;
    let mut app = settings_open(&fake).await;
    let core = fake.core.clone();
    app.act(|state| {
        removal::ask(
            core,
            state,
            account,
            ("me@pulse.example".into(), false),
            &EN,
        )
    });
    app.until("the question", |html| {
        html.contains(r#"role="alertdialog""#)
    })
    .await;
    fake.world.secrets.set_denied(true);
    let core = fake.core.clone();
    app.act(|state| removal::confirm(core, state, &EN));
    app.until_state("the notice", |state| {
        state.removals.peek().is_empty()
            && state.notice.peek().as_deref() == Some(EN.remove_finishes_later)
    })
    .await;
}

/// *It arrived* on an uncertain send: the question goes, nothing is sent.
#[tokio::test(flavor = "multi_thread")]
async fn an_uncertain_send_can_be_confirmed_in_the_chat() {
    let fake = FakeCore::new().await;
    one_chat(&fake).await;
    let job = seed_uncertain_send(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.until("the chat", |html| html.contains("anna@pulse.example"))
        .await;
    let chat = fake
        .core
        .chat_list(ChatListQuery::new(Category::Chat))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"))[0]
        .conversation_id;
    app.act(move |state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::Conversation(chat));
    });
    app.until("the problem", |html| html.contains(EN.status_unknown))
        .await;
    assert!(
        app.until("the button", |html| html.contains(EN.it_arrived))
            .await
            .contains(EN.send_again)
    );
    let core = fake.core.clone();
    app.act(|state| spawn(conversation::confirm(core, job, state, &EN)));
    app.until("the problem gone", |html| {
        html.contains("Maybe sent") && !html.contains(EN.status_unknown)
    })
    .await;
}
