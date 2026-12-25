//! Search inside a chat over `FakeCore` (plan U42).

use pulse_core::facade::Pulse;
use pulse_core::ports::{MessageRepo, SearchQuery};
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::{OWNER, batch, incoming};

use super::chat_search;
use super::chats;
use super::harness::Harness;
use super::search;
use crate::i18n::EN;

/// The hit list under the in-chat search field.
fn hits_of(html: &str) -> &str {
    html.split(r#"class="chat-search-hits""#)
        .nth(1)
        .and_then(|rest| rest.split("</ul>").next())
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn searching_in_a_chat_lists_only_its_messages() {
    let fake = FakeCore::new().await;
    let anna = fake
        .seed_incoming(
            "m1@pulse.example",
            "anna@pulse.example",
            "Lunch at noon with Anna",
            1_000,
        )
        .await;
    fake.seed_incoming(
        "m2@pulse.example",
        "boris@pulse.example",
        "Lunch on Friday with Boris",
        2_000,
    )
    .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, anna));
    app.until("the message", |html| html.contains("Lunch at noon"))
        .await;

    app.act(chat_search::open);
    app.act(|state| chat_search::set_text(state, "lunch".to_owned()));
    let html = app
        .until("the hits", |html| hits_of(html).contains("Lunch at noon"))
        .await;
    assert!(!hits_of(&html).contains("Boris"), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn choosing_a_hit_loads_older_pages_until_it_shows() {
    let fake = FakeCore::new().await;
    let chat = fake
        .seed_incoming(
            "m0@pulse.example",
            "anna@pulse.example",
            "The needle is here",
            1_000,
        )
        .await;
    for n in 1..120 {
        fake.seed_incoming(
            &format!("m{n}@pulse.example"),
            "anna@pulse.example",
            &format!("Message number {n}"),
            1_000 + n * 60_000,
        )
        .await;
    }
    let hits = fake
        .core
        .search(SearchQuery::new("needle").in_conversation(chat))
        .await;
    let oldest = hits.unwrap_or_else(|error| panic!("{error:?}"))[0].message_id;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, chat));
    let html = app
        .until("the newest page", |html| {
            html.contains("Message number 119")
        })
        .await;
    assert!(!html.contains("The needle is here"), "{html}");

    app.act(|state| chat_search::choose(state, oldest));
    let html = app
        .until("the oldest message", |html| {
            html.contains("The needle is here")
        })
        .await;
    let highlighted = html
        .split(r#"data-highlight="true""#)
        .nth(1)
        .unwrap_or_default();
    assert!(
        highlighted
            .split("</p>")
            .next()
            .is_some_and(|bubble| bubble.contains("The needle is here")),
        "{html}"
    );
    assert_eq!(
        html.matches(r#"data-highlight="true""#).count(),
        1,
        "{html}"
    );
}

/// A message more than twenty pages back is found in two goes, and the
/// first one says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_far_back_is_reached_by_choosing_it_again() {
    let fake = FakeCore::new().await;
    let anna = "anna@pulse.example";
    let account = fake.world.account.clone();
    let mail = (0..1_100_i64).map(|n| {
        let id = format!("m{n}@pulse.example");
        let mut message = incoming(&id, anna, &[OWNER], 1_000 + n);
        message.body_text = if n == 0 { "The needle" } else { "Hay" }.into();
        message
    });
    let mail = batch(&account, mail.collect(), None);
    fake.world
        .store
        .ingest(&mail)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let hits = fake.core.search(SearchQuery::new("needle")).await;
    let hit = hits.unwrap_or_else(|e| panic!("{e:?}")).remove(0);
    let mut app = Harness::running(&fake, true);
    app.act(|state| search::open(state, hit.conversation_id, hit.message_id));
    app.until("the notice", |html| html.contains(EN.message_further_back))
        .await;
    app.act(|state| chat_search::choose(state, hit.message_id));
    app.until("the message", |html| {
        html.contains(r#"data-highlight="true""#)
    })
    .await;
}
