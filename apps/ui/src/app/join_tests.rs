//! One person with several addresses, over `FakeCore` (ADR 0036).

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::Lock;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::{OWNER, addr};
use pulse_core::{ConversationId, CoreResult, EmailAddress};

use super::chat_actions_tests::list_of;
use super::composer::{self, Change, Owner};
use super::harness::Harness;
use super::new_chat::{self, NewChat, Whom};
use super::state::{AppState, Pane};
use super::tests::{draft_text, open_with_composer, type_text};
use super::{chat_actions, forward, join, lock, menu_commands};
use crate::i18n::EN;
use crate::view::chat_menu::ChatAction;
use crate::view::people::PersonRowView;

const WORK: &str = "anna@work.example";
const HOME: &str = "anna@home.example";

fn ok<T>(result: CoreResult<T>) -> T {
    result.unwrap_or_else(|error| panic!("{error:?}"))
}

/// Anna wrote from work, then from home: the chats, the first with its
/// account.
async fn two_addresses(fake: &FakeCore) -> (Owner, ConversationId) {
    let work = fake.seed_incoming("w@pulse.example", WORK, "From work", 1_000);
    let work = work.await;
    let home = fake.seed_incoming("h@pulse.example", HOME, "From home", 2_000);
    let home = home.await;
    ((work, fake.world.account.id), home)
}

/// The same, joined into the first chat.
async fn joined(fake: &FakeCore) -> Owner {
    let (work, _) = two_addresses(fake).await;
    ok(fake.core.join_addresses(addr(WORK), addr(HOME)).await);
    work
}

fn choose(app: &Harness, chat: ConversationId, action: ChatAction) {
    let pulse = app.env().pulse;
    app.act(|state| spawn(chat_actions::run(pulse, chat, action, state, &EN)));
}

/// *Merge with…* in the menu of `chat`, and home picked: up to the question.
async fn ask(app: &mut Harness, chat: ConversationId) -> String {
    choose(app, chat, ChatAction::Join);
    let html = app
        .until("the people", |html| offered(html).contains(HOME))
        .await;
    assert!(!offered(&html).contains(WORK), "with themselves: {html}");
    let home = PersonRowView::new(HOME.into(), None, Vec::new());
    app.act(|state| join::change(state, |open| open.other = Some(home)));
    app.until("the question", |html| html.contains("alertdialog"))
        .await
}

