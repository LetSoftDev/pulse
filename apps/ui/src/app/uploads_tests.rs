//! A message with a file on its way out, over the fake core.

use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::events::CoreEvent;
use pulse_core::facade::Pulse;
use pulse_core::model::OutboxState;
use pulse_core::ports::OutboxRepo;
use pulse_core::services::SendRequest;
use pulse_core::testing::{FakeCore, GetGate};
use pulse_core::{ConversationId, OutboxJobId};

use super::chats;
use super::composer::{Change, edit_draft};
use super::harness::Harness;
use super::state::Pane;
use super::take_back::take_back;
use crate::i18n::EN;

/// A chat in which `Signed.pdf` waits to be sent.
async fn waiting(fake: &FakeCore) -> (ConversationId, OutboxJobId) {
    let conversation = fake
        .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
        .await;
    let file = fake
        .core
        .attach_file(
            "Signed.pdf".into(),
            "application/pdf".into(),
            b"pdf".to_vec(),
        )
        .await
        .unwrap();
    let request = SendRequest {
        conversation,
        body_text: "Here it is".into(),
        bcc: Vec::new(),
        attachments: vec![file],
        reply_to: None,
        forward_of: None,
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    };
    let job = fake.core.send_message(request).await.unwrap();
    (conversation, job)
}

async fn start_sending(fake: &FakeCore, id: OutboxJobId) {
    let store = &fake.world.store;
    let mut job = store.outbox_job(id).await.unwrap();
    job.start_sending().unwrap();
    store.save_job(&job, OutboxState::Queued).await.unwrap();
}

/// What the × of the file card calls.
fn stop(app: &Harness, fake: &FakeCore, conversation: ConversationId, job: OutboxJobId) {
    let (env, account) = (app.env(), fake.world.account.id);
    app.act(|state| {
        spawn(take_back(env, (conversation, account), job, state, &EN));
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn the_bar_follows_the_send_and_a_late_cancel_says_so() {
    let fake = FakeCore::new().await;
    let (conversation, id) = waiting(&fake).await;
    start_sending(&fake, id).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, conversation));
    app.until("an empty bar", |html| html.contains(r#"aria-valuenow="0""#))
        .await;

    fake.world.events.publish(CoreEvent::OutboxProgress {
        job: id,
        sent: 2,
        total: 4,
    });
    let html = app
        .until("the bar", |html| html.contains("style=\"width: 33%\""))
        .await;
    assert!(html.contains(r#"aria-label="Cancel sending""#), "{html}");

    // The recording workers stop nothing: the core refuses.
    stop(&app, &fake, conversation, id);
    app.until("the notice", |html| html.contains(EN.too_late_to_cancel))
        .await;
    app.act(|state| {
        let composer = state.composer;
        assert!(composer.peek().may_save(conversation), "it can be used");
    });
}

/// Offline there is nothing to wait for: the message goes back into the
/// composer with its file.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_message_goes_back_to_the_composer() {
    let fake = FakeCore::new().await;
    let (conversation, id) = waiting(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, conversation));
    let html = app
        .until("the message", |html| html.contains("Cancel sending"))
        .await;
    assert!(!html.contains("progressbar"), "{html}");

    stop(&app, &fake, conversation, id);

    app.until("the draft", |html| {
        html.contains("Remove Signed.pdf") && !html.contains("Cancel sending")
    })
    .await;
}

/// The user's text and the message coming back, both in the stored draft.
async fn both_are_kept(app: &mut Harness, fake: &FakeCore, conversation: ConversationId) {
    app.run_for(Duration::from_millis(100)).await;
    let draft = fake.core.draft(conversation).await.unwrap().unwrap();
    assert!(draft.body_text.contains("Typed before"), "{draft:?}");
    assert!(draft.body_text.contains("Here it is"), "{draft:?}");
    assert_eq!(draft.attachments.len(), 1);
}

/// The chat with text in the composer, and × pressed: the core is still at
/// it, until the gate opens.
async fn taking_back(fake: &FakeCore) -> (Harness, ConversationId, GetGate) {
    let (conversation, id) = waiting(fake).await;
    let mut app = Harness::running(fake, true);
    app.act(|state| chats::open(state, conversation));
    app.until("the message", |html| html.contains("Cancel sending"))
        .await;
    type_text(&app, fake, conversation, "Typed before");
    let gate = fake.world.blobs.pause_gets();
    stop(&app, fake, conversation, id);
    app.until_state("the composer waits", |state| {
        let composer = state.composer;
        composer.peek().sending
    })
    .await;
    gate.parked().await;
    (app, conversation, gate)
}

fn type_text(app: &Harness, fake: &FakeCore, conversation: ConversationId, text: &str) {
    let (env, account) = (app.env(), fake.world.account.id);
    app.act(|state| {
        let change = Change::Text(text.into());
        edit_draft(&env, (conversation, account), state, change);
    });
}

/// The composer saved on leaving must not replace the draft the message
/// came back into: the message would be gone.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_chat_while_a_message_comes_back_loses_nothing() {
    let fake = FakeCore::new().await;
    let (mut app, conversation, gate) = taking_back(&fake).await;

    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Empty);
    });
    app.run_for(Duration::from_millis(50)).await;
    gate.release();
    both_are_kept(&mut app, &fake, conversation).await;

    // Coming back shows both.
    app.act(|state| chats::open(state, conversation));
    app.until("the draft", |html| {
        html.contains("Typed before") && html.contains("Remove Signed.pdf")
    })
    .await;
}

/// The same for the autosave of the last letters typed, and nothing can be
/// typed that would then be thrown away.
#[tokio::test(flavor = "multi_thread")]
async fn typing_waits_while_a_message_comes_back() {
    let fake = FakeCore::new().await;
    let (mut app, conversation, gate) = taking_back(&fake).await;

    type_text(&app, &fake, conversation, "Too early");
    app.act(|state| {
        let composer = state.composer;
        assert_eq!(composer.peek().text, "Typed before");
    });
    gate.release();
    app.until("the draft", |html| html.contains("Remove Signed.pdf"))
        .await;
    // Past the autosave of what was typed before.
    app.run_for(Duration::from_millis(900)).await;
    both_are_kept(&mut app, &fake, conversation).await;
    app.act(|state| {
        let composer = state.composer;
        assert!(composer.peek().may_save(conversation));
    });
}
