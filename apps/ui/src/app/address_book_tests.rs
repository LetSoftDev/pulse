//! The names and photos of the address book, over `FakeCore` (ADR 0037).

use std::time::Duration;

use pulse_core::Mailbox;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;

use super::super::harness::Harness;
use super::super::new_chat::Whom;
use super::super::state::Pane;
use super::super::{chats, new_chat};
use super::*;
use crate::i18n::EN;
use crate::preview::address_book::book;
use crate::preview::fixtures::address;
use crate::view::people::person_row;

const ANNA: &str = "anna@pulse.example";
const PHOTO: &str = "data:image/jpeg;base64,";

/// Anna wrote; the address book, which has a photo of her, calls her "Mum".
async fn mum() -> (FakeCore, pulse_core::ConversationId) {
    let fake = FakeCore::new().await;
    fake.address_book.add_with_photo("Mum", &[ANNA]);
    let chat = fake.seed_incoming("m1@pulse.example", ANNA, "Hi", 1_000);
    let chat = chat.await;
    (fake, chat)
}

fn turn(app: &Harness, on: bool) {
    let env = app.env();
    app.act(|state| switch(env, state, on));
}

fn show(app: &Harness, shown: Pane) {
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(shown);
    });
}

/// The user goes to another program and comes back.
async fn come_back(app: &mut Harness) {
    let mut focus = app.focus;
    app.act(|_| focus.set(false));
    app.run_for(Duration::from_millis(60)).await;
    app.act(|_| focus.set(true));
    app.run_for(Duration::from_millis(60)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_it_on_names_everybody_and_off_takes_it_back_at_once() {
    let (fake, chat) = mum().await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, chat));
    let html = app.until("the chat", |html| html.contains("Hi")).await;
    assert!(!html.contains("Mum") && !html.contains(PHOTO), "{html}");
    turn(&app, true);
    // The list and the header.
    let named = |html: &str| html.matches("Mum").count() >= 2 && html.matches(PHOTO).count() == 2;
    let html = app.until("the name and the photos", named).await;
    assert!(html.contains(ANNA), "the address stays: {html}");
    turn(&app, false);
    let html = app
        .until("the name in mail", |html| !html.contains("Mum"))
        .await;
    assert!(!html.contains(PHOTO), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_finds_people_who_never_wrote_and_people_lists_them_not() {
    let (fake, _) = mum().await;
    fake.address_book.add("Karl", &["karl@pulse.example"]);
    fake.show_contacts().await;
    // It was on when Pulse started.
    let mut app = Harness::running(&fake, true);
    app.act(|state| new_chat::open(state, String::new()));
    app.until("Karl", |html| {
        html.contains("Karl") && html.contains("karl@pulse.example")
    })
    .await;
    show(&app, Pane::People);
    let html = app
        .until("Mum's card", |html| html.contains("person-card"))
        .await;
    assert!(html.contains("Mum") && !html.contains("Karl"), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_says_where_to_allow_it_and_allowing_it_is_enough() {
    let (fake, _) = mum().await;
    fake.address_book.refuse(true);
    let mut app = Harness::running(&fake, true);
    show(&app, Pane::Settings);
    app.until("the switch", |html| html.contains(EN.show_contacts_about))
        .await;
    turn(&app, true);
    let html = app
        .until("the reason", |html| {
            html.contains("macOS does not let Pulse read")
        })
        .await;
    assert!(!html.contains("Mum"), "{html}");
    // In System Settings, and back within the minute.
    fake.address_book.refuse(false);
    come_back(&mut app).await;
    app.until("the name", |html| {
        html.contains("Mum") && html.contains(EN.show_contacts_about)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn coming_back_reads_the_book_again_but_not_every_time() {
    let (fake, _) = mum().await;
    fake.show_contacts().await;
    // Pulse starts without its window: the book is read all the same.
    let before = fake.address_book.reads();
    let mut app = Harness::running(&fake, false);
    app.until("the name", |html| html.contains("Mum")).await;
    app.run_for(Duration::from_millis(60)).await;
    assert_eq!(fake.address_book.reads(), before + 1);
    come_back(&mut app).await;
    assert_eq!(fake.address_book.reads(), before + 1, "within a minute");
    // The switch counts too: macOS asks there, and then the user comes back.
    turn(&app, true);
    come_back(&mut app).await;
    assert_eq!(fake.address_book.reads(), before + 2);
    fake.world.clock.advance(Duration::from_secs(61));
    come_back(&mut app).await;
    assert_eq!(fake.address_book.reads(), before + 3);
}

/// It would go out in `To`.
#[test]
fn a_chat_starts_with_the_name_from_mail() {
    let anna = |name: Option<&str>| Mailbox::new(address(ANNA), name.map(str::to_owned));
    let whom = |name| Whom::of(person_row(&anna(name), &book()), false);
    assert_eq!(whom(Some("A. Weber")).name.as_deref(), Some("A. Weber"));
    assert_eq!(whom(None).name, None);
}

/// Every place that names somebody knows a joined address.
#[tokio::test(flavor = "multi_thread")]
async fn a_joined_address_has_the_name_at_once() {
    let (fake, _) = mum().await;
    fake.seed_incoming("w@pulse.example", "anna@work.example", "From work", 2_000)
        .await;
    fake.show_contacts().await;
    let work = || fake.core.address_book();
    assert_eq!(work().name(&address("anna@work.example")), None);
    let (work_address, home) = (address("anna@work.example"), address(ANNA));
    let joined = fake.core.join_addresses(work_address, home).await;
    assert!(joined.is_ok());
    assert_eq!(work().name(&address("anna@work.example")), Some("Mum"));
    assert!(fake.core.separate_address(address(ANNA)).await.is_ok());
    assert_eq!(work().name(&address("anna@work.example")), None);
}

/// A program that sends mail may be in the book too.
#[tokio::test(flavor = "multi_thread")]
async fn a_service_with_a_name_from_the_book_shows_its_address() {
    let fake = FakeCore::new().await;
    fake.address_book.add("My shop", &["news@shop.example"]);
    fake.show_contacts().await;
    fake.seed_newsletter("n@shop.example", "<https://shop.example/out>", true)
        .await;
    let mut app = Harness::running(&fake, true);
    show(&app, Pane::People);
    let html = app
        .until("the service", |html| html.contains("service-name"))
        .await;
    let row = html.split("service-row").nth(1).unwrap_or_default();
    assert!(row.contains("My shop"), "{html}");
    assert!(row.contains("news@shop.example"), "{html}");
}
