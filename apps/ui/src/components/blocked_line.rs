//! What stands in place of the composer in a chat with a blocked person.

use dioxus::prelude::*;

use super::buttons::SoftButton;
use super::icon::{Icon, IconName};
use crate::context::use_strings;

/// Says that the address is blocked, and offers *Unblock*.
#[component]
pub fn BlockedLine(onunblock: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "blocked-line",
            Icon { name: IconName::Blocked, size: 18 }
            p { {s.blocked_line} }
            SoftButton { label: s.unblock, onclick: onunblock }
        }
    }
}
