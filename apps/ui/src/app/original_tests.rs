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
