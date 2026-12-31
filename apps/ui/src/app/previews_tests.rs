//! Invitations in the open chat, over the fake core. Photos are in
//! `photos_tests.rs`.

use std::io;
use std::sync::Arc;

use dioxus::prelude::*;
use futures_util::FutureExt as _;
use pulse_core::Secret;
use pulse_core::facade::Pulse;
use pulse_core::ports::MessageRepo;
use pulse_core::testing::fixtures::OWNER;
use pulse_core::testing::{FakeCore, meeting};

use super::chats;
use super::files;
use super::harness::Harness;
use crate::components::{FileRequest, FileState};
use crate::i18n::EN;

const BUTTON: &str = r#"aria-label="Open in calendar: Plan""#;

#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_shows_as_a_meeting_and_opens_as_pulse_wrote_it() {
    let fake = FakeCore::new().await;
    let plan = meeting("m1", 0, "Plan");
    let (id, file) = fake.seed_with_invitation("i1@pulse.example", &plan).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));

    let html = app.until("the meeting", |html| html.contains(BUTTON)).await;

    assert!(html.contains("7 Jan 2027, 14:00–15:00"), "{html}");
    assert!(!html.contains("invite.ics"), "{html}");
    assert!(app.opened.lock().is_ok_and(|opened| opened.is_empty()));

    let message = fake.world.store.attachment(file).await.unwrap().message_id;
    let env = app.env();
    app.act_in("ConversationContainer", |state| {
        let request = FileRequest::OpenMeeting(message, file);
        files::handler(&env, state, |_| None, &EN).call(request);
    });
    let opened = app.opened.clone();
    app.until_state("the meeting opened", |state| {
        state.files.peek().is_empty() && opened.lock().is_ok_and(|files| !files.is_empty())
    })
    .await;
    let opened = opened.lock().map(|files| files.clone()).unwrap();
    let copy = b"copy of meeting m1 0 Plan".to_vec();
    assert_eq!(opened, [("meeting".to_owned(), copy)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_app_that_does_not_open_is_said_on_the_card() {
    let fake = FakeCore::new().await;
    let plan = meeting("m1", 0, "Plan");
    let (id, file) = fake.seed_with_invitation("i1@pulse.example", &plan).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    app.until("the meeting", |html| html.contains(BUTTON)).await;
    let message = fake.world.store.attachment(file).await.unwrap().message_id;
    let mut env = app.env();
    env.platform.open_meeting = Arc::new(|_| async { Err(io::ErrorKind::Other.into()) }.boxed());
    app.act_in("ConversationContainer", |state| {
        let request = FileRequest::OpenMeeting(message, file);
        files::handler(&env, state, |_| None, &EN).call(request);
    });
    app.until_state("the failure", |state| {
        state.files.peek().get(&file) == Some(&FileState::Failed(EN.error_open.to_owned()))
    })
    .await;
    app.until("its text", |html| html.contains("meeting-failed"))
        .await;
}

/// Offline it is a file; once the server is back and the chat changes, a
/// meeting.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_that_could_not_be_had_is_asked_for_again() {
    let fake = FakeCore::new().await;
    let plan = meeting("m1", 0, "Plan");
    let (id, _) = fake.seed_with_invitation("i1@pulse.example", &plan).await;
    fake.world.server.set_offline(true);
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    app.until("the file", |html| html.contains("invite.ics"))
        .await;

    fake.world.server.set_offline(false);
    app.act(|state| {
        let mut conversation = state.conversation;
        conversation += 1;
    });

    app.until("the meeting", |html| html.contains(BUTTON)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_file_without_a_meeting_stays_a_file() {
    let fake = FakeCore::new().await;
    let (id, _) = fake
        .seed_with_invitation("i1@pulse.example", b"BEGIN:VCARD")
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    let html = app
        .until("the file", |html| html.contains("invite.ics"))
        .await;
    assert!(!html.contains("meeting-card"), "{html}");
}

/// Offline: the invitation of a message cannot be had, but its photo is here.
#[tokio::test(flavor = "multi_thread")]
async fn a_downloaded_photo_does_not_wait_for_an_invitation() {
    let fake = FakeCore::new().await;
    let plan = meeting("m1", 0, "Plan");
    let (id, photo) = fake
        .seed_with_photo_and_invitation("b1@pulse.example", b"photo", &plan)
        .await;
    fake.core.download_attachment(photo).await.unwrap();
    fake.world.server.set_offline(true);
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    let html = app
        .until("the photo", |html| html.contains("data:image/jpeg;base64,"))
        .await;
    assert!(html.contains("invite.ics"), "{html}");
}

/// As with photos: many refused sign-ins could get the account locked.
#[tokio::test(flavor = "multi_thread")]
async fn after_a_refused_sign_in_no_other_invitation_is_asked_for() {
    let fake = FakeCore::new().await;
    let mut chat = None;
    for n in 0..20 {
        let plan = meeting(&format!("m{n}"), 0, "Plan");
        let message_id = format!("i{n}@pulse.example");
        chat = Some(fake.seed_with_invitation(&message_id, &plan).await.0);
    }
    let server = &fake.world.server;
    server.add_user(OWNER, &Secret::from("changed".to_owned()));
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, chat.unwrap()));
    app.until("the files", |html| html.matches("file-card").count() >= 20)
        .await;
    app.run_for(std::time::Duration::from_millis(200)).await;
    let refused = server.refused_logins();
    assert!((1..=5).contains(&refused), "{refused} refused sign-ins");
}
