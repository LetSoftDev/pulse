//! Menus opened by a click: where they are, and that they get the keys.

use std::any::Any;

use dioxus::dioxus_core::{Mutation, Mutations};
use dioxus::html::geometry::{ClientPoint, Coordinates, ElementPoint, PagePoint, ScreenPoint};
use dioxus::html::input_data::{MouseButton, MouseButtonSet};
use dioxus::prelude::*;
use dioxus_html::SerializedMouseData;
use pulse_core::EmailAddress;

use super::tests::bubble;
use super::{Bubble, ChatSearchPanel, Menu, MenuItem, StarredToggle};
use crate::i18n::{EN, Language};
use crate::test_events;
use crate::view::blocked::BlockOffer;
use crate::view::chat_search::{ChatSearchEvent, ChatSearchView};
use crate::view::timeline::BubbleView;

/// The only button of a plain message is the one of its menu.
fn message() -> Element {
    use_context_provider(|| Signal::new(Language::English));
    rsx! {
        Bubble {
            bubble: bubble(false),
            onreply: |()| {},
            onforward: |()| {},
            onshow_original: |()| {},
            onprint: |()| {},
            onsave_original: |()| {},
            onblock: |_| {},
            ondelete: |()| {},
            ondecrypt: |()| {},
            onfile: |_| {},
            onretry: |_| {},
            onedit: |_| {},
            onconfirm: |_| {},
        }
    }
}

pub(crate) fn click_at(x: f64, y: f64) -> Event<dyn Any> {
    let at = Coordinates::new(
        ScreenPoint::new(x, y),
        ClientPoint::new(x, y),
        ElementPoint::new(0.0, 0.0),
        PagePoint::new(x, y),
    );
    let click = SerializedMouseData::new(
        Some(MouseButton::Primary),
        MouseButtonSet::empty(),
        at,
        Modifiers::empty(),
    );
    test_events::event(click, true)
}

/// Under the last message there is no room, and the timeline cannot be
/// scrolled further: hung on the message, the menu lost its last items.
#[test]
fn the_menu_of_a_message_stays_inside_the_window() {
    test_events::install();
    let mut dom = VirtualDom::new(message);
    let mut page = Mutations::default();
    dom.rebuild(&mut page);
    let more = page.edits.iter().find_map(|edit| match edit {
        Mutation::NewEventListener { name, id } if name == "click" => Some(*id),
        _ => None,
    });
    let more = more.expect("the message has a menu button");

    dom.runtime()
        .handle_event("click", click_at(850.0, 590.0), more);
    dom.render_immediate(&mut Mutations::default());

    let html = dioxus_ssr::render(&dom);
    let menu = html.split("context-menu").nth(1).unwrap_or_default();
    let items = menu.matches("<button").count();
    assert_eq!(items, 7, "{html}");
    assert!(
        menu.contains("--menu-x: 850px; --menu-y: 590px; --menu-items: 7"),
        "{menu}"
    );
}

/// A click gives a button no focus in WebKit: Escape would go to the page,
/// not to the menu.
#[test]
fn an_open_menu_takes_the_focus() {
    let mut dom = VirtualDom::new(|| {
        rsx! {
            Menu { label: "Chat actions", class: "chat-menu", open: true,
                MenuItem { onclick: |()| {}, "Archive" }
            }
        }
    });
    dom.rebuild_in_place();
    let focused = test_events::mount(&dom);
    test_events::settle(&mut dom);
    assert_eq!(focused.get(), 1);

    let html = dioxus_ssr::render(&dom);
    // The last one: its backdrop comes first.
    let menu = html.rsplit(r#"class="menu"#).next().unwrap_or_default();
    let menu = menu.split('>').next().unwrap_or_default();
    assert!(menu.contains(r#"tabindex="-1""#), "{html}");
    assert!(menu.contains(r#"aria-label="Chat actions""#), "{html}");
}

/// Two messages of a thread: Ben is blocked and that message has a star; the
/// other sender is not, and the message has none. What
/// their menus ask for goes on the page.
fn thread_messages() -> Element {
    use_context_provider(|| Signal::new(Language::English));
    let mut asked = use_signal(Vec::<String>::new);
    let from = |sender: &str, blocked| BubbleView {
        block: EmailAddress::parse(sender)
            .ok()
            .map(|sender| BlockOffer { sender, blocked }),
        star: Some(blocked),
        ..bubble(false)
    };
    rsx! {
        for bubble in [from("ben@pulse.example", true), from("win@casino.example", false)] {
            Bubble {
                bubble,
                onreply: |()| {},
                onforward: |()| {},
                onshow_original: |()| {},
                onstar: move |on: bool| asked.push(format!("asked star {on}")),
                onprint: move |()| asked.push("asked to print".into()),
                onsave_original: |()| {},
                onblock: move |offer: BlockOffer| {
                    asked.push(format!("asked {} {}", offer.sender.as_str(), offer.blocked));
                },
                ondelete: |()| {},
                ondecrypt: |()| {},
                onfile: |_| {},
                onretry: |_| {},
                onedit: |_| {},
                onconfirm: |_| {},
            }
        }
        for line in asked() {
            p { {line} }
        }
    }
}

/// Clicks every button `page` made.
pub(crate) fn click_new(dom: &VirtualDom, page: &Mutations) {
    for edit in &page.edits {
        if let Mutation::NewEventListener { name, id } = edit
            && name == "click"
        {
            dom.runtime().handle_event("click", click_at(1.0, 1.0), *id);
        }
    }
}

#[test]
fn the_menu_of_a_message_blocks_its_sender_stars_and_prints_it() {
    test_events::install();
    let mut dom = VirtualDom::new(thread_messages);
    let mut page = Mutations::default();
    dom.rebuild(&mut page);
    click_new(&dom, &page);
    let mut menus = Mutations::default();
    dom.render_immediate(&mut menus);
    let html = dioxus_ssr::render(&dom);
    assert_eq!(html.matches(EN.block_sender).count(), 1, "{html}");
    assert_eq!(html.matches(EN.unblock_sender).count(), 1, "{html}");

    click_new(&dom, &menus);
    dom.render_immediate(&mut Mutations::default());
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("asked ben@pulse.example true"), "{html}");
    assert!(html.contains("asked win@casino.example false"), "{html}");
    assert!(html.contains("asked star true"), "{html}");
    assert!(html.contains("asked star false"), "{html}");
    assert_eq!(html.matches("asked to print").count(), 2, "{html}");
}

/// Each toggle, pressed or not, asks for the other state.
#[test]
fn the_star_beside_a_search_field_switches() {
    test_events::install();
    let mut dom = VirtualDom::new(|| {
        use_context_provider(|| Signal::new(Language::English));
        let mut asked = use_signal(Vec::<String>::new);
        let search = |starred| ChatSearchView {
            text: String::new(),
            starred,
            hits: vec![],
            no_results: false,
            focus: 0,
        };
        rsx! {
            StarredToggle { pressed: false, ontoggle: move |on| asked.push(format!("list {on}")) }
            ChatSearchPanel {
                search: search(true),
                onsearch: move |event| {
                    if let ChatSearchEvent::Starred(on) = event {
                        asked.push(format!("chat {on}"));
                    }
                },
            }
            for line in asked() {
                p { {line} }
            }
        }
    });
    let mut page = Mutations::default();
    dom.rebuild(&mut page);
    click_new(&dom, &page);
    dom.render_immediate(&mut Mutations::default());
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("list true"), "{html}");
    assert!(html.contains("chat false"), "{html}");
    assert_eq!(html.matches(EN.only_starred).count(), 4, "{html}");
}
