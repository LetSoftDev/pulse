//! The emoji of the picker: they are chosen with the keys or the pointer.

use std::collections::HashMap;
use std::rc::Rc;

use dioxus::html::geometry::ClientPoint;
use dioxus::prelude::*;

use super::into_sight::scroll_into_sight;
use crate::context::{use_language, use_strings};
use crate::view::emoji::name_of;
use crate::view::emoji_grid::Section;
use crate::view::reactions::{ReactionTap, Reactions};

/// The emoji of the `sections`, the `active` one marked. Not in the tab order,
/// hundreds as they are: the keys reach them from the search field. For other
/// sections it has to be mounted anew: it remembers where each emoji is.
#[component]
pub(super) fn EmojiGrid(
    sections: Vec<Section>,
    active: Signal<usize>,
    reactions: Reactions,
    ontap: EventHandler<ReactionTap>,
) -> Element {
    let s = use_strings();
    let mut list = use_signal(|| None::<Rc<MountedData>>);
    let mut cells = use_hook(|| CopyValue::new(HashMap::<usize, Rc<MountedData>>::new()));
    let point_at = use_pointer(active, move |index| {
        let cell = cells.peek().get(&index).cloned();
        if let (Some(cell), Some(list)) = (cell, list.peek().clone()) {
            spawn(scroll_into_sight(cell, list));
        }
    });
    if sections.iter().all(|section| section.emoji.is_empty()) {
        return rsx! {
            div { class: "emoji-list",
                p { class: "empty", {s.search_no_results} }
            }
        };
    }
    let mut first = 0;
    let numbered = sections.into_iter().map(|section| {
        let emoji: Vec<(usize, String)> = (first..).zip(section.emoji).collect();
        first += emoji.len();
        (section.title, emoji)
    });
    rsx! {
        div { class: "emoji-list", onmounted: move |event| list.set(Some(event.data())),
            for (title, emoji) in numbered {
                h3 { key: "{title}", {title} }
                div { class: "emoji-grid", role: "group", "aria-label": title,
                    for (index, emoji) in emoji {
                        Cell {
                            key: "{emoji}",
                            tap: reactions.tap(&emoji),
                            own: reactions.is_own(&emoji),
                            active: active() == index,
                            emoji,
                            onmounted: move |event: MountedEvent| {
                                cells.write().insert(index, event.data());
                            },
                            onpoint: move |at| point_at.call((index, at)),
                            ontap,
                        }
                    }
                }
            }
        }
    }
}

/// Lets the pointer choose the `active` emoji, and calls `show` when the keys
/// chose another. Under a list that scrolls the pointer comes over other emoji
/// without moving: that must not undo what the keys chose.
fn use_pointer(
    mut active: Signal<usize>,
    mut show: impl FnMut(usize) + 'static,
) -> EventHandler<(usize, ClientPoint)> {
    let mut last = use_hook(|| CopyValue::new(None::<ClientPoint>));
    let mut pointed = use_hook(|| CopyValue::new(None::<usize>));
    use_effect(move || {
        let index = active();
        // What the pointer is on is in sight, and must not move away from it.
        if pointed.replace(None) != Some(index) {
            show(index);
        }
    });
    use_hook(|| {
        EventHandler::new(move |(index, at)| {
            let moved = last.replace(Some(at)).is_some_and(|before| before != at);
            if moved && *active.peek() != index {
                pointed.set(Some(index));
                active.set(index);
            }
        })
    })
}

#[component]
fn Cell(
    emoji: String,
    tap: Option<ReactionTap>,
    own: bool,
    active: bool,
    onmounted: EventHandler<MountedEvent>,
    onpoint: EventHandler<ClientPoint>,
    ontap: EventHandler<ReactionTap>,
) -> Element {
    let name = name_of(&emoji, use_language());
    rsx! {
        button {
            r#type: "button",
            class: "emoji",
            class: if active { "active" },
            tabindex: "-1",
            "aria-label": "{name}",
            "aria-pressed": if own { "true" },
            disabled: tap.is_none(),
            onmounted: move |event| onmounted.call(event),
            onmousemove: move |event: MouseEvent| onpoint.call(event.client_coordinates()),
            onclick: move |_| {
                if let Some(tap) = tap.clone() {
                    ontap.call(tap);
                }
            },
            {emoji}
        }
    }
}
