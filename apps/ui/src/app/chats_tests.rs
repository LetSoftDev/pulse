//! What a click on a chat-list row opens, over `FakeCore`.

use pulse_core::testing::FakeCore;

use super::*;
use crate::app::chat_search;
use crate::app::harness::Harness;
use crate::app::original;

/// A row of the list opens the chat; one a search found, the message too,
/// also when an original covers it in the open chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_found_row_opens_its_message() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming("m1@pulse.example", "anna@pulse.example", "The needle", 1)
        .await;
    let app = Harness::running(&fake, true);
    let list = (Category::Chat, false);
    let load = async |text| {
        let listed = Listed::load(fake.core.clone(), list, SearchQuery::new(text)).await;
        listed.unwrap_or_else(|error| panic!("{error:?}"))
    };
    let (all, found) = (load("").await, load("needle").await);
    let highlighted = || {
        let chosen = app.act(|state| *state.highlight.peek());
        chosen.map(|chosen| chosen.message)
    };
    app.act(|state| all.open(state, id));
    assert_eq!(app.act(|state| state.open_conversation()), Some(id));
    assert_eq!(highlighted(), None);

    let message = fake.core.conversation_page(id, None, 1).await;
    let message = message.unwrap_or_else(|error| panic!("{error:?}"))[0]
        .message
        .id;
    app.act(|state| original::show(state, message));
    app.act(|state| found.open(state, id));
    assert_eq!(highlighted(), Some(message));
    assert!(app.act(|state| state.original.peek().is_none()));

    let first = app.act(|state| *state.highlight.peek());
    app.act(|state| chat_search::choose(state, message));
    let again = app.act(|state| *state.highlight.peek());
    assert!(first != again, "it scrolls there again");
}
