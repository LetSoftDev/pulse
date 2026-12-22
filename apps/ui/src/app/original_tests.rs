//! *Show original* over `FakeCore` (plan U30). The fake codec escapes the
//! HTML and counts `<img` as remote images while they are blocked.

use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;
use pulse_core::{ConversationId, MessageId};

use super::chats;
use super::harness::Harness;
use super::original;
use crate::i18n::EN;

/// A chat with Anna holding one message with `html`; its conversation
/// and message.
async fn seeded(fake: &FakeCore, html: &str) -> (ConversationId, MessageId) {
    let chat = fake
        .seed_html(
            "h1@pulse.example",
            "anna@pulse.example",
            "Budget attached",
            html,
            1_000,
        )
        .await;
    let page = fake.core.conversation_page(chat, None, 1).await;
    let message = page.unwrap_or_else(|error| panic!("{error:?}"))[0]
        .message
        .id;
    (chat, message)
}

/// The app with `chat` open and the original of `message` shown.
async fn showing(fake: &FakeCore, chat: ConversationId, message: MessageId) -> Harness {
    let mut app = Harness::running(fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the message", |html| html.contains("Budget attached"))
        .await;
    app.act(|state| original::show(state, message));
    app
}

#[tokio::test(flavor = "multi_thread")]
async fn show_original_loads_the_cleaned_html() {
    let fake = FakeCore::new().await;
    let (chat, message) = seeded(&fake, "<p>Hi <b>Anna</b></p>").await;
    let mut app = showing(&fake, chat, message).await;

    let html = app
        .until("the frame", |html| html.contains("<iframe"))
        .await;
    // The core's (fake) cleaning escaped the tags; the srcdoc attribute
    // escapes them once more.
    assert!(html.contains("&#38;lt;b&#38;gt;Anna"), "{html}");
    assert!(html.contains(r#"sandbox="""#), "{html}");
    assert!(!html.contains(EN.load_remote_images), "{html}");
    // The conversation stays mounted underneath (its composer keeps
    // what was typed), hidden.
    assert!(html.contains(r#"class="conversation" hidden"#), "{html}");

    app.act(original::close);
    let html = app
        .until("the conversation", |html| !html.contains("<iframe"))
        .await;
    assert!(!html.contains(r#"class="conversation" hidden"#), "{html}");
    assert!(html.contains("Budget attached"), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn loading_remote_images_asks_the_core_again_with_allowed() {
    let fake = FakeCore::new().await;
    let html = r#"<p>Plan</p><img src="https://img.pulse.example/plan.png">"#;
    let (chat, message) = seeded(&fake, html).await;
    let mut app = showing(&fake, chat, message).await;
    let html = app
        .until("the note", |html| {
            html.contains("1 remote image isn’t shown.")
        })
        .await;
    assert!(html.contains(EN.load_remote_images), "{html}");
    assert!(!html.contains("img-src data: http: https:"), "{html}");

    app.act(original::load_images);
    let html = app
        .until("the images", |html| {
            html.contains("img-src data: http: https:")
        })
        .await;
    assert!(!html.contains("remote image isn’t shown"), "{html}");
    assert!(!html.contains(EN.load_remote_images), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_another_chat_closes_the_original() {
    let fake = FakeCore::new().await;
    let (chat, message) = seeded(&fake, "<p>Hi</p>").await;
    let other = fake
        .seed_incoming(
            "m2@pulse.example",
            "boris@pulse.example",
            "From Boris",
            2_000,
        )
        .await;
    let mut app = showing(&fake, chat, message).await;
    app.until("the frame", |html| html.contains("<iframe"))
        .await;

    app.act(|state| chats::open(state, other));
    let html = app
        .until("the other chat", |html| html.contains("From Boris"))
        .await;
    assert!(!html.contains("<iframe"), "{html}");
    app.act(|state| chats::open(state, chat));
    let html = app
        .until("the first chat", |html| html.contains("Budget attached"))
        .await;
    assert!(!html.contains("<iframe"), "{html}");
}

/// A message whose HTML shows one picture it carries and one it does not.
async fn seeded_pictures(fake: &FakeCore) -> (ConversationId, MessageId) {
    let html = r#"<img src="cid:plan@pulse.example"><img src="cid:gone@pulse.example">"#;
    fake.seed_with_pictures(
        "p1@pulse.example",
        "Budget attached",
        html,
        &["plan@pulse.example"],
    )
    .await
}

/// The pictures inside a message load on their own (they come from the
/// user's server, not the sender's); one it does not have is said.
#[tokio::test(flavor = "multi_thread")]
async fn the_messages_own_pictures_load_without_asking() {
    let fake = FakeCore::new().await;
    let (chat, message) = seeded_pictures(&fake).await;
    fake.world.sessions.hold(true);
    let mut app = showing(&fake, chat, message).await;

    // The original is there while its pictures are on their way.
    let html = app
        .until("the frame", |html| html.contains(EN.pictures_loading))
        .await;
    assert!(html.contains("cid:plan@pulse.example"), "{html}");
    assert!(!html.contains(EN.load_remote_images), "{html}");

    fake.world.sessions.hold(false);
    let html = app
        .until("the picture", |html| {
            html.contains("shown:plan@pulse.example")
        })
        .await;
    assert!(html.contains(&(EN.pictures_missing)(1)), "{html}");
    assert!(!html.contains(EN.pictures_loading), "{html}");
    assert_eq!(fake.world.sessions.runs(), 1, "fetched once");

    // Loading remote images keeps them, and does not fetch them again.
    app.act(original::load_images);
    let html = app
        .until("remote images", |html| {
            html.contains("img-src data: http: https:")
        })
        .await;
    assert!(html.contains("shown:plan@pulse.example"), "{html}");
    assert_eq!(fake.world.sessions.runs(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_that_did_not_load_can_be_tried_again() {
    let fake = FakeCore::new().await;
    let (chat, message) = seeded_pictures(&fake).await;
    fake.world.server.set_offline(true);
    let mut app = showing(&fake, chat, message).await;
    app.until("the note", |html| html.contains(EN.pictures_failed))
        .await;

    fake.world.server.set_offline(false);
    app.act(original::retry_pictures);
    let html = app
        .until("the picture", |html| {
            html.contains("shown:plan@pulse.example")
        })
        .await;
    assert!(!html.contains(EN.pictures_failed), "{html}");
}

/// Each message has its own pane state: the pictures of the first are not
/// taken for those of the second.
#[tokio::test(flavor = "multi_thread")]
async fn another_message_loads_its_own_pictures() {
    let fake = FakeCore::new().await;
    let (chat, message) = seeded_pictures(&fake).await;
    let html = r#"<img src="cid:other@pulse.example">"#;
    let (_, second) = fake
        .seed_with_pictures("p2@pulse.example", "Second", html, &["other@pulse.example"])
        .await;
    let mut app = showing(&fake, chat, message).await;
    app.until("the first", |html| {
        html.contains("shown:plan@pulse.example")
    })
    .await;

    app.act(|state| original::show(state, second));
    app.until("the second", |html| {
        html.contains("shown:other@pulse.example")
    })
    .await;
    assert_eq!(fake.world.sessions.runs(), 2);
}

/// Loading remote images while the pictures are on their way neither
/// loses them nor fetches them twice.
#[tokio::test(flavor = "multi_thread")]
async fn remote_images_can_be_loaded_while_pictures_are_fetched() {
    let fake = FakeCore::new().await;
    let (chat, message) = seeded_pictures(&fake).await;
    fake.world.sessions.hold(true);
    let mut app = showing(&fake, chat, message).await;
    app.until("the fetch", |html| html.contains(EN.pictures_loading))
        .await;

    app.act(original::load_images);
    app.until("remote images", |html| {
        html.contains("img-src data: http: https:")
    })
    .await;
    fake.world.sessions.hold(false);
    let html = app
        .until("the picture", |html| {
            html.contains("shown:plan@pulse.example")
        })
        .await;
    assert!(html.contains("img-src data: http: https:"), "{html}");
    assert_eq!(fake.world.sessions.runs(), 1);
}

/// Leaving during the fetch ends it; coming back starts a new one.
#[tokio::test(flavor = "multi_thread")]
async fn an_original_closed_during_the_fetch_can_be_opened_again() {
    let fake = FakeCore::new().await;
    let (chat, message) = seeded_pictures(&fake).await;
    fake.world.sessions.hold(true);
    let mut app = showing(&fake, chat, message).await;
    app.until("the fetch", |html| html.contains(EN.pictures_loading))
        .await;
    app.act(original::close);
    app.until("the conversation", |html| !html.contains("<iframe"))
        .await;

    fake.world.sessions.hold(false);
    app.act(|state| original::show(state, message));
    app.until("the picture", |html| {
        html.contains("shown:plan@pulse.example")
    })
    .await;
}
