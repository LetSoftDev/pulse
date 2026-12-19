//! *New chat* (P11) and *People* over `FakeCore` (plan U38).

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::ports::AccountRepo;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::account_at;

use super::harness::Harness;
use super::state::{AppState, Pane};
use super::{new_chat, people};
use crate::i18n::EN;
use crate::view::people::PersonRowView;

/// The app over `fake`, with the chat list shown.
async fn running(fake: &FakeCore) -> Harness {
    let mut app = Harness::running(fake, true);
    app.until("the chat list", |html| html.contains(EN.chats))
        .await;
    app
}

/// Anna wrote once: she is a contact, with a chat.
async fn anna_wrote(fake: &FakeCore) -> pulse_core::ConversationId {
    fake.seed_incoming(
        "m1@pulse.example",
        "anna@pulse.example",
        "Hi from Anna",
        1_000,
    )
    .await
}

/// Anna as the people list shows her.
fn anna() -> PersonRowView {
    PersonRowView {
        address: "anna@pulse.example".into(),
        name: None,
        title: "anna@pulse.example".into(),
        initial: "A".into(),
        tone: crate::view::chat_rows::AvatarTone::Accent,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn starting_a_chat_opens_it() {
    let fake = FakeCore::new().await;
    let mut app = running(&fake).await;
    app.act(|state| new_chat::open(state, String::new()));
    app.until("new chat", |html| html.contains(EN.new_chat_hint))
        .await;
    let (pulse, account) = (fake.core.clone(), fake.world.account.id);
    app.act(|state: AppState| {
        let busy = Signal::new(false);
        new_chat::start(
            pulse,
            state,
            busy,
            account,
            "lena@studio.example".into(),
            None,
            &EN,
        );
    });
    app.until_state("the new chat open", |state: AppState| {
        matches!(*state.pane.peek(), Pane::Conversation(_))
    })
    .await;
    let id = app.act(|state: AppState| state.open_conversation());
    let id = id.unwrap_or_else(|| panic!("a conversation is open"));
    let chat = fake.core.chat(id).await;
    let chat = chat.unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(chat.account_id, account);
    app.until("the chat in the list", |html| {
        html.contains("lena@studio.example")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn people_lists_contacts_and_opens_their_chat() {
    let fake = FakeCore::new().await;
    let id = anna_wrote(&fake).await;
    let mut app = running(&fake).await;
    app.act(|state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::People);
    });
    app.until("the people list", |html| {
        html.contains("person-row") && html.contains("anna@pulse.example")
    })
    .await;
    let pulse = fake.core.clone();
    let accounts = fake.core.accounts().await;
    let accounts = accounts.unwrap_or_else(|error| panic!("{error:?}"));
    app.act(|state: AppState| {
        let busy = Signal::new(false);
        people::choose(pulse, state, busy, &accounts, anna(), &EN);
    });
    app.until_state("Anna's chat open", |state: AppState| {
        state.open_conversation() == Some(id)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn with_two_accounts_new_chat_asks_which() {
    let fake = FakeCore::new().await;
    anna_wrote(&fake).await;
    let second = account_at("second@pulse.example");
    let inserted = fake.world.store.insert_account(&second).await;
    inserted.unwrap_or_else(|error| panic!("{error:?}"));
    let mut app = running(&fake).await;
    let pulse = fake.core.clone();
    let accounts = fake.core.accounts().await;
    let accounts = accounts.unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(accounts.len(), 2);
    app.act(|state: AppState| {
        let busy = Signal::new(false);
        people::choose(pulse, state, busy, &accounts, anna(), &EN);
    });
    let html = app
        .until("new chat with the account choice", |html| {
            html.contains(EN.from_account)
        })
        .await;
    assert!(
        html.contains(r#"value="anna@pulse.example""#),
        "the address is filled in: {html}"
    );
    assert!(html.contains("second@pulse.example"), "{html}");
    let pane = app.act(|state: AppState| state.pane.peek().clone());
    assert!(
        pane == Pane::NewChat {
            address: "anna@pulse.example".into()
        },
        "New chat with Anna's address"
    );
}
