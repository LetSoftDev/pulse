//! Menus opened by a click: where they are, and that they get the keys.

use std::any::Any;

use dioxus::dioxus_core::{Mutation, Mutations};
use dioxus::html::geometry::{ClientPoint, Coordinates, ElementPoint, PagePoint, ScreenPoint};
use dioxus::html::input_data::{MouseButton, MouseButtonSet};
use dioxus::prelude::*;
use dioxus_html::SerializedMouseData;

use super::tests::bubble;
use super::{Bubble, Menu, MenuItem};
use crate::i18n::Language;
use crate::test_events;

/// The only button of a plain message is the one of its menu.
fn message() -> Element {
    use_context_provider(|| Signal::new(Language::English));
    rsx! {
        Bubble {
            bubble: bubble(false),
            onreply: |()| {},
            onforward: |()| {},
            onshow_original: |()| {},
            onsave_original: |()| {},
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
    assert_eq!(items, 5, "{html}");
    assert!(
        menu.contains("--menu-x: 850px; --menu-y: 590px; --menu-items: 5"),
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
