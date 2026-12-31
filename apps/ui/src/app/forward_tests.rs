//! *Forward…* over `FakeCore`.

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Account, Category};
use pulse_core::ports::AccountRepo;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::addr;
use pulse_core::views::ChatListQuery;
use pulse_core::{AccountId, ConversationId, MessageId};

use super::chats;
use super::forward::{self, Forward};
use super::harness::Harness;
use super::state::{AppState, Pane};
use crate::i18n::EN;

const BORIS: &str = "boris@pulse.example";

/// The forward in the open pane.
fn shown(state: AppState) -> Forward {
    match &*state.pane.peek() {
        Pane::Forward(forward) => (**forward).clone(),
        _ => panic!("the forward pane is not open"),
    }
}

/// Opens the forward pane for the newest message of `chat`.
async fn open(app: &Harness, fake: &FakeCore, chat: ConversationId) -> Forward {
    let page = fake.core.conversation_page(chat, None, 1).await;
    let page = page.unwrap_or_else(|error| panic!("{error:?}"));
    let account = fake.world.store.account(fake.world.account.id).await;
    let account = account.unwrap_or_else(|error| panic!("{error:?}"));
    app.act(|state| {
        forward::open(state, &page, page[0].message.id, &account);
        shown(state)
    })
}

/// The app with Anna's message (it has `plan.pdf`) in the forward pane,
/// filled in for Boris.
async fn forwarding(fake: &FakeCore, text: &str) -> (Harness, ConversationId, Forward) {
    let (anna, _) = fake.seed_with_attachment("f1@pulse.example", b"%PDF").await;
    let mut app = Harness::running(fake, true);
    app.act(|state| chats::open(state, anna));
    app.until("the message", |html| html.contains("plan.pdf"))
        .await;
    let forward = open(&app, fake, anna).await;
    app.until("the pane", |html| html.contains(EN.forward_title))
        .await;
    let filled = Forward {
        to: BORIS.into(),
        text: text.into(),
        ..forward
    };
    (app, anna, filled)
}

/// How many chats in the list have no message.
async fn empty_chats(fake: &FakeCore) -> usize {
    let list = fake
        .core
        .chat_list(ChatListQuery::new(Category::Chat))
        .await;
    let list = list.unwrap_or_else(|error| panic!("{error:?}"));
    list.iter().filter(|chat| chat.preview.is_none()).count()
}

