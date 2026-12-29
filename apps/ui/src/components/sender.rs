//! Around the composer's text: the address the message goes out from, and
//! the signature it gets (ADR 0031).

use dioxus::prelude::*;

use super::icon::{Icon, IconName};
use super::select::PillSelect;
use crate::context::use_strings;
use crate::view::sender::SenderView;

/// The *From* line. `onfrom` gets the index of the address the user picks.
#[component]
pub(super) fn SenderLine(sender: SenderView, busy: bool, onfrom: EventHandler<usize>) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "composer-sender",
            span { "aria-hidden": "true", {s.from_address} }
            PillSelect {
                label: s.from_address,
                options: sender.options,
                selected: sender.selected,
                disabled: busy,
                onselect: onfrom,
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
