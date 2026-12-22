//! The *Remote images* group: the senders whose images load without
//! asking. The one place to take a choice back without opening (and so
//! loading) one of the sender's messages.

use dioxus::prelude::*;
use pulse_core::model::ImageSender;

use crate::components::TextButton;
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
        section { class: "settings-group", "aria-labelledby": "settings-images",
            h3 { id: "settings-images", {s.image_senders_title} }
            p { class: "setting-note", {s.image_senders_note} }
            ul { class: "account-list",
                for row in senders {
                    li {
                        key: "{row.sender.account_id} {row.sender.address}",
                        class: "account-row",
                        span { class: "account-address", {row.sender.address.as_str().to_owned()} }
                        if let Some(account) = row.account {
                            span { class: "account-state", {account} }
                        }
                        TextButton {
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
