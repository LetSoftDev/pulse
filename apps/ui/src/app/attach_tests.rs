//! Files pasted into the message, over `FakeCore`.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;

use super::chats;
use super::env::PastedFile;
use super::harness::Harness;
use super::tests::two_chats;
use crate::i18n::EN;
use crate::view::files::MAX_ATTACHMENT_BYTES;

fn pasted(name: &str, content: &[u8]) -> PastedFile {
    PastedFile {
        name: name.into(),
        size: content.len() as u64,
        content: Some(content.to_vec()),
    }
}

/// Sends what the client does when the user pastes `files`.
fn paste(app: &Harness, files: Vec<PastedFile>) -> bool {
    app.env()
        .platform
        .pasted_files
        .send(Arc::new(files))
        .is_ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pasted_screenshot_is_attached_and_saved_with_the_draft() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.until("both chats", |html| html.contains("boris@pulse.example"))
        .await;
    assert!(
        !paste(&app, vec![pasted("image.png", b"png")]),
        "no composer is open: nobody keeps the file"
    );
    app.act(|state| chats::open(state, anna));
    app.until_state("the draft loaded", |state| {
        state.composer.peek().is_for(anna)
    })
    .await;

    let two = vec![pasted("image.png", b"png"), pasted("Lease.pdf", b"%PDF")];
    assert!(paste(&app, two));
    app.until("both cards", |html| {
        html.contains("Remove image.png") && html.contains("Remove Lease.pdf")
    })
    .await;
    app.until_core("the draft saved", || async {
        fake.core
            .draft(anna)
            .await
            .is_ok_and(|draft| draft.is_some_and(|draft| draft.attachments.len() == 2))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pasted_file_that_cannot_be_attached_says_why() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, anna));
    app.until_state("the draft loaded", |state| {
        state.composer.peek().is_for(anna)
    })
    .await;
    let empty = |name: &str, size| PastedFile {
        name: name.into(),
        size,
        content: None,
    };
    paste(&app, vec![empty("film.mov", MAX_ATTACHMENT_BYTES + 1)]);
    app.until("too large", |html| {
        html.contains(&(EN.file_too_large)("film.mov"))
    })
    .await;
    paste(&app, vec![empty("Photos", 96)]);
    app.until("unreadable", |html| {
        html.contains(&(EN.file_unreadable)("Photos"))
    })
    .await;
    app.act(|state| assert!(state.composer.peek().files.is_empty()));
}
