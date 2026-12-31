//! The address a message goes out from, and the signature, over `FakeCore`
//! (ADR 0031).

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Account, Lock};
use pulse_core::ports::AccountRepo;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::addr;
use pulse_core::{ConversationId, CoreResult, EmailAddress};

use super::composer::{self, Change};
use super::harness::Harness;
use super::state::AppState;
use super::tests::open_with_composer;
use super::{lock, new_chat};
use crate::i18n::EN;

const ANNA: &str = "anna@pulse.example";
const WORK: &str = "me@work.example";
const SIGNATURE: &str = "Kind regards, me";

fn ok<T>(result: CoreResult<T>) -> T {
    result.unwrap_or_else(|error| panic!("{error:?}"))
}

/// The user also has the address `WORK`, and a signature.
async fn with_alias(fake: &FakeCore) {
    let account = Account {
        aliases: vec![addr(WORK)],
        signature: Some(SIGNATURE.into()),
        ..fake.world.account.clone()
    };
    ok(fake.world.store.update_account(&account).await);
}

/// The app with Anna's chat open and `text` written.
async fn writing(fake: &FakeCore, text: &str) -> (Harness, ConversationId) {
    let chat = fake.seed_incoming("m1@pulse.example", ANNA, "Hello", 1_000);
    let chat = chat.await;
    let mut app = Harness::running(fake, true);
    open_with_composer(&mut app, chat).await;
    app.act(|state| composer::apply(state, chat, Change::Text(text.into())));
    (app, chat)
}

fn has_from_line(html: &str) -> bool {
    html.contains(r#"class="composer-address""#)
}

fn has_signature(html: &str) -> bool {
    html.contains(r#"class="composer-signature""#)
}

/// Waits until the message can go out from `from`.
async fn ready_from(app: &mut Harness, from: &EmailAddress) {
    app.until_state("the sender", |state: AppState| {
        let chat = state.open_conversation();
        let how = chat.and_then(|chat| lock::goes_out(state, chat));
        how.is_some_and(|how| how.from == *from)
    })
    .await;
}

/// Sends what is written, and returns the address it went out from and
/// whether it was signed.
async fn sent(app: &mut Harness, fake: &FakeCore, chat: ConversationId) -> (EmailAddress, bool) {
    let env = app.env();
    app.act(|state| spawn(composer::send(env, chat, None, state, &EN)));
    app.until_state("the empty composer", |state: AppState| {
        let composer = state.composer.peek();
        composer.text.is_empty() && !composer.sending
    })
    .await;
    let page = ok(fake.core.conversation_page(chat, None, 1).await);
    let message = page[0].message.clone();
    let source = ok(fake.core.message_source(message.id).await);
    let signature = format!("Signature: {SIGNATURE}");
    let signed = String::from_utf8_lossy(&source).contains(&signature);
    (message.from.address, signed)
}

#[tokio::test(flavor = "multi_thread")]
async fn one_address_and_no_signature_show_nothing() {
    let fake = FakeCore::new().await;
    let (mut app, _) = writing(&fake, "Hi").await;
    let main = fake.world.account.address.clone();
    ready_from(&mut app, &main).await;
    let html = app.until("the composer", |html| html.contains("Hi")).await;
    assert!(!has_from_line(&html) && !has_signature(&html), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_goes_out_from_the_picked_address_and_signed_once() {
    let fake = FakeCore::new().await;
    with_alias(&fake).await;
    let (mut app, chat) = writing(&fake, "Hi").await;
    let html = app.until("the signature", has_signature).await;
    assert!(has_from_line(&html) && html.contains(SIGNATURE), "{html}");
    ready_from(&mut app, &fake.world.account.address.clone()).await;

    app.act(|state| composer::apply(state, chat, Change::From(addr(WORK))));
    assert!(app.act(|state| lock::goes_out(state, chat).is_none()));
    ready_from(&mut app, &addr(WORK)).await;
    let first = sent(&mut app, &fake, chat).await;
    assert_eq!(first, (addr(WORK), true));

    // The same address stays, without a second signature.
    app.act(|state| composer::apply(state, chat, Change::Text("And this".into())));
    app.until("no signature", |html| {
        html.contains("And this") && !has_signature(html)
    })
    .await;
    assert!(app.act(|state| state.composer.peek().from.is_none()));
    ready_from(&mut app, &addr(WORK)).await;
    assert_eq!(sent(&mut app, &fake, chat).await, (addr(WORK), false));
}

/// The stored draft has another address than the core would take. It loads
/// after the core was asked for the first time: that answer is not about it.
#[tokio::test(flavor = "multi_thread")]
async fn a_loaded_draft_waits_for_its_own_answer() {
    let fake = FakeCore::new().await;
    with_alias(&fake).await;
    let (mut app, chat) = writing(&fake, "Hi").await;
    ready_from(&mut app, &fake.world.account.address.clone()).await;
    app.act(|state| {
        let mut composer = state.composer;
        composer.write().from = Some(addr(WORK));
        assert!(lock::goes_out(state, chat).is_none());
    });
    ready_from(&mut app, &addr(WORK)).await;
    assert_eq!(sent(&mut app, &fake, chat).await.0, addr(WORK));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_signature_can_be_taken_off() {
    let fake = FakeCore::new().await;
    with_alias(&fake).await;
    let (mut app, chat) = writing(&fake, "Hi").await;
    app.until("the signature", has_signature).await;
    app.act(|state| composer::apply(state, chat, Change::Unsigned));
    app.until("no signature", |html| !has_signature(html)).await;
    assert!(!sent(&mut app, &fake, chat).await.1);
}

/// The key is for the main address: the user is told, and nothing goes out.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_lock_holds_back_another_address() {
    let fake = FakeCore::new().await;
    with_alias(&fake).await;
    ok(fake.core.enable_encryption(fake.world.account.id).await);
    fake.world.knows_key(ANNA, false).await;
    let (mut app, chat) = writing(&fake, "At noon").await;
    ok(fake.core.set_lock(chat, Lock::Closed).await);
    app.act(|state| composer::apply(state, chat, Change::From(addr(WORK))));
    app.until("the reason", |html| html.contains(EN.lock_other_address))
        .await;
    let env = app.env();
    app.act(|state| spawn(composer::send(env, chat, None, state, &EN)));
    app.run_for(std::time::Duration::from_millis(100)).await;
    let page = ok(fake.core.conversation_page(chat, None, 10).await);
    assert_eq!(page.len(), 1, "only Anna's own message");
}

/// The address picked in *New chat* reaches the composer of the chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_starts_from_the_picked_address() {
    let fake = FakeCore::new().await;
    with_alias(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| new_chat::open(state, String::new()));
    app.until("the choice", |html| html.contains(WORK)).await;
    let (env, account) = (app.env(), fake.world.account.id);
    app.act(|state| {
        let from = (account, Some(addr(WORK)));
        let busy = Signal::new(false);
        let whom = new_chat::Whom {
            address: ANNA.into(),
            name: None,
            this_address: true,
        };
        new_chat::start(&env, state, busy, from, whom, &EN);
    });
    ready_from(&mut app, &addr(WORK)).await;
    let chat = app.act(|state| state.open_conversation());
    let chat = chat.unwrap_or_else(|| panic!("a conversation is open"));
    app.act(|state| composer::apply(state, chat, Change::Text("Hi".into())));
    assert_eq!(sent(&mut app, &fake, chat).await.0, addr(WORK));
}
