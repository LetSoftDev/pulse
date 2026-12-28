//! *Reply* in a message's menu.

use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::MessageId;
use pulse_core::testing::FakeCore;

use super::composer;
use super::harness::Harness;
use super::tests::{open_with_composer, two_chats};
use crate::test_events::mount;

/// The menu had the keyboard focus and is gone: without a new place for it,
/// what the user types next would go nowhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_can_be_typed_at_once() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    let focused = mount(&app.dom);
    app.run_for(Duration::from_millis(50)).await;
    let before = focused.get();

    let (env, message) = (app.env(), MessageId::new());
    app.act(|state| composer::reply_to(&env, owner, state, message));

    app.act(|state| assert_eq!(state.composer.peek().reply_to, Some(message)));
    app.run_for(Duration::from_millis(100)).await;
    assert_eq!(focused.get(), before + 1);
}
