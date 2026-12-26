//! A segmented switch (plan U20): one choice of a few words.

use dioxus::prelude::*;

use super::radio_group::{RadioGroup, RadioOption};

/// The switch: `options` are the labels, `selected` the chosen index.
#[component]
pub fn Segmented(
    #[props(into)] label: String,
    options: Vec<String>,
    selected: usize,
    onselect: EventHandler<usize>,
) -> Element {
    let options = options.into_iter().map(|option| RadioOption {
        face: rsx! { {option} },
        name: None,
    });
    rsx! {
        RadioGroup { class: "segmented", label, options: options.collect::<Vec<_>>(), selected, onselect }
    }
}
