//! The warning above the composer that somebody writes from a new address under
//! the name of a person the user knows (ADR 0039).

use dioxus::prelude::*;

use super::buttons::SoftButton;
use super::icon::{Icon, IconName};
use crate::context::use_strings;

/// Says that the user knows somebody with this name under the address `known`,
/// and that `address` is new; asks who it is.
#[component]
pub fn NewAddressLine(
    known: String,
    address: String,
    onsame: EventHandler<()>,
    onfine: EventHandler<()>,
    onblock: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "new-address", role: "note", "aria-label": s.new_address,
            p {
                Icon { name: IconName::Alert, size: 18 }
                span { {(s.new_address_line)(&known, &address)} }
            }
            div { class: "new-address-answers",
                SoftButton { label: s.new_address_same, onclick: onsame }
                SoftButton { label: s.new_address_fine, onclick: onfine }
                SoftButton { label: s.block, onclick: onblock }
            }
        }
    }
}
