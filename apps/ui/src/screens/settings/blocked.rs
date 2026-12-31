//! The *Blocked* group: the senders whose mail goes straight to the archive.

use dioxus::prelude::*;
use pulse_core::EmailAddress;

use crate::components::{SettingsGroup, SoftButton};
use crate::context::use_strings;

/// The senders with *Unblock*; nothing when there are none.
#[component]
pub(super) fn BlockedSendersGroup(
    senders: Vec<EmailAddress>,
    onunblock: EventHandler<EmailAddress>,
) -> Element {
    let s = use_strings();
    if senders.is_empty() {
        return rsx! {};
    }
    rsx! {
        SettingsGroup { id: "settings-blocked", title: s.blocked_title, note: s.blocked_note,
            ul { class: "settings-card",
                for sender in senders {
                    li { key: "{sender}", class: "setting-row",
                        div { class: "setting-text",
                            span { class: "setting-title address", {sender.as_str().to_owned()} }
                        }
                        SoftButton {
                            label: s.unblock,
                            aria_label: (s.unblock_named)(sender.as_str()),
                            onclick: move |()| onunblock.call(sender.clone()),
                        }
                    }
                }
            }
        }
    }
}