/// What the chat with Boris holds: text and file names.
async fn boris_got(fake: &FakeCore) -> Vec<(String, Vec<String>)> {
    let account = fake.world.account.id;
    let chat = fake.core.start_chat(account, BORIS.into(), None).await;
    let chat = chat.unwrap_or_else(|error| panic!("{error:?}"));
    let page = fake.core.conversation_page(chat, None, 10).await;
    page.unwrap_or_else(|error| panic!("{error:?}"))
        .into_iter()
        .map(|view| {
            let files = view.message.attachments.into_iter();
            let names = files.map(|file| file.meta.file_name).collect();
            (view.message.body_text, names)
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pane_says_what_goes_along_and_sends_only_by_its_button() {
    let fake = FakeCore::new().await;
    let (mut app, _, forward) = forwarding(&fake, "").await;
    let html = app.until("the quote", |html| html.contains("quote")).await;
    assert!(html.contains(EN.forward_files), "{html}");
    assert!(html.contains(EN.forward_plain), "{html}");
    assert!(html.contains(forward.quoted.from.display_name()), "{html}");
    // Enter in the address field must not send to a half-typed address.
    assert!(!html.contains("type=\"submit\""), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forward_is_sent_with_its_files_and_opens_the_chat() {
    let fake = FakeCore::new().await;
    let (mut app, _, filled) = forwarding(&fake, "For you").await;
    let core = fake.core.clone();
    app.act(|state| forward::send(core, state, filled, &EN));
    let html = app
        .until("the chat with Boris", |html| html.contains("For you"))
        .await;
    assert!(!html.contains(EN.forward_title), "{html}");
    let got = boris_got(&fake).await;
    assert_eq!(got, [("For you".to_owned(), vec!["plan.pdf".to_owned()])]);
}

/// The pane offers the user's addresses (ADR 0031); the forward goes out
/// from the one picked there.
#[tokio::test(flavor = "multi_thread")]
async fn a_forward_goes_out_from_the_picked_address() {
    let fake = FakeCore::new().await;
    let work = addr("me@work.example");
    let account = Account {
        aliases: vec![work.clone()],
        ..fake.world.account.clone()
    };
    let changed = fake.world.store.update_account(&account).await;
    changed.unwrap_or_else(|error| panic!("{error:?}"));
    let (mut app, _, filled) = forwarding(&fake, "For you").await;
    assert!(filled.sender == account.address, "it came to the main one");
    app.until("the choice", |html| html.contains(work.as_str()))
        .await;
    let picked = Forward {
        sender: work.clone(),
        ..filled
    };
    let core = fake.core.clone();
    app.act(|state| forward::send(core, state, picked, &EN));
    app.until_state("the chat with Boris", |state| {
        matches!(*state.pane.peek(), Pane::Conversation(_))
    })
    .await;
    let chat = app.act(|state| state.open_conversation());
    let chat = chat.unwrap_or_else(|| panic!("a conversation is open"));
    let page = fake.core.conversation_page(chat, None, 1).await;
    let page = page.unwrap_or_else(|error| panic!("{error:?}"));
    assert!(page[0].message.from.address == work);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forward_that_fails_stays_open_and_leaves_no_empty_chat() {
    let fake = FakeCore::new().await;
    let (mut app, _, filled) = forwarding(&fake, "").await;
    fake.world.server.set_offline(true);
    let core = fake.core.clone();
    app.act(|state| forward::send(core, state, filled, &EN));
    app.until_state("the notice", |state| state.notice.peek().is_some())
        .await;
    let html = app
        .until("the notice line", |html| html.contains("class=\"notice\""))
        .await;
    assert!(html.contains(EN.forward_title), "{html}");
    assert_eq!(empty_chats(&fake).await, 0);
    // The count does see an empty chat: this starts one.
    assert!(boris_got(&fake).await.is_empty());
    assert_eq!(empty_chats(&fake).await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forward_that_fails_out_of_sight_waits_as_a_banner() {
    let fake = FakeCore::new().await;
    let (mut app, anna, filled) = forwarding(&fake, "For you").await;
    fake.world.server.set_offline(true);
    let core = fake.core.clone();
    app.act(|state| {
        forward::send(core, state, filled.clone(), &EN);
        chats::open(state, anna);
    });
    let banner = (EN.forward_failed)(BORIS);
    app.until("the banner", |html| html.contains(&banner)).await;
    app.act(|state| {
        assert!(state.notice.peek().is_none(), "not in Anna's chat");
        forward::reopen(state, filled.opening);
        let again = shown(state);
        assert_eq!((again.to.as_str(), again.text.as_str()), (BORIS, "For you"));
        assert!(state.notice.peek().is_some(), "the pane says why");
    });
    let html = app
        .until("the pane again", |html| html.contains(EN.forward_title))
        .await;
    assert!(html.contains(BORIS), "{html}");
    assert!(!html.contains(&banner), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_forward_leaves_a_newer_pane_of_the_same_message_alone() {
    let fake = FakeCore::new().await;
    let (mut app, anna, filled) = forwarding(&fake, "First").await;
    let core = fake.core.clone();
    app.act(|state| {
        forward::send(core, state, filled, &EN);
        chats::open(state, anna);
    });
    let second = open(&app, &fake, anna).await;
    app.until_state("the first one sent", |state| {
        !state.forwards.peek().is_sending(second.message, BORIS)
    })
    .await;
    let still = app.act(|state| shown(state).opening);
    assert_eq!(still, second.opening);
    assert_eq!(boris_got(&fake).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_forward_is_not_sent_twice() {
    let fake = FakeCore::new().await;
    let (mut app, anna, filled) = forwarding(&fake, "Once").await;
    let core = fake.core.clone();
    app.act(|state| {
        forward::send(core.clone(), state, filled.clone(), &EN);
        chats::open(state, anna);
    });
    let again = open(&app, &fake, anna).await;
    let again = Forward {
        opening: again.opening,
        ..filled
    };
    app.act(|state| {
        assert!(state.forwards.peek().is_sending(again.message, BORIS));
        forward::send(core, state, again.clone(), &EN);
    });
    app.until_state("nothing being sent", |state| {
        !state.forwards.peek().is_sending(again.message, BORIS)
    })
    .await;
    assert_eq!(boris_got(&fake).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_not_on_the_page_opens_nothing() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| forward::open(state, &[], MessageId::new(), &fake.world.account));
    app.until_state("nothing open", |state| *state.pane.peek() == Pane::Empty)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dismissed_banner_goes_away() {
    let fake = FakeCore::new().await;
    let (mut app, anna, filled) = forwarding(&fake, "").await;
    fake.world.server.set_offline(true);
    let (core, opening) = (fake.core.clone(), filled.opening);
    app.act(|state| {
        forward::send(core, state, filled, &EN);
        chats::open(state, anna);
    });
    let banner = (EN.forward_failed)(BORIS);
    app.until("the banner", |html| html.contains(&banner)).await;
    app.act(|state| forward::dismiss(state, opening));
    app.until("no banner", |html| !html.contains(&banner)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_forward_of_a_removed_account_has_no_banner() {
    let fake = FakeCore::new().await;
    let (mut app, anna, filled) = forwarding(&fake, "").await;
    let removed = Forward {
        account: AccountId::new(),
        ..filled
    };
    let (core, opening, message) = (fake.core.clone(), removed.opening, removed.message);
    app.act(|state| {
        forward::send(core, state, removed, &EN);
        chats::open(state, anna);
    });
    app.until_state("the failure", |state| {
        !state.forwards.peek().is_sending(message, BORIS)
    })
    .await;
    let html = app
        .until("the chat", |html| html.contains("plan.pdf"))
        .await;
    assert!(!html.contains(&(EN.forward_failed)(BORIS)), "{html}");
    // It did fail, out of sight: it can still be taken back.
    app.act(|state| {
        forward::reopen(state, opening);
        assert_eq!(shown(state).to, BORIS);
    });
}