fn dialog(html: &str) -> &str {
    html.split(r#"class="dialog""#).nth(1).unwrap_or_default()
}

fn offered(html: &str) -> &str {
    html.split(r#"class="join-people""#)
        .nth(1)
        .unwrap_or_default()
}

fn agree(app: &Harness) {
    let env = app.env();
    app.act(|state| join::confirm(&env, state, &EN));
}

/// Waits until the message can go out to `to`.
async fn ready_to(app: &mut Harness, to: &str) {
    let to = addr(to);
    app.until_state("the receiver", |state: AppState| {
        let chat = state.open_conversation();
        let how = chat.and_then(|chat| lock::goes_out(state, chat));
        how.is_some_and(|how| how.to.as_ref() == Some(&to))
    })
    .await;
}

/// Sends what is written in `chat`; whom it went to.
async fn sent(app: &mut Harness, fake: &FakeCore, chat: ConversationId) -> Vec<EmailAddress> {
    let env = app.env();
    app.act(|state| spawn(composer::send(env, chat, None, state, &EN)));
    app.until_state("the empty composer", |state: AppState| {
        let composer = state.composer.peek();
        composer.text.is_empty() && !composer.sending
    })
    .await;
    let page = ok(fake.core.conversation_page(chat, None, 1).await);
    let to = page[0].message.to.iter();
    to.map(|mailbox| mailbox.address.clone()).collect()
}

/// Whom, then the question with every address; the chat then has the mail of
/// both, and what was typed.
#[tokio::test(flavor = "multi_thread")]
async fn two_chats_become_one_after_a_yes() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_addresses(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    type_text(&app, owner, "Half an answer");

    let html = ask(&mut app, owner.0).await;
    assert!(app.act(menu_commands::asks_something), "keys must wait");
    let question = dialog(&html);
    assert!(question.contains(WORK) && question.contains(HOME), "{html}");
    assert_eq!(ok(fake.core.people(String::new()).await).len(), 2);

    agree(&app);
    let html = app
        .until("one chat", |html| {
            html.contains("From home")
                && html.contains("From work")
                && !list_of(html).contains(HOME)
                && html.contains("Half an answer")
        })
        .await;
    assert_eq!(html.matches(r#"class="address-line""#).count(), 2, "{html}");
    app.until_core("the draft", || async {
        draft_text(&fake, owner.0).await.as_deref() == Some("Half an answer")
    })
    .await;
    // It can go on.
    type_text(&app, owner, "A whole answer");
    app.until("the text", |html| html.contains("A whole answer"))
        .await;
}

/// The question came from the list while the chat that goes away was open.
#[tokio::test(flavor = "multi_thread")]
async fn the_open_chat_that_went_away_goes_on_in_the_other() {
    let fake = FakeCore::new().await;
    let (work, home) = two_addresses(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, home).await;
    type_text(&app, (home, work.1), "For home");
    ask(&mut app, work.0).await;
    agree(&app);
    app.until_state("the chat that stays", |state: AppState| {
        state.open_conversation() == Some(work.0)
    })
    .await;
    app.until("what was typed", |html| html.contains("For home"))
        .await;
    ready_to(&mut app, HOME).await;
    assert_eq!(sent(&mut app, &fake, work.0).await, [addr(HOME)]);
}

/// Their messages lie between those that were loaded: none may be missing
/// without a way to it.
#[tokio::test(flavor = "multi_thread")]
async fn the_open_chat_shows_the_older_mail_of_the_other_address_too() {
    let fake = FakeCore::new().await;
    let (mut work, mut home) = (None, None);
    for n in 0..30_i64 {
        for (at, from, chat) in [(0, WORK, &mut work), (1, HOME, &mut home)] {
            let (id, text) = (format!("{n}-{from}"), format!("{from} {n:02}."));
            *chat = Some(fake.seed_incoming(&id, from, &text, n * 10 + at).await);
        }
    }
    let work = work.unwrap_or_else(|| panic!("seeded"));
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, work).await;
    app.until("the whole chat", |html| {
        html.contains(&format!("{WORK} 00."))
    })
    .await;
    ask(&mut app, work).await;
    agree(&app);
    let html = app
        .until("the newest page of both", |html| {
            html.contains(&format!("{HOME} 05.")) && html.contains(EN.show_earlier)
        })
        .await;
    assert!(!html.contains(&format!("{WORK} 04.")), "a gap: {html}");
}

/// *Cancel* in a forward goes back to the chat that stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_forward_from_the_chat_that_went_away_goes_back_to_the_other() {
    let fake = FakeCore::new().await;
    let (work, home) = two_addresses(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, home).await;
    let page = ok(fake.core.conversation_page(home, None, 1).await);
    let account = fake.world.account.clone();
    app.act(|state| forward::open(state, &page, page[0].message.id, &account, &EN));
    ask(&mut app, work.0).await;
    agree(&app);
    app.until_state("the chat to go back to", |state: AppState| {
        matches!(&*state.pane.peek(), Pane::Forward(forward) if forward.from == work.0)
    })
    .await;
}

/// A key belongs to an address: a closed lock holds back a message to the
/// one without, and says which that is.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_lock_looks_at_the_key_of_the_picked_address() {
    let fake = FakeCore::new().await;
    let owner = joined(&fake).await;
    ok(fake.core.enable_encryption(owner.1).await);
    fake.world.knows_key(HOME, false).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    type_text(&app, owner, "Secret");
    ok(fake.core.set_lock(owner.0, Lock::Closed).await);
    app.until_state("the closed lock", |state: AppState| {
        lock::is_closed(state, owner.0) && lock::goes_out(state, owner.0).is_some()
    })
    .await;
    app.act(|state| composer::apply(state, owner.0, Change::To(addr(WORK))));
    let reason = (EN.lock_no_key)(WORK, 0);
    app.until("the reason", |html| html.contains(&reason)).await;
    let env = app.env();
    app.act(|state| spawn(composer::send(env, owner.0, None, state, &EN)));
    app.run_for(std::time::Duration::from_millis(100)).await;
    let page = ok(fake.core.conversation_page(owner.0, None, 10).await);
    assert_eq!(page.len(), 2, "nothing went out");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_joins_nobody() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_addresses(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    ask(&mut app, owner.0).await;
    app.act(join::cancel);
    // Answered already: nothing is left to agree to.
    agree(&app);
    app.until("no question", |html| !html.contains("alertdialog"))
        .await;
    assert_eq!(ok(fake.core.people(String::new()).await).len(), 2);
}

/// "Notes to self" is not a person: no dialog, but a reason.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_address_is_refused_in_words() {
    let fake = FakeCore::new().await;
    let account = fake.world.account.id;
    let chat = ok(fake.core.start_chat(account, OWNER.into(), None).await);
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    choose(&app, chat, ChatAction::Join);
    app.until("the reason", |html| html.contains(EN.join_own_address))
        .await;
    app.act(|state: AppState| assert!(state.joining.peek().is_none()));
}

/// The answer goes to the address that wrote last, or that the user picks; a
/// reply goes to the one that wrote the message.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_goes_to_the_address_on_the_line() {
    let fake = FakeCore::new().await;
    let owner = joined(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    type_text(&app, owner, "Hi");
    ready_to(&mut app, HOME).await;
    let html = app.until("the text", |html| html.contains("Hi")).await;
    assert!(html.contains(r#"class="composer-address""#), "{html}");

    app.act(|state| composer::apply(state, owner.0, Change::To(addr(WORK))));
    let known = app.act(|state| lock::goes_out(state, owner.0).is_some());
    assert!(!known, "the lock was that of the other address");
    ready_to(&mut app, WORK).await;

    let page = ok(fake.core.conversation_page(owner.0, None, 10).await);
    let from_home = page[1].message.id;
    app.act(|state| composer::apply(state, owner.0, Change::Reply(from_home)));
    ready_to(&mut app, HOME).await;

    app.act(|state| composer::apply(state, owner.0, Change::To(addr(WORK))));
    ready_to(&mut app, WORK).await;
    assert_eq!(sent(&mut app, &fake, owner.0).await, [addr(WORK)]);
    app.act(|state| assert!(state.composer.peek().to.is_none()));
}

/// *New chat* with an address writes to that one; *Message* on the card
/// leaves it to the conversation.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_started_with_an_address_writes_to_it() {
    let fake = FakeCore::new().await;
    let (chat, account) = joined(&fake).await;
    let mut app = Harness::running(&fake, true);
    let env = app.env();
    let show_new_chat = |state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::NewChat(NewChat::default()));
    };
    let start = |state: AppState, this_address| {
        let whom = Whom {
            address: WORK.into(),
            name: None,
            this_address,
        };
        let busy = Signal::new(false);
        new_chat::start(&env, state, busy, (account, None), whom, &EN);
    };
    app.act(show_new_chat);
    app.act(|state| start(state, true));
    ready_to(&mut app, WORK).await;
    app.act(|state| assert_eq!(state.open_conversation(), Some(chat)));
    app.act(show_new_chat);
    app.until("new chat", |html| html.contains(EN.new_chat_hint))
        .await;
    app.act(|state| start(state, false));
    ready_to(&mut app, HOME).await;
}

