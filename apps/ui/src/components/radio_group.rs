//! One choice of a few, as radio buttons with the radio-group keys (arrows,
//! Home, End). [`Segmented`](super::Segmented) and the pickers of colours
//! are made of it.

use std::rc::Rc;

use dioxus::prelude::*;

use crate::view::keys::{is_plain, radio_move};

/// One choice: what it looks like and, where that has no words, its name.
#[derive(Clone, PartialEq)]
pub struct RadioOption {
    /// The content of the button.
    pub face: Element,
    /// The name, for a face that does not show it.
    pub name: Option<&'static str>,
}

/// The group: `class` is its look, `selected` the chosen index, if one of
/// these is chosen.
#[component]
pub fn RadioGroup(
    class: &'static str,
    #[props(into)] label: String,
    options: Vec<RadioOption>,
    selected: Option<usize>,
    onselect: EventHandler<usize>,
) -> Element {
    let len = options.len();
    let mut mounted = use_signal(Vec::<Option<Rc<MountedData>>>::new);
    if mounted.peek().len() != len {
        mounted.write().resize(len, None);
    }
    // Tab must reach the group even if nothing in it is chosen.
    let tab_stop = selected.unwrap_or(0);
    rsx! {
        div { class, role: "radiogroup", "aria-label": "{label}",
            for (index, option) in options.into_iter().enumerate() {
                button {
                    key: "{index}",
                    r#type: "button",
                    role: "radio",
                    "aria-checked": if selected == Some(index) { "true" } else { "false" },
                    "aria-label": option.name,
                    title: option.name,
                    tabindex: if index == tab_stop { "0" } else { "-1" },
                    onclick: move |_| onselect.call(index),
                    onkeydown: move |event| {
                        let next = radio_move(&event.key().to_string(), index, len);
                        let Some(next) = next.filter(|_| is_plain(event.modifiers())) else {
                            return;
                        };
                        event.prevent_default();
                        onselect.call(next);
                        if let Some(target) = mounted.peek().get(next).cloned().flatten() {
                            spawn(async move {
                                let _ = target.set_focus(true).await;
                            });
                        }
                    },
                    onmounted: move |event: MountedEvent| {
                        if let Some(slot) = mounted.write().get_mut(index) {
                            *slot = Some(event.data());
                        }
                    },
                    {option.face}
                }
            }
        }
    }
}
