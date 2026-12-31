//! Reactions over `FakeCore` (ADR 0038).

use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Lock, SkinTone};
use pulse_core::ports::MessageRepo;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::{OWNER, addr, batch, incoming};
use pulse_core::{ConversationId, MessageId};

use super::harness::Harness;
use super::reactions;
use super::tests::{draft_text, open_with_composer, two_chats, type_text};
use crate::components::PickerPlace;
use crate::i18n::{EN, error_text};

const ANNA: &str = "anna@pulse.example";

fn react(app: &Harness, fake: &FakeCore, message: MessageId, emoji: &str) {
    let (core, put) = (fake.core.clone(), (message, emoji.to_owned()));
    app.act(|state| spawn(reactions::react(core, put, state, &EN)));
}

async fn first_message(fake: &FakeCore, chat: ConversationId) -> MessageId {
    fake.world.store.message_ids(chat).await.unwrap()[0]
}

/// What is being typed is not the reaction's business, either way.
#[tokio::test(flavor = "multi_thread")]
async fn a_reaction_shows_at_once_and_can_be_undone() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let chat = owner.0;
    let message = first_message(&fake, chat).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    type_text(&app, owner, "Half an answer");

    react(&app, &fake, message, "🎉");
    let html = app
        .until("the reaction", |html| html.contains("You reacted 🎉"))
        .await;
    assert!(html.contains("sends in 5 s"), "{html}");
    assert!(html.contains("Party popper: You. sending"), "{html}");
    app.until("its line in the list", |html| html.contains("You: 🎉 on “"))
        .await;

    let view = fake.core.conversation_page(chat, None, 1).await.unwrap();
    let job = view[0].reactions[0].outbox.as_ref().unwrap().id;
    let core = fake.core.clone();
    app.act(|state| spawn(reactions::cancel(core, job, state, &EN)));
    app.until("nothing on it", |html| !html.contains("🎉"))
        .await;
    app.until_state("the text is still there", |state| {
        state.composer.peek().text == "Half an answer"
    })
    .await;
    let draft = draft_text(&fake, chat).await.unwrap_or_default();
    assert!(!draft.contains("🎉"), "{draft}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_cannot_go_out_says_why() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let message = first_message(&fake, owner.0).await;
    let account = fake.world.account.id;
    fake.core.enable_encryption(account).await.unwrap();
    fake.core.set_lock(owner.0, Lock::Closed).await.unwrap();
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    react(&app, &fake, message, "🎉");
    let error = fake.core.react(message, "🎉".into()).await.unwrap_err();
    let why = error_text(&EN, &error).headline.to_owned();
    app.until("why", |html| html.contains(&why)).await;
    let page = fake.core.conversation_page(owner.0, None, 1).await.unwrap();
    assert_eq!(page[0].reactions, []);
}

/// What is loaded is read again, and not a page more each time.
#[tokio::test(flavor = "multi_thread")]
async fn new_messages_load_no_older_ones() {
    let fake = FakeCore::new().await;
    let mail = |n: i64| {
        let mut mail = incoming(&format!("{n}@x.example"), ANNA, &[OWNER], n * 1_000);
        mail.seen = true;
        mail
    };
    let mails = batch(&fake.world.account, (1..=120).map(mail).collect(), None);
    let chat = fake.world.store.ingest(&mails).await.unwrap().conversations[0];
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    for n in 121..=124 {
        fake.arrive(mail(n)).await;
        let new = format!("Body of {n}@x.example");
        app.until("the new one", |html| html.contains(&new)).await;
    }
    let html = app
        .until("the oldest", |html| html.contains("Body of 71@"))
        .await;
    assert!(!html.contains("Body of 70@"), "{html}");
    assert!(html.contains(EN.show_earlier), "{html}");
}

