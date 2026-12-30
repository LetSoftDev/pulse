//! The arrows on rows and radio buttons: the ones pressed with ⌘, ⌥ or ⌃ are
//! left to the menu bar, which gets only what the page does not take.

use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::html::input_data::keyboard_types::{Code, Key, Location};
use dioxus::prelude::*;
use dioxus_html::SerializedKeyboardData;

use super::tests::row;
use super::{ChatRow, Segmented};
use crate::test_events;

/// Presses ↓ with `modifiers` on the first element of `page` that listens;
/// whether the page took the key.
fn takes_down(page: fn() -> Element, modifiers: Modifiers) -> bool {
    test_events::install();
    let mut dom = VirtualDom::new(page);
    let mut edits = Mutations::default();
    dom.rebuild(&mut edits);
    let listens = edits.edits.iter().find_map(|edit| match edit {
        Mutation::NewEventListener { name, id } if name == "keydown" => Some(*id),
        _ => None,
    });
    let target: ElementId = listens.expect("something listens to keys");
    let key = SerializedKeyboardData::new(
        Key::ArrowDown,
        Code::ArrowDown,
        Location::Standard,
        false,
        modifiers,
        false,
    );
    let event = test_events::event(key, true);
    dom.runtime().handle_event("keydown", event.clone(), target);
    !event.default_action_enabled()
}

fn categories() -> Element {
    rsx! {
        Segmented {
            label: "Categories",
            options: vec!["Chats".to_owned(), "Other".to_owned()],
            selected: 0,
            onselect: |_| {},
        }
    }
}

fn chat() -> Element {
    rsx! {
        ChatRow { row: row(false), selected: false, focusable: true, onopen: |()| {}, onmenu: |_| {}, onkey: |_| {} }
    }
}

#[test]
fn arrows_with_command_are_left_to_the_menu_bar() {
    for page in [categories, chat] {
        assert!(takes_down(page, Modifiers::empty()));
        assert!(takes_down(page, Modifiers::SHIFT));
        for held in [Modifiers::META, Modifiers::ALT, Modifiers::CONTROL] {
            assert!(!takes_down(page, held), "{held:?}");
        }
    }
}
