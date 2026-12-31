//! A press in the timeline is for the message it is under.

use std::collections::HashMap;
use std::sync::Mutex;

use dioxus::dioxus_core::{Mutation, Mutations};
use dioxus::prelude::*;
use pulse_core::MessageId;

use super::Timeline;
use crate::components::menu_tests::click_at;
use crate::i18n::Language;
use crate::preview::sign_in_code::codes_timeline;
use crate::test_events;
use crate::view::timeline::TimelineItem;

static COPIED: Mutex<Vec<(MessageId, String)>> = Mutex::new(Vec::new());

#[component]
fn Codes(items: Vec<TimelineItem>) -> Element {
    use_context_provider(|| Signal::new(Language::English));
    rsx! {
        Timeline {
            items,
            highlighted: None,
            replying_to: None,
            file_states: HashMap::new(),
            code_copied: None,
            oncopy_code: |code| {
                if let Ok(mut copied) = COPIED.lock() {
                    copied.push(code);
                }
            },
            onreply: |_| {},
            onforward: |_| {},
            onshow_original: |_| {},
            onstar: |_| {},
            onprint: |_| {},
            onsave_original: |_| {},
            onblock: |_| {},
            ondelete: |_| {},
            ondecrypt: |_| {},
            onfile: |_| {},
            onretry: |_| {},
            onedit: |_| {},
            onconfirm: |_| {},
            onreact: |_| {},
            onpickemoji: |_| {},
        }
    }
}

/// Two messages with a code each.
#[test]
fn a_press_copies_the_code_of_its_own_message() {
    test_events::install();
    let (items, _) = codes_timeline(Language::English.strings());
    let expected: Vec<_> = items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Message(bubble) => Some((bubble.id, bubble.code.clone()?)),
            _ => None,
        })
        .collect();
    assert_eq!(expected.len(), 2);
    let mut dom = VirtualDom::new_with_props(Codes, CodesProps { items });
    let mut page = Mutations::default();
    dom.rebuild(&mut page);
    // The other buttons open the menus.
    for edit in &page.edits {
        if let Mutation::NewEventListener { name, id } = edit
            && name == "click"
        {
            dom.runtime().handle_event("click", click_at(1.0, 1.0), *id);
        }
    }
    let mut copied = COPIED.lock().map(|codes| codes.clone()).unwrap_or_default();
    copied.sort_by_key(|(id, _)| expected.iter().position(|(other, _)| other == id));
    assert_eq!(copied, expected);
}
