//! A message with a file on its way out, over the fake core.

use dioxus::prelude::*;
use pulse_core::events::CoreEvent;
use pulse_core::facade::Pulse;
use pulse_core::model::OutboxState;
use pulse_core::ports::OutboxRepo;
use pulse_core::services::SendRequest;
use pulse_core::testing::FakeCore;
use pulse_core::{ConversationId, OutboxJobId};

use super::chats;
use super::conversation::edit;
use super::harness::Harness;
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
        draft_revision: None,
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
        spawn(edit(env, (conversation, account), job, state, &EN));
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
