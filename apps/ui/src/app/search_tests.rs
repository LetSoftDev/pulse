//! Search over every chat, over `FakeCore`.

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::ports::SearchQuery;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::mailbox;

use super::harness::Harness;
use super::search;
use crate::view::search_filters::FromFilter;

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
    app.act(|state| search::set_text(state, "needle".to_owned()));
    app.until("the message found", |html| {
        html.contains("The needle is here") && !html.contains("Message number 79")
    })
    .await;

    let query = SearchQuery::new("needle");
    let hits = fake.core.search(query).await;
    let hit = hits.unwrap_or_else(|error| panic!("{error:?}")).remove(0);
    app.act(|state| search::open(state, hit.conversation_id, hit.message_id));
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
    app.act(|state| search::set_text(state, "report".to_owned()));
    app.until("both chats", |html| {
        html.contains("Old report") && html.contains("New report")
    })
    .await;
}

/// The filters apply together with the text, say when they leave nothing,
/// and go with it.
#[tokio::test(flavor = "multi_thread")]
async fn filters_narrow_the_list_until_the_field_is_cleared() {
    let fake = FakeCore::new().await;
    let boris = "boris@pulse.example";
    fake.seed_incoming("a@pulse.example", "anna@pulse.example", "Report one", 1_000)
        .await;
    fake.seed_incoming("b@pulse.example", boris, "Report two", 2_000)
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| search::set_text(state, "report".to_owned()));
    let html = app
        .until("both senders to choose from", |html| {
            html.contains(r#"class="search-filters""#) && html.matches("</option>").count() == 9
        })
        .await;
    assert!(!html.contains("Reset filters"), "{html}");

    app.act(|state| {
        let mut filters = state.search_filters;
        filters.write().from = FromFilter::Sender(mailbox(boris, None));
    });
    app.until("only Boris", |html| {
        html.contains("Report two") && !html.contains("Report one")
    })
    .await;
    app.act(|state| {
        let mut filters = state.search_filters;
        filters.write().with_files = true;
    });
    app.until("nothing, and a way out", |html| {
        html.contains("Nothing found") && html.contains("Reset filters")
    })
    .await;

    app.act(|state| search::set_text(state, " ".to_owned()));
    app.act(|state| search::set_text(state, "report".to_owned()));
    app.until("both again", |html| {
        html.contains("Report one") && html.contains("Report two")
    })
    .await;
}

/// The starred messages of every chat without a word to look for, then
/// narrowed by one; without both the list is the usual one.
#[tokio::test(flavor = "multi_thread")]
async fn the_star_lists_the_chats_with_starred_messages() {
    let fake = FakeCore::new().await;
    let anna = "anna@pulse.example";
    let chat = fake
        .seed_incoming("a@pulse.example", anna, "The address", 1_000)
        .await;
    fake.seed_incoming("a2@pulse.example", anna, "See you", 2_000)
        .await;
    fake.seed_incoming("b@pulse.example", "boris@pulse.example", "Hello", 3_000)
        .await;
    let page = fake.core.conversation_page(chat, None, 9).await;
    let page = page.unwrap_or_else(|error| panic!("{error:?}"));
    let first = page[0].message.id;
    let mut app = Harness::running(&fake, true);
    app.until("the usual list", |html| {
        html.contains("See you") && html.contains("Hello")
    })
    .await;

    app.act(|state| search::set_starred(state, true));
    app.until("nothing yet", |html| html.contains("Nothing found"))
        .await;
    let starred = fake.core.set_starred(first, true).await;
    starred.unwrap_or_else(|error| panic!("{error:?}"));
    app.until("the starred message", |html| {
        html.contains("The address") && !html.contains("Hello")
    })
    .await;
    app.act(|state| search::set_text(state, "nowhere".to_owned()));
    app.until("nothing", |html| html.contains("Nothing found"))
        .await;
    app.act(|state| search::set_text(state, String::new()));
    app.until("the starred message again", |html| {
        html.contains("The address") && !html.contains("Hello")
    })
    .await;
    app.act(|state| {
        let mut filters = state.search_filters;
        filters.write().with_files = true;
        search::set_starred(state, false);
    });
    assert!(!app.act(|state| state.search_filters.peek().is_set()));
    app.until("the usual list again", |html| {
        html.contains("See you") && html.contains("Hello")
    })
    .await;
}
