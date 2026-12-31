//! *Print…* and ⌘P over `FakeCore`.

use std::io;
use std::sync::Arc;

use dioxus::prelude::*;
use futures_util::FutureExt as _;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;
use pulse_core::views::MessageView;
use pulse_core::{ConversationId, MessageId};

use super::env::MenuCommand;
use super::harness::Harness;
use super::print::{PrintRequest, handler, use_print_key};
use super::state::AppState;
use super::{chats, original};
use crate::i18n::EN;
use crate::test_events::settle;

/// The app with Anna's chat open, and her message, which has HTML.
async fn open(fake: &FakeCore) -> (Harness, ConversationId, MessageId) {
    let html = r#"<p>Plan</p><img src="https://img.pulse.example/plan.png">"#;
    let from = "anna@pulse.example";
    let chat = fake
        .seed_html("p1@pulse.example", from, "Budget attached", html, 1_000)
        .await;
    let page = fake.core.conversation_page(chat, None, 1).await;
    let message = page.unwrap_or_else(|error| panic!("{error:?}"))[0]
        .message
        .id;
    let mut app = Harness::running(fake, true);
    app.act(|state| chats::open(state, chat));
    app.until("the message", |html| html.contains("Budget attached"))
        .await;
    (app, chat, message)
}

fn press(app: &Harness) {
    let sent = app.env().platform.menu_commands.send(MenuCommand::Print);
    assert!(sent.is_ok(), "nobody listens");
}

fn printed(app: &Harness) -> Vec<String> {
    app.printed
        .lock()
        .map(|pages| pages.clone())
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_key_prints_the_original_as_it_is_shown() {
    let fake = FakeCore::new().await;
    let (mut app, _, message) = open(&fake).await;
    app.act(|state| original::show(state, message));
    let html = app
        .until("the frame", |html| html.contains("<iframe"))
        .await;
    assert!(html.contains(EN.print), "{html}");
    press(&app);
    let pages = app.printed.clone();
    let count = move || pages.lock().map(|pages| pages.len()).unwrap_or_default();
    app.until_state("printed", |_| count() == 1).await;
    let first = printed(&app).remove(0);
    assert!(first.contains("anna@pulse.example"), "{first}");
    assert!(first.contains("Plan"), "{first}");
    assert!(!first.contains("img-src data: https:"), "{first}");

    app.act(original::load_images);
    app.until("the images", |html| html.contains("img-src data: https:"))
        .await;
    press(&app);
    app.until_state("printed again", |_| count() == 2).await;
    let second = printed(&app).remove(1);
    assert!(second.contains("img-src data: https:"), "{second}");
}

/// A key pressed for one original does not print the next.
#[test]
fn only_a_key_pressed_while_the_original_is_there_prints_it() {
    type Prints = Signal<u32>;
    let mut dom = VirtualDom::new(|| {
        let state = use_context_provider(AppState::new);
        let mut prints: Prints = use_context_provider(|| Signal::new(0));
        use_hook(|| {
            let mut pressed = state.print_original;
            pressed += 1;
        });
        rsx! { Listening { onprint: move |()| prints += 1 } }
    });
    let prints = |dom: &VirtualDom| *dom.in_scope(ScopeId::APP, consume_context::<Prints>).peek();
    dom.rebuild_in_place();
    settle(&mut dom);
    assert_eq!(prints(&dom), 0, "pressed before");
    dom.in_scope(ScopeId::APP, || {
        let mut pressed = consume_context::<AppState>().print_original;
        pressed += 1;
    });
    settle(&mut dom);
    assert_eq!(prints(&dom), 1);
}

#[component]
fn Listening(onprint: EventHandler<()>) -> Element {
    use_print_key(use_context(), move || onprint.call(()));
    rsx! {}
}

/// Which message it should be is not clear there.
#[tokio::test(flavor = "multi_thread")]
async fn in_a_chat_the_key_says_where_to_print() {
    let fake = FakeCore::new().await;
    let (mut app, ..) = open(&fake).await;
    press(&app);
    app.until("the hint", |html| html.contains(EN.print_hint))
        .await;
    assert!(printed(&app).is_empty());
}

/// What *Print…* in the menu of `message` does, which stands in `page`.
fn choose(app: &Harness, message: MessageId, page: Vec<MessageView>, works: bool) {
    let mut env = app.env();
    if !works {
        env.platform.print = Arc::new(|_| async { Err(io::ErrorKind::Other.into()) }.boxed());
    }
    app.act(|state| {
        let print = handler(&env, state, Signal::new(page), &EN);
        print.call(PrintRequest {
            message,
            original: None,
        });
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn the_text_of_a_message_is_printed() {
    let fake = FakeCore::new().await;
    let (mut app, chat, message) = open(&fake).await;
    let page = fake.core.conversation_page(chat, None, 1).await;
    let page = page.unwrap_or_else(|error| panic!("{error:?}"));
    let notice =
        |text: &'static str| move |state: AppState| state.notice.peek().as_deref() == Some(text);
    choose(&app, message, page.clone(), false);
    app.until_state("the failure", notice(EN.print_failed))
        .await;
    choose(&app, message, page, true);
    app.until_state("no failure any more", |state| state.notice.peek().is_none())
        .await;
    let paper = printed(&app).remove(0);
    assert!(paper.contains("Budget attached"), "{paper}");
    assert!(!paper.contains("<img"), "the text, not the layout: {paper}");

    choose(&app, message, Vec::new(), true);
    app.until_state("a message that is gone", notice(EN.print_failed))
        .await;
}
