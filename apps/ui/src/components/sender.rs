//! Around the composer's text: the addresses the message goes out from and to
//! (ADR 0031, 0036), and the signature it gets.

use dioxus::prelude::*;

use super::icon::{Icon, IconName};
use super::select::PillSelect;
use crate::context::use_strings;
use crate::view::address_choice::AddressChoice;

/// The *From* or the *To* line. `onpick` gets the index of the address the
/// user picks.
#[component]
pub(super) fn AddressPicker(
    label: &'static str,
    choice: AddressChoice,
    busy: bool,
    onpick: EventHandler<usize>,
) -> Element {
    rsx! {
        div { class: "composer-address",
            span { "aria-hidden": "true", {label} }
            PillSelect {
                label,
                options: choice.options,
                selected: choice.selected,
                disabled: busy,
                onselect: onpick,
            }
        }
    }
}

/// The signature as it will stand under the text, with a button to send
/// without it.
#[component]
pub(super) fn SignatureLine(text: String, busy: bool, onremove: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "composer-signature", role: "group", "aria-label": s.field_signature,
            p { {text} }
            button {
                r#type: "button",
                class: "btn-icon",
                "aria-label": s.send_unsigned,
                title: s.send_unsigned,
                disabled: busy,
                onclick: move |_| onremove.call(()),
                Icon { name: IconName::Close }
            }
        }
    }
}
