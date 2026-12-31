//! All emoji: a search, a tab for each group, and the skin tone.

use std::rc::Rc;

use dioxus::prelude::*;
use pulse_core::model::SkinTone;

use super::emoji_grid::EmojiGrid;
use super::fields::SearchField;
use super::menu::{MenuBackdrop, take_focus};
use crate::context::{use_language, use_skin_tone, use_strings};
use crate::view::emoji::{EmojiGroup, TONES, find, name_of, tone_label, toned};
use crate::view::emoji_grid::{grid_move, sections};
use crate::view::keys::is_plain;
use crate::view::reactions::{ReactionTap, Reactions};

/// The hand that shows a skin tone.
const HAND: &str = "✋";

/// Where the picker goes: over a bubble that begins at `y`, along its left
/// edge `x`, or its right one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickerPlace {
    /// The edge of the bubble, in the window's CSS pixels.
    pub x: f64,
    /// Its top.
    pub y: f64,
    /// Whether `x` is the right edge.
    pub from_right: bool,
}

impl PickerPlace {
    /// Over the bubble `element`; the corner of the window if it cannot be
    /// measured.
    pub(super) async fn over(element: Signal<Option<Rc<MountedData>>>, from_right: bool) -> Self {
        let Some(element) = element.peek().clone() else {
            return Self::default();
        };
        let Ok(rect) = element.get_client_rect().await else {
            return Self::default();
        };
        let x = if from_right {
            rect.max_x()
        } else {
            rect.min_x()
        };
        Self {
            x,
            y: rect.min_y(),
            from_right,
        }
    }
}

/// The dialog. `used` are the emoji the user put last; `reactions`, what the
/// message has. The arrow keys move through the emoji from the search field,
/// and Enter takes one. It closes after a choice, with Escape and by a click
/// beside it.
#[component]
pub fn EmojiPicker(
    place: PickerPlace,
    used: Vec<String>,
    reactions: Reactions,
    ontap: EventHandler<ReactionTap>,
    ontone: EventHandler<SkinTone>,
    onclose: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let tone = use_skin_tone();
    let mut query = use_signal(String::new);
    let mut group = use_signal(|| Some(EmojiGroup::Smileys));
    let mut active = use_signal(|| 0_usize);
    // A click on a button would leave the keys without a listener.
    let mut focus = use_signal(|| 0_u64);
    let sections = sections(&query(), group(), &used, tone, s);
    let sizes: Vec<usize> = sections.iter().map(|section| section.emoji.len()).collect();
    let all = sections.iter().flat_map(|section| &section.emoji);
    let chosen: Option<String> = all.clone().nth(active()).cloned();
    let tap = chosen.as_deref().and_then(|emoji| reactions.tap(emoji));
    let choose = move |tap: ReactionTap| {
        onclose.call(());
        ontap.call(tap);
    };
    rsx! {
        MenuBackdrop { onclose }
        div {
            class: "emoji-dialog",
            class: if place.from_right { "from-right" },
            style: "--at-x: {place.x}px; --at-y: {place.y}px",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": s.emoji,
            // A click beside the buttons keeps the focus in here.
            tabindex: "-1",
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    event.prevent_default();
                    onclose.call(());
                }
            },
            div {
                onkeydown: move |event| {
                    if !is_plain(event.modifiers()) || event.is_composing() {
                        return;
                    }
                    let key = event.key().to_string();
                    if let Some(next) = grid_move(&key, active(), &sizes) {
                        event.prevent_default();
                        active.set(next);
                    } else if event.key() == Key::Enter && let Some(tap) = tap.clone() {
                        event.prevent_default();
                        choose(tap);
                    }
                },
                SearchField {
                    value: query(),
                    label: s.emoji_search,
                    autofocus: true,
                    focus: focus(),
                    oninput: move |text| {
                        query.set(text);
                        active.set(0);
                    },
                }
            }
            Tabs {
                chosen: group(),
                searching: !query().trim().is_empty(),
                onselect: move |chosen| {
                    query.set(String::new());
                    group.set(chosen);
                    active.set(0);
                    focus += 1;
                },
            }
            // In a block of its own: elsewhere Dioxus ignores the key.
            {rsx! {
                EmojiGrid { key: "{group:?} {query}", sections, active, reactions, ontap: choose }
            }}
            Footer {
                chosen,
                ontone: move |tone| {
                    focus += 1;
                    ontone.call(tone);
                },
            }
        }
    }
}

/// *Recent* and the groups; none is chosen while there is a search.
#[component]
fn Tabs(
    chosen: Option<EmojiGroup>,
    searching: bool,
    onselect: EventHandler<Option<EmojiGroup>>,
) -> Element {
    let s = use_strings();
    let recent = (None, "🕘", s.emoji_recent);
    let groups = EmojiGroup::ALL.map(|group| (Some(group), group.icon(), group.label(s)));
    rsx! {
        div { class: "emoji-tabs", role: "group", "aria-label": s.emoji_groups,
            for (group, icon, label) in std::iter::once(recent).chain(groups) {
                button {
                    key: "{label}",
                    r#type: "button",
                    title: label,
                    "aria-label": label,
                    "aria-pressed": if group == chosen && !searching { "true" } else { "false" },
                    onclick: move |_| onselect.call(group),
                    span { class: "emoji", {icon} }
                }
            }
        }
    }
}

/// The emoji Enter would take, and the skin tone.
#[component]
fn Footer(chosen: Option<String>, ontone: EventHandler<SkinTone>) -> Element {
    let s = use_strings();
    let language = use_language();
    let tone = use_skin_tone();
    let mut choosing = use_signal(|| false);
    let code = chosen.as_deref().and_then(find).map(|emoji| emoji.code);
    rsx! {
        div { class: "emoji-footer",
            if choosing() {
                div {
                    class: "emoji-tones",
                    role: "group",
                    "aria-label": s.skin_tone,
                    tabindex: "-1",
                    onmounted: take_focus,
                    for offered in TONES {
                        button {
                            key: "{offered.as_str()}",
                            r#type: "button",
                            class: "emoji",
                            title: tone_label(offered, s),
                            "aria-label": tone_label(offered, s),
                            "aria-pressed": if offered == tone { "true" } else { "false" },
                            onclick: move |_| {
                                choosing.set(false);
                                ontone.call(offered);
                            },
                            {toned(HAND, offered)}
                        }
                    }
                }
            } else {
                if let Some(emoji) = chosen {
                    span { class: "emoji preview", "aria-hidden": "true", {emoji.clone()} }
                    div { class: "emoji-name", "aria-live": "polite",
                        p { {name_of(&emoji, language)} }
                        if let Some(code) = code {
                            p { class: "code", ":{code}:" }
                        }
                    }
                }
                button {
                    r#type: "button",
                    class: "emoji tone",
                    title: s.skin_tone,
                    "aria-label": s.skin_tone,
                    "aria-expanded": "false",
                    onclick: move |_| choosing.set(true),
                    {toned(HAND, tone)}
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "emoji_picker_tests.rs"]
mod tests;
