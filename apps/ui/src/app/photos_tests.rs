//! Photos in the open chat and in the composer, over the fake core.

use dioxus::prelude::*;
use pulse_core::Secret;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::OWNER;

use super::chats;
use super::harness::Harness;

/// What the fake codec's preview of `photo` becomes on the page.
const SHOWN: &str = "data:image/jpeg;base64,cGhvdG8=";

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_shows_in_its_message_without_being_asked_for() {
    let fake = FakeCore::new().await;
    let (id, _) = fake.seed_with_photo("p1@pulse.example", b"photo").await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));

    let html = app.until("the photo", |html| html.contains(SHOWN)).await;

    assert!(html.contains(r#"aria-label="Open sofa.jpg""#), "{html}");
    assert!(html.contains(r#"aria-label="Download sofa.jpg""#), "{html}");
    assert!(!html.contains("file-card"), "{html}");
}

/// Offline, the photo is a file; once the server is back and the chat
/// changes, it shows.
#[tokio::test(flavor = "multi_thread")]
async fn a_photo_that_could_not_be_had_is_asked_for_again() {
    let fake = FakeCore::new().await;
    let (id, _) = fake.seed_with_photo("p1@pulse.example", b"photo").await;
    fake.world.server.set_offline(true);
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    app.until("the file", |html| html.contains("file-card"))
        .await;

    fake.world.server.set_offline(false);
    app.act(|state| {
        let mut conversation = state.conversation;
        conversation += 1;
    });

    app.until("the photo", |html| html.contains(SHOWN)).await;
}

/// A refused sign-in is not repeated for every message: the account could
/// get locked. Photos already downloaded still show.
#[tokio::test(flavor = "multi_thread")]
async fn after_a_refused_sign_in_the_server_is_left_alone() {
    let fake = FakeCore::new().await;
    let (id, here) = fake.seed_with_photo("here@pulse.example", b"photo").await;
    fake.core.download_attachment(here).await.unwrap();
    for n in 0..20 {
        let message_id = format!("p{n}@pulse.example");
        fake.seed_with_photo(&message_id, b"photo elsewhere").await;
    }
    let server = &fake.world.server;
    server.add_user(OWNER, &Secret::from("changed".to_owned()));
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));

    app.until("the photos", |html| {
        html.contains(SHOWN) && html.matches(r#"class="file-card""#).count() == 20
    })
    .await;

    // Once, and again whenever the open chat is loaded anew.
    let refused = server.refused_logins();
    assert!((1..=5).contains(&refused), "{refused} refused sign-ins");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_added_to_the_draft_shows_on_its_card() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    app.until_state("the composer", |state| {
        let composer = state.composer;
        composer.peek().is_for(id)
    })
    .await;
    let file = fake
        .core
        .attach_file("sofa.jpg".into(), "image/jpeg".into(), b"photo".to_vec())
        .await
        .unwrap();
    app.act(|state| {
        let mut composer = state.composer;
        composer.write().files.push(file);
    });

    let html = app.until("the photo", |html| html.contains(SHOWN)).await;

    assert!(html.contains("file-card"), "{html}");
}
