//! Files dropped on a conversation or pasted into it, over `FakeCore`.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::html::{FileData, NativeFileData, bytes::Bytes};
use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;

use super::attach::attach;
use super::chats;
use super::env::{Paste, PastedFile};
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

/// Sends what the client does when the user pastes `files` into
/// `conversation`.
fn paste(app: &Harness, conversation: ConversationId, files: Vec<PastedFile>) -> bool {
    let conversation = conversation.to_string();
    app.env()
        .platform
        .pasted_files
        .send(Arc::new(Paste {
            conversation,
            files,
        }))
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
        !paste(&app, anna, vec![pasted("image.png", b"png")]),
        "no composer is open: nobody keeps the file"
    );
    app.act(|state| chats::open(state, anna));
    app.until_state("the draft loaded", |state| {
        state.composer.peek().is_for(anna)
    })
    .await;

    let two = vec![pasted("image.png", b"png"), pasted("Lease.pdf", b"%PDF")];
    assert!(paste(&app, anna, two));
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
    paste(
        &app,
        anna,
        vec![empty("film.mov", MAX_ATTACHMENT_BYTES + 1)],
    );
    app.until("too large", |html| {
        html.contains(&(EN.file_too_large)("film.mov"))
    })
    .await;
    paste(&app, anna, vec![empty("Photos", 96)]);
    app.until("unreadable", |html| {
        html.contains(&(EN.file_unreadable)("Photos"))
    })
    .await;
    app.act(|state| assert!(state.composer.peek().files.is_empty()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_pasted_into_another_chat_is_not_attached_here() {
    let fake = FakeCore::new().await;
    let ((anna, _), boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, boris));
    app.until_state("the draft loaded", |state| {
        state.composer.peek().is_for(boris)
    })
    .await;
    // Read only once the user had moved on.
    paste(&app, anna, vec![pasted("plan.pdf", b"%PDF")]);
    app.until("the refusal", |html| {
        html.contains(&(EN.file_not_attached)("plan.pdf"))
    })
    .await;
    app.act(|state| assert!(state.composer.peek().files.is_empty()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_comes_during_a_send_is_refused_aloud() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, anna));
    app.until_state("the draft loaded", |state| {
        state.composer.peek().is_for(anna)
    })
    .await;
    app.act(|state| {
        let mut composer = state.composer;
        composer.write().sending = true;
    });
    paste(&app, anna, vec![pasted("plan.pdf", b"%PDF")]);
    app.until("the refusal", |html| {
        html.contains(&(EN.file_not_attached)("plan.pdf"))
    })
    .await;
}

/// The startup disk as Finder drops it: a path without a file name.
struct StartupDisk;

type Reading<T> = Pin<Box<dyn Future<Output = Result<T, dioxus::CapturedError>> + 'static>>;

impl NativeFileData for StartupDisk {
    fn name(&self) -> String {
        panic!("dioxus-desktop unwraps the file name")
    }
    fn size(&self) -> u64 {
        0
    }
    fn last_modified(&self) -> u64 {
        0
    }
    fn path(&self) -> PathBuf {
        "/".into()
    }
    fn content_type(&self) -> Option<String> {
        None
    }
    fn read_bytes(&self) -> Reading<Bytes> {
        Box::pin(async { Err(dioxus::CapturedError::msg("a folder")) })
    }
    fn byte_stream(
        &self,
    ) -> Pin<
        Box<dyn futures_util::Stream<Item = Result<Bytes, dioxus::CapturedError>> + 'static + Send>,
    > {
        Box::pin(futures_util::stream::empty())
    }
    fn read_string(&self) -> Reading<String> {
        Box::pin(async { Err(dioxus::CapturedError::msg("a folder")) })
    }
    fn inner(&self) -> &dyn std::any::Any {
        self
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_startup_disk_can_be_dropped_without_harm() {
    let fake = FakeCore::new().await;
    let ((anna, account), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, anna));
    app.until_state("the draft loaded", |state| {
        state.composer.peek().is_for(anna)
    })
    .await;
    let env = app.env();
    app.act(|state| {
        let dropped = vec![FileData::new(StartupDisk)];
        spawn(attach(env, (anna, account), dropped, state, &EN));
    });
    app.until("unreadable", |html| {
        html.contains(&(EN.file_unreadable)("/"))
    })
    .await;
}
