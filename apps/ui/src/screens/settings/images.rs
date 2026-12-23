//! The *Remote images* group: the senders whose images load without
//! asking. The one place to take a choice back without opening (and so
//! loading) one of the sender's messages.

use dioxus::prelude::*;
use pulse_core::model::ImageSender;

use crate::components::{SettingsGroup, SoftButton};
use crate::context::use_strings;
use crate::view::image_senders::ImageSenderRow;

/// The senders with *Remove*; nothing when there are none.
#[component]
pub(super) fn ImageSendersGroup(
    senders: Vec<ImageSenderRow>,
    onforget: EventHandler<ImageSender>,
) -> Element {
    let s = use_strings();
    if senders.is_empty() {
        return rsx! {};
    }
    rsx! {
        SettingsGroup { id: "settings-images", title: s.image_senders_title, note: s.image_senders_note,
            ul { class: "settings-card",
                for row in senders {
                    li {
                        key: "{row.sender.account_id} {row.sender.address}",
                        class: "setting-row",
                        div { class: "setting-text",
                            span { class: "setting-title address", {row.sender.address.as_str().to_owned()} }
                            if let Some(account) = row.account {
                                span { class: "setting-about address", {account} }
                            }
                        }
                        SoftButton {
                            label: s.remove,
                            aria_label: (s.remove_account_named)(row.sender.address.as_str()),
                            onclick: move |()| onforget.call(row.sender.clone()),
                        }
                    }
                }
            }
        }
    }
}
