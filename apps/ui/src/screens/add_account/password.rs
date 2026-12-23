//! P04: the password form and its server settings.

use dioxus::prelude::*;
use pulse_core::model::ProviderKind;

use super::super::account_fields::{FormError, HistoryField, ServerSettings, field_error};
use crate::components::{FieldKind, TextField};
use crate::context::use_strings;
use crate::i18n::ErrorText;
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors, Input};

/// The address, the name, the password, the servers and *Connect*.
#[component]
pub fn PasswordForm(
    form: AccountForm,
    errors: FieldErrors,
    show_servers: bool,
    check_servers: bool,
    busy: bool,
    error: Option<ErrorText>,
    oninput: EventHandler<(Input, String)>,
    ontoggle_servers: EventHandler<()>,
    onsubmit: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let field = |field| errors.get(&field).map(|error| field_error(s, *error));
    let password_hint = match form.provider {
        ProviderKind::Generic => s.field_password_hint,
        ProviderKind::Gmail | ProviderKind::Outlook => s.field_app_password_hint,
    };
    rsx! {
        form {
            class: "connect-card",
            "novalidate": true,
            onsubmit: move |event| {
                event.prevent_default();
                onsubmit.call(());
            },
            TextField {
                id: "address",
                label: s.field_address,
                value: form.address.clone(),
                kind: FieldKind::Email,
                error: field(Field::Address),
                disabled: busy,
                autofocus: true,
                oninput: move |value| oninput.call((Input::Address, value)),
            }
            TextField {
                id: "name",
                label: s.field_name,
                value: form.name.clone(),
                kind: FieldKind::Text,
                hint: s.field_name_hint,
                optional: true,
                disabled: busy,
                oninput: move |value| oninput.call((Input::Name, value)),
            }
            TextField {
                id: "password",
                label: s.field_password,
                value: form.password.clone(),
                kind: FieldKind::Password,
                error: field(Field::Password),
                announce: errors.get(&Field::Password) == Some(&FieldError::Refused),
                hint: password_hint,
                disabled: busy,
                oninput: move |value| oninput.call((Input::Password, value)),
            }
            HistoryField { history: form.history, busy, oninput }
            // Above the servers, which push what is below them out of sight.
            if check_servers {
                p { class: "servers-check", role: "status", {s.check_servers} }
            }
            ServerSettings { form, errors, show_servers, busy, oninput, ontoggle_servers }
            if let Some(error) = error {
                FormError { error }
            }
            button { r#type: "submit", class: "btn-primary", disabled: busy, "aria-busy": if busy { "true" },
                if busy { {s.connecting} } else { {s.connect} }
            }
        }
    }
}
