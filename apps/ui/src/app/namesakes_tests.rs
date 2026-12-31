//! Somebody writes from a new address under a known name, over `FakeCore`
//! (ADR 0039).

use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::{OWNER, addr, incoming, mailbox};

use super::harness::Harness;
use super::tests::open_with_composer;
use super::{join, namesakes};
use crate::i18n::EN;

const KNOWN: &str = "anna@work.example";
const NEW: &str = "x@other.example";

/// A letter from Anna Novak at `from`; its chat.
async fn letter(fake: &FakeCore, id: &str, from: &str) -> ConversationId {
    let mut message = incoming(id, from, &[OWNER], 1_000);
    message.from = mailbox(from, Some("Anna Novak"));
    fake.arrive(message).await
}

/// The user talks to Anna at work; the chat of the other Anna is open.
async fn warned() -> (Harness, String, ConversationId, FakeCore) {
    let fake = FakeCore::new().await;
    letter(&fake, "a1@pulse.example", KNOWN).await;
    let answer = incoming("a2@pulse.example", OWNER, &[KNOWN], 2_000);
    fake.arrive(answer).await;
    let chat = letter(&fake, "n1@pulse.example", NEW).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    let html = app.until("the warning", |html| html.contains(&line()));
    let html = html.await;
    (app, html, chat, fake)
}

/// The warning as the page has it.
fn line() -> String {
    (EN.new_address_line)(KNOWN, NEW)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_address_is_shown_in_the_chat_and_the_list_until_it_is_fine() {
    let (mut app, html, chat, _fake) = warned().await;
    assert!(html.contains(r#"class="chat-tag""#), "{html}");
    let env = app.env();
    app.act(|state| namesakes::confirm(&env, state, chat, addr(NEW), &EN));
    let html = app
        .until("no warning", |html| !html.contains(EN.new_address))
        .await;
    assert!(html.contains("composer"), "still there: {html}");
}

/// The question names both, and the chat goes on as the known one.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_person_is_merged_into_the_known_chat() {
    let (mut app, _, chat, fake) = warned().await;
    let env = app.env();
    app.act(|state| namesakes::same_person(&env, state, chat, addr(KNOWN), &EN));
    let html = app
        .until("the question", |html| html.contains("alertdialog"))
        .await;
    assert!(html.contains(&(EN.join_addresses)(&format!("{KNOWN}, {NEW}"))));
    app.act(|state| join::confirm(&env, state, &EN));
    app.until("one chat", |html| {
        !html.contains("alertdialog") && !html.contains(EN.new_address)
    })
    .await;
    let people = fake.core.people(String::new()).await.unwrap();
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].contact.address, addr(KNOWN));
    assert_eq!(people[0].joined, [addr(NEW)]);
}

/// Somebody who is only in the address book can be picked too.
#[tokio::test(flavor = "multi_thread")]
async fn somebody_in_the_address_book_never_wrote() {
    let fake = FakeCore::new().await;
    fake.address_book.add("Anna Novak", &[KNOWN]);
    let chat = letter(&fake, "n1@pulse.example", NEW).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    app.until("no warning", |html| !html.contains(EN.new_address))
        .await;
    fake.show_contacts().await;
    app.until("the warning", |html| html.contains(&line()))
        .await;
    let env = app.env();
    app.act(|state| namesakes::same_person(&env, state, chat, addr(KNOWN), &EN));
    app.until("the question", |html| html.contains("alertdialog"))
        .await;
    app.act(|state| join::confirm(&env, state, &EN));
    app.until("one chat", |html| {
        !html.contains("alertdialog") && !html.contains(EN.new_address)
    })
    .await;
}

/// The book can know the person by an address that is joined to another: the
/// question names all of them.
#[tokio::test(flavor = "multi_thread")]
async fn the_question_names_every_address_of_the_known_person() {
    const HOME: &str = "anna@home.example";
    let fake = FakeCore::new().await;
    fake.address_book.add("Anna Novak", &[HOME]);
    letter(&fake, "w1@pulse.example", KNOWN).await;
    letter(&fake, "h1@pulse.example", HOME).await;
    let joined = fake.core.join_addresses(addr(KNOWN), addr(HOME)).await;
    joined.unwrap();
    let chat = letter(&fake, "n1@pulse.example", NEW).await;
    fake.show_contacts().await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    let line = (EN.new_address_line)(HOME, NEW);
    app.until("the warning", |html| html.contains(&line)).await;
    let env = app.env();
    app.act(|state| namesakes::same_person(&env, state, chat, addr(HOME), &EN));
    let html = app
        .until("the question", |html| html.contains("alertdialog"))
        .await;
    let question = html.split("alertdialog").nth(1).unwrap_or_default();
    for address in [KNOWN, HOME, NEW] {
        assert!(question.contains(address), "{address}: {question}");
    }
}