/// The card has both addresses; *Separate* gives one its chat back.
#[tokio::test(flavor = "multi_thread")]
async fn the_card_separates_an_address() {
    let fake = FakeCore::new().await;
    joined(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::People);
    });
    let html = app
        .until("the card", |html| {
            html.contains(&(EN.separate_named)(WORK)) && html.contains(&(EN.separate_named)(HOME))
        })
        .await;
    assert_eq!(html.matches(r#"class="person-row""#).count(), 1, "{html}");
    let env = app.env();
    app.act(|state| join::separate(&env, state, HOME.into(), &EN));
    let html = app
        .until("two people", |html| {
            html.matches(r#"class="person-row""#).count() == 2
        })
        .await;
    assert!(!html.contains(&(EN.separate_named)(HOME)), "{html}");
}

/// Blocking and deleting go for every address: the question lists them.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_about_the_person_names_every_address() {
    let fake = FakeCore::new().await;
    let (chat, _) = joined(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, chat).await;
    let named = (EN.every_address)(&format!("{WORK}, {HOME}"));
    choose(&app, chat, ChatAction::Delete);
    app.until("the delete question", |html| html.contains(&named))
        .await;
    app.act(chat_actions::cancel_delete);
    app.until("no question", |html| !html.contains("alertdialog"))
        .await;
    choose(&app, chat, ChatAction::Block);
    app.until("the block question", |html| html.contains(&named))
        .await;
}
