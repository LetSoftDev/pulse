//! The settings of a connected account: its name, other addresses and
//! signature, how much history it downloads, and, for a password account, its password and servers.

use dioxus::prelude::*;

use super::account_fields::{FormError, HistoryField, ServerSettings, field_error};
use super::other_addresses::OtherAddressesField;
use crate::components::{FieldKind, TextArea, TextButton, TextField};
use crate::context::use_strings;
use crate::i18n::ErrorText;
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors, Input};

/// A button of the list of other addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressChange {
    /// *Add* what is typed.
    Add,
    /// Remove the one at this index.
    Remove(usize),
}

/// The account's form. `in_browser`: it signs in in the browser, so it has
/// no password and its servers are the provider's.
#[component]
pub fn EditAccountPane(
    form: AccountForm,
    in_browser: bool,
    errors: FieldErrors,
    show_servers: bool,
    busy: bool,
    error: Option<ErrorText>,
    oninput: EventHandler<(Input, String)>,
    onaddress: EventHandler<AddressChange>,
    ontoggle_servers: EventHandler<()>,
    onsave: EventHandler<()>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let refused = errors.get(&Field::Password).copied();
    rsx! {
        section { class: "conversation settings", "aria-label": s.edit_account_title,
            header { class: "conversation-header",
                h2 { class: "pane-title", {s.edit_account_title} }
                TextButton { label: s.cancel, onclick: move |()| oncancel.call(()) }
            }
            div { class: "settings-body",
                form {
                    class: "connect-card",
                    "novalidate": true,
                    onsubmit: move |event| {
                        event.prevent_default();
                        onsave.call(());
                    },
                    p { class: "connect-subtitle", {form.address.clone()} }
                    TextField {
                        id: "name",
                        label: s.field_name,
                        value: form.name.clone(),
                        kind: FieldKind::Text,
                        hint: s.field_name_hint,
                        optional: true,
                        disabled: busy,
                        autofocus: true,
                        oninput: move |value| oninput.call((Input::Name, value)),
                    }
                    OtherAddressesField {
                        others: form.others.clone(),
                        error: errors.get(&Field::OtherAddress).copied(),
                        busy,
                        oninput,
                        onadd: move |()| onaddress.call(AddressChange::Add),
                        onremove: move |index| onaddress.call(AddressChange::Remove(index)),
                    }
                    TextArea {
                        id: "signature",
                        label: s.field_signature,
                        value: form.signature.clone(),
                        hint: s.field_signature_hint,
                        optional: true,
                        disabled: busy,
                        oninput: move |value| oninput.call((Input::Signature, value)),
                    }
                    HistoryField { history: form.history, busy, oninput }
                    if !in_browser {
                        TextField {
                            id: "password",
                            label: s.field_new_password,
                            value: form.password.clone(),
                            kind: FieldKind::Password,
                            error: refused.map(|error| field_error(s, error)),
                            announce: refused == Some(FieldError::Refused),
                            hint: s.field_new_password_hint,
                            optional: true,
                            disabled: busy,
                            oninput: move |value| oninput.call((Input::Password, value)),
                        }
                        ServerSettings { form, errors, show_servers, busy, oninput, ontoggle_servers }
                    }
                    if let Some(error) = error {
                        FormError { error }
                    }
                    button { r#type: "submit", class: "btn-primary", disabled: busy, "aria-busy": if busy { "true" },
                        if busy { {s.saving} } else { {s.save} }
                    }
                }
            }
        }
    }
}
