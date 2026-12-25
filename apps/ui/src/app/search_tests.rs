//! Search over every chat, over `FakeCore`.

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::ports::SearchQuery;
use pulse_core::testing::FakeCore;

use super::harness::Harness;
use super::search;
use super::state::AppState;

/// What the user types in the field above the list.
fn type_text(text: &'static str) -> impl FnOnce(AppState) {
    move |state| {
        let mut search = state.search;
        search.set(text.to_owned());
    }
}

/// The message found is one page back, in a chat that is not open yet.
#[tokio::test(flavor = "multi_thread")]
async fn a_found_chat_shows_what_matched_and_opens_there() {
    let fake = FakeCore::new().await;
    let anna = "anna@pulse.example";
    fake.seed_incoming("m0@pulse.example", anna, "The needle is here", 1_000)
        .await;
    for n in 1..80 {
        let (id, text) = (format!("m{n}@pulse.example"), format!("Message number {n}"));
        fake.seed_incoming(&id, anna, &text, 1_000 + n * 60_000)
            .await;
    }
    let mut app = Harness::running(&fake, true);
    app.until("the last message in the list", |html| {
        html.contains("Message number 79")
    })
    .await;
    app.act(type_text("needle"));
    app.until("the message found", |html| {
        html.contains("The needle is here") && !html.contains("Message number 79")
    })
    .await;

    let query = SearchQuery::new("needle");
    let hits = fake.core.search(query).await;
    let hit = hits.unwrap_or_else(|error| panic!("{error:?}")).remove(0);
    app.act(|state| search::open(state, &hit));
    app.until("the message, marked in its chat", |html| {
        html.split(r#"data-highlight="true""#)
            .nth(1)
            .and_then(|bubble| bubble.split("</p>").next())
            .is_some_and(|bubble| bubble.contains("The needle is here"))
    })
    .await;
}

/// One chat full of matches does not push the others out of the list.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_full_of_matches_hides_no_other() {
    let fake = FakeCore::new().await;
    fake.seed_incoming("b@pulse.example", "boris@pulse.example", "Old report", 1)
        .await;
    for n in 0..=SearchQuery::DEFAULT_LIMIT {
        let id = format!("m{n}@pulse.example");
        let at = 1_000 + i64::from(n);
        fake.seed_incoming(&id, "anna@pulse.example", "New report", at)
            .await;
    }
    // The main list shows this one instead.
    let last = "Lunch on Friday";
    fake.seed_incoming("b2@pulse.example", "boris@pulse.example", last, 2)
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(type_text("report"));
    app.until("both chats", |html| {
        html.contains("Old report") && html.contains("New report")
    })
    .await;
}
