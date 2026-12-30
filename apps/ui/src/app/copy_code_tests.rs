//! *Copy code* over `FakeCore`.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use dioxus::prelude::*;
use futures_util::FutureExt as _;
use pulse_core::MessageId;
use pulse_core::ports::MessageRepo;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::{OWNER, batch, incoming};

use super::copy_code::{Copied, copy_code};
use super::env::CopyText;
use super::harness::Harness;
use super::tests::open_with_composer;
use crate::i18n::EN;

#[tokio::test(flavor = "multi_thread")]
async fn a_message_with_a_code_offers_to_copy_it() {
    let fake = FakeCore::new().await;
    let mut mail = incoming("c1@x.example", "no-reply@x.example", &[OWNER], 1_000);
    mail.body_text = "Your sign-in code is 482913.".into();
    let mail = batch(&fake.world.account, vec![mail], None);
    let id = fake.world.store.ingest(&mail).await.unwrap().conversations[0];
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, id).await;
    app.until("the button", |html| html.contains("Copy code 482913"))
        .await;
    let clipboard = app.copied.lock().map(|texts| texts.len());
    assert_eq!(clipboard.ok(), Some(0), "nothing is copied by itself");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_is_copied_and_the_button_says_so_for_a_moment() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    let copy = app.env().platform.copy_text;
    let message = MessageId::new();
    let copied = app.act(|state| {
        let copied = Signal::new(Copied::default());
        let mut notice = state.notice;
        notice.set(Some(EN.copy_failed.to_owned()));
        copy_code(&copy, state, (message, "482913".into()), copied, &EN);
        copied
    });
    app.until_state("copied", |_| copied.peek().message == Some(message))
        .await;
    app.until_state("no failure any more", |state| state.notice.peek().is_none())
        .await;
    let clipboard = app.copied.lock().map(|texts| texts.clone());
    assert_eq!(clipboard.ok(), Some(vec!["482913".to_owned()]));
    app.until_state("over", |_| copied.peek().message.is_none())
        .await;
}

/// The moment of the first copy must not end that of the second.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_copy_has_a_moment_of_its_own() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    let copy = app.env().platform.copy_text;
    let message = MessageId::new();
    let press = |app: &Harness, copied| {
        app.act(|state| copy_code(&copy, state, (message, "482913".into()), copied, &EN));
    };
    let copied = app.act(|_| Signal::new(Copied::default()));
    press(&app, copied);
    app.run_for(Duration::from_millis(1_300)).await;
    press(&app, copied);
    app.run_for(Duration::from_millis(1_200)).await;
    assert_eq!(
        copied.peek().message,
        Some(message),
        "2.5 s after the first"
    );
    app.until_state("over", |_| copied.peek().message.is_none())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_that_cannot_be_copied_is_said() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    let copy: CopyText = Arc::new(|_| async { Err(io::ErrorKind::Other.into()) }.boxed());
    let copied = app.act(|state| {
        let copied = Signal::new(Copied::default());
        let code = (MessageId::new(), "482913".into());
        copy_code(&copy, state, code, copied, &EN);
        copied
    });
    app.until_state("the notice", |state| {
        state.notice.peek().as_deref() == Some(EN.copy_failed)
    })
    .await;
    assert!(copied.peek().message.is_none());
}