/// One that is not among the newest messages, but was loaded.
#[tokio::test(flavor = "multi_thread")]
async fn a_reaction_to_an_older_message_shows() {
    let fake = FakeCore::new().await;
    let mails = (1..=260).map(|n| {
        let mut mail = incoming(&format!("{n}@x.example"), ANNA, &[OWNER], n * 1_000);
        mail.seen = true;
        mail
    });
    let mails = batch(&fake.world.account, mails.collect(), None);
    let chat = fake.world.store.ingest(&mails).await.unwrap().conversations[0];
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    let oldest = first_message(&fake, chat).await;
    app.act(|state| {
        let mut highlight = state.highlight;
        highlight.set(Some(crate::view::chat_search::Highlight {
            message: oldest,
            turn: 1,
        }));
    });
    app.until("the oldest", |html| html.contains("Body of 1@x.example"))
        .await;
    fake.seed_reaction("r@x.example", ANNA, "1@x.example", "👀", 900_000)
        .await;
    app.until("the reaction", |html| html.contains("Eyes: anna@"))
        .await;
}

/// Nothing is unread, and still the other mail programs are told.
#[tokio::test(flavor = "multi_thread")]
async fn a_reaction_that_was_seen_is_marked_read() {
    let fake = FakeCore::new().await;
    let sent = incoming("m@x.example", OWNER, &[ANNA], 1_000);
    let chat = fake.arrive(sent).await;
    fake.seed_reaction("r@x.example", ANNA, "m@x.example", "👍", 2_000)
        .await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    let store = fake.world.store.clone();
    app.until_core("it is read", || async {
        let all = store.message_ids(chat).await.unwrap();
        let all = store.messages(&all).await.unwrap();
        let mut theirs = all.iter().filter(|m| m.from.address == addr(ANNA));
        theirs.all(|message| message.seen)
    })
    .await;
}

/// A second thought replaces the first one; the pill is gone with the time.
#[tokio::test(flavor = "multi_thread")]
async fn the_last_reaction_can_be_undone_until_it_goes() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let message = first_message(&fake, owner.0).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    react(&app, &fake, message, "🎉");
    app.until("the first", |html| html.contains("You reacted 🎉"))
        .await;
    react(&app, &fake, message, "👀");
    app.until("the second", |html| {
        html.contains("You reacted 👀") && !html.contains("Party popper: You")
    })
    .await;
    fake.world.clock.advance(Duration::from_secs(2));
    app.until("the time", |html| html.contains("sends in 3 s"))
        .await;
    fake.world.clock.advance(Duration::from_secs(3));
    let html = app
        .until("no pill", |html| !html.contains("undo-pill"))
        .await;
    assert!(html.contains("Eyes: You. sending"), "{html}");
}

/// What the user puts once is offered first the next time, in their skin tone.
#[tokio::test(flavor = "multi_thread")]
async fn all_emoji_know_what_was_used() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let message = first_message(&fake, owner.0).await;
    fake.core.react(message, "🦄".into()).await.unwrap();
    let mut settings = fake.core.settings().await.unwrap();
    settings.skin_tone = SkinTone::Dark;
    fake.core.update_settings(settings).await.unwrap();
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    app.act(|state| {
        let mut picking = state.picking_emoji;
        picking.set(Some((message, PickerPlace::default())));
    });
    let html = app.until("the dialog", |html| html.contains("👍🏿")).await;
    let first = html.split("emoji-grid").nth(1).unwrap_or_default();
    let place = |emoji: &str| first.find(emoji);
    assert!(place("🦄") < place("👍🏿"), "{first}");
    assert!(place("🦄").is_some(), "{first}");
}

/// Nothing else would close them, and an open dialog holds back the menu bar.
#[tokio::test(flavor = "multi_thread")]
async fn all_emoji_close_with_their_message() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let message = first_message(&fake, owner.0).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    app.act(|state| {
        let mut picking = state.picking_emoji;
        picking.set(Some((message, PickerPlace::default())));
    });
    app.until("the dialog", |html| html.contains("emoji-dialog"))
        .await;
    app.act(|state| {
        let mut picking = state.picking_emoji;
        picking.set(Some((pulse_core::MessageId::new(), PickerPlace::default())));
    });
    app.until_state("no dialog", |state| state.picking_emoji.peek().is_none())
        .await;
}

/// The menu they were opened from is gone, so the message field has the keys.
#[tokio::test(flavor = "multi_thread")]
async fn closing_all_emoji_leads_to_the_message_field() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    app.act(super::reactions::stop_picking);
    app.until_state("the field", |state| *state.composer_focus.peek() == 1)
        .await;
}
