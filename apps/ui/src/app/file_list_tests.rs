//! The *Files* tab over `FakeCore`.

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;
use pulse_core::views::FileQuery;

use super::harness::Harness;
use super::search;
use super::state::{AppState, Pane};
use crate::i18n::EN;

/// The tab lists the file of a chat, and shows it there.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_listed_and_shown_in_its_chat() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Files);
    });
    app.until("no files yet", |html| html.contains(EN.no_files))
        .await;
    let (chat, _) = fake.seed_with_attachment("f1@pulse.example", b"%PDF").await;
    let html = app
        .until("the file", |html| html.contains("person-files"))
        .await;
    assert!(html.contains(EN.show_in_chat), "{html}");
    assert!(!html.contains(EN.show_more), "{html}");
    let file = fake.core.files(all()).await.unwrap_or_default().remove(0);
    assert_eq!(file.conversation_id, chat);
    app.act(move |state| search::open(state, chat, file.message_id));
    app.until_state("its chat", move |state: AppState| {
        state.open_conversation() == Some(chat)
    })
    .await;
}

fn all() -> FileQuery {
    FileQuery {
        text: String::new(),
        kind: None,
        limit: 10,
    }
}
