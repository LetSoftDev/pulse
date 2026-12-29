//! The user's other addresses in the form of a connected account.

use dioxus::prelude::*;

use super::account_fields::field_error;
use crate::components::{FieldKind, Icon, IconName, SoftButton, TextField};
use crate::context::use_strings;
use crate::view::account_form::{FieldError, Input};
use crate::view::other_addresses::OtherAddresses;

/// The list with a button to remove each, and the field to add one.
#[component]
pub(super) fn OtherAddressesField(
    others: OtherAddresses,
    error: Option<FieldError>,
    busy: bool,
    oninput: EventHandler<(Input, String)>,
    onadd: EventHandler<()>,
    onremove: EventHandler<usize>,
) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "other-addresses",
            TextField {
                id: "other-address",
                label: s.field_other_addresses,
                value: others.typed.clone(),
                kind: FieldKind::Email,
                error: error.map(|error| field_error(s, error)),
                hint: s.field_other_addresses_hint,
                optional: true,
                disabled: busy,
                oninput: move |value| oninput.call((Input::OtherAddress, value)),
            }
            SoftButton { label: s.add_address, disabled: busy, onclick: move |()| onadd.call(()) }
            if !others.listed.is_empty() {
                ul {
                    for (index , address) in others.listed.iter().enumerate() {
                        li { key: "{address}",
                            span { {address.to_string()} }
                            button {
                                r#type: "button",
                                class: "btn-icon",
                                "aria-label": (s.remove_address)(address.as_str()),
                                title: (s.remove_address)(address.as_str()),
                                disabled: busy,
                                onclick: move |_| onremove.call(index),
                                Icon { name: IconName::Close }
                            }
                        }
                    }
                }
            }
        }
    }
}
