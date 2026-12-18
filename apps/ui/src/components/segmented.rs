//! A segmented switch (plan U20): one choice of a few, as radio buttons
//! with the radio-group keys (arrows, Home, End).

use std::rc::Rc;

use dioxus::prelude::*;

use crate::view::keys::radio_move;

/// The switch: `options` are the labels, `selected` the chosen index.
#[component]
pub fn Segmented(
    #[props(into)] label: String,
    options: Vec<String>,
    selected: usize,
    onselect: EventHandler<usize>,
) -> Element {
    let len = options.len();
    let mut mounted = use_signal(Vec::<Option<Rc<MountedData>>>::new);
    if mounted.peek().len() != len {
        mounted.write().resize(len, None);
    }
    rsx! {
        div { class: "segmented", role: "radiogroup", "aria-label": "{label}",
            for (index, option) in options.into_iter().enumerate() {
                button {
                    key: "{index}",
                    r#type: "button",
                    role: "radio",
                    "aria-checked": if index == selected { "true" } else { "false" },
                    tabindex: if index == selected { "0" } else { "-1" },
                    onclick: move |_| onselect.call(index),
                    onkeydown: move |event| {
                        let Some(next) = radio_move(&event.key().to_string(), index, len) else {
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
                    {option}
                }
            }
        }
    }
}
