//! P03: signing in in the browser. The address is asked first: the
//! servers need it as the user name, and the browser page is opened for it.

use dioxus::prelude::*;
use pulse_core::model::ProviderKind;

use super::super::account_fields::{FormError, HistoryField, field_error};
use super::provider_name;
use super::providers::ProviderMark;
use crate::components::{FieldKind, TextButton, TextField};
use crate::context::use_strings;
use crate::i18n::ErrorText;
use crate::view::account_form::{AccountForm, Field, FieldErrors, Input};

/// The address, *Continue in browser* and the way to a password.
#[component]
pub fn BrowserForm(
    form: AccountForm,
    errors: FieldErrors,
    error: Option<ErrorText>,
    oninput: EventHandler<(Input, String)>,
    onoauth: EventHandler<()>,
    onpassword_instead: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        form {
            class: "connect-card",
            "novalidate": true,
            onsubmit: move |event| {
                event.prevent_default();
                onoauth.call(());
            },
            div { class: "provider-head",
                ProviderMark { provider: form.provider }
                h2 { class: "connect-subtitle", {provider_name(s, form.provider)} }
            }
            TextField {
                id: "address",
                label: s.field_address,
                value: form.address.clone(),
                kind: FieldKind::Email,
                error: errors.get(&Field::Address).map(|error| field_error(s, *error)),
                autofocus: true,
                oninput: move |value| oninput.call((Input::Address, value)),
            }
            HistoryField { history: form.history, busy: false, oninput }
            if let Some(error) = error {
                FormError { error }
            }
            button { r#type: "submit", class: "btn-primary", {s.continue_in_browser} }
            // Microsoft takes no app passwords.
            if form.provider == ProviderKind::Gmail {
                TextButton { label: s.use_password_instead, onclick: move |()| onpassword_instead.call(()) }
            }
        }
    }
}

/// The browser is open: finish there, open it again, or give up.
#[component]
pub fn BrowserWaiting(
    provider: ProviderKind,
    onagain: EventHandler<()>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let text = match provider {
        ProviderKind::Outlook => s.waiting_microsoft,
        ProviderKind::Gmail | ProviderKind::Generic => s.waiting_google,
    };
    rsx! {
        section { class: "connect-card waiting",
            div { class: "provider-head",
                ProviderMark { provider }
                div { class: "provider-text",
                    // The pressed button is gone: the focus goes on here,
                    // and screen readers say what is awaited.
                    h2 {
                        class: "connect-subtitle",
                        tabindex: "-1",
                        onmounted: move |event: MountedEvent| async move {
                            let _ = event.data().set_focus(true).await;
                        },
                        {s.finish_in_browser}
                    }
                    span { class: "provider-hint", {provider_name(s, provider)} }
                }
                span { class: "spinner", role: "img", "aria-label": s.waiting_label }
            }
            p { class: "waiting-text", {text} }
            div { class: "waiting-actions",
                button { r#type: "button", class: "btn-primary", onclick: move |_| onagain.call(()), {s.open_browser_again} }
                button { r#type: "button", class: "btn-soft", onclick: move |_| oncancel.call(()), {s.cancel} }
            }
        }
    }
}
