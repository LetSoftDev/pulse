//! Add account: the provider, then the password form (with the servers)
//! or the browser sign-in.

use dioxus::prelude::*;
use pulse_core::model::{ProviderKind, Security};

use crate::components::{FieldKind, IconButton, IconName, PrimaryButton, TextButton, TextField};
use crate::context::use_strings;
use crate::i18n::{ErrorText, Strings};
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors, Input};

/// Where the screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddStep {
    /// Choosing Gmail, Outlook or another server.
    Provider,
    /// The password form.
    Form,
    /// The browser sign-in (Gmail, Outlook).
    OAuth,
}

/// The add-account screen.
#[component]
pub fn AddAccountScreen(
    step: AddStep,
    form: AccountForm,
    errors: FieldErrors,
    show_servers: bool,
    busy: bool,
    error: Option<ErrorText>,
    /// Whether there is a screen to go back to (an account exists).
    can_cancel: bool,
    onprovider: EventHandler<ProviderKind>,
    oninput: EventHandler<(Input, String)>,
    ontoggle_servers: EventHandler<()>,
    onsubmit: EventHandler<()>,
    onoauth: EventHandler<()>,
    onpassword_instead: EventHandler<()>,
    onback: EventHandler<()>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let back = step != AddStep::Provider;
    rsx! {
        main { class: "centered",
            div { class: "centered-card form-card",
                header { class: "screen-header",
                    if back {
                        IconButton { icon: IconName::Back, label: s.back, onclick: move |()| onback.call(()) }
                    } else if can_cancel {
                        IconButton { icon: IconName::Close, label: s.cancel, onclick: move |()| oncancel.call(()) }
                    }
                    h1 { class: "screen-title", {s.add_account_title} }
                }
                match step {
                    AddStep::Provider => rsx! { Providers { onprovider } },
                    AddStep::Form => rsx! {
                        PasswordForm { form, errors, show_servers, busy, oninput, ontoggle_servers, onsubmit }
                    },
                    AddStep::OAuth => rsx! {
                        OAuthForm { form, errors, busy, oninput, onoauth, onpassword_instead }
                    },
                }
                if let Some(error) = error {
                    div { class: "form-error", role: "alert",
                        p { {error.headline} }
                        if let Some(detail) = error.detail {
                            p { class: "muted", {detail} }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Providers(onprovider: EventHandler<ProviderKind>) -> Element {
    let s = use_strings();
    let providers = [
        (ProviderKind::Gmail, s.provider_gmail, s.provider_oauth_hint),
        (
            ProviderKind::Outlook,
            s.provider_outlook,
            s.provider_oauth_hint,
        ),
        (
            ProviderKind::Generic,
            s.provider_other,
            s.provider_other_hint,
        ),
    ];
    rsx! {
        div { class: "providers",
            for (provider, name, hint) in providers {
                button {
                    key: "{name}",
                    r#type: "button",
                    class: "provider",
                    onclick: move |_| onprovider.call(provider),
                    span { class: "provider-name", {name} }
                    span { class: "provider-hint", {hint} }
                }
            }
        }
    }
}

#[component]
fn PasswordForm(
    form: AccountForm,
    errors: FieldErrors,
    show_servers: bool,
    busy: bool,
    oninput: EventHandler<(Input, String)>,
    ontoggle_servers: EventHandler<()>,
    onsubmit: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let error = |field| errors.get(&field).map(|error| field_error(s, *error));
    rsx! {
        form {
            class: "account-form",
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
                error: error(Field::Address),
                disabled: busy,
                oninput: move |value| oninput.call((Input::Address, value)),
            }
            TextField {
                id: "name",
                label: s.field_name,
                value: form.name.clone(),
                kind: FieldKind::Text,
                hint: s.field_name_hint,
                disabled: busy,
                oninput: move |value| oninput.call((Input::Name, value)),
            }
            TextField {
                id: "password",
                label: s.field_password,
                value: form.password.clone(),
                kind: FieldKind::Password,
                error: error(Field::Password),
                hint: s.field_password_hint,
                disabled: busy,
                oninput: move |value| oninput.call((Input::Password, value)),
            }
            ServerSettings { form, errors, show_servers, busy, oninput, ontoggle_servers }
            button { r#type: "submit", class: "btn-primary", disabled: busy, "aria-busy": if busy { "true" },
                if busy { {s.connecting} } else { {s.connect} }
            }
        }
    }
}

/// The *Server settings* disclosure and, open, the IMAP and SMTP servers
/// and the login.
#[component]
fn ServerSettings(
    form: AccountForm,
    errors: FieldErrors,
    show_servers: bool,
    busy: bool,
    oninput: EventHandler<(Input, String)>,
    ontoggle_servers: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let error = |field| errors.get(&field).map(|error| field_error(s, *error));
    rsx! {
        button {
            r#type: "button",
            class: "disclosure",
            "aria-expanded": if show_servers { "true" } else { "false" },
            "aria-controls": "servers",
            onclick: move |_| ontoggle_servers.call(()),
            {s.server_settings}
        }
        if show_servers {
            div { id: "servers", class: "servers",
                Server {
                    title: s.imap_server,
                    prefix: "imap",
                    host: form.imap_host.clone(),
                    port: form.imap_port.clone(),
                    security: form.imap_security,
                    host_error: error(Field::ImapHost),
                    port_error: error(Field::ImapPort),
                    inputs: (Input::ImapHost, Input::ImapPort, Input::ImapSecurity),
                    busy,
                    oninput,
                }
                Server {
                    title: s.smtp_server,
                    prefix: "smtp",
                    host: form.smtp_host.clone(),
                    port: form.smtp_port.clone(),
                    security: form.smtp_security,
                    host_error: error(Field::SmtpHost),
                    port_error: error(Field::SmtpPort),
                    inputs: (Input::SmtpHost, Input::SmtpPort, Input::SmtpSecurity),
                    busy,
                    oninput,
                }
                TextField {
                    id: "login",
                    label: s.field_login,
                    value: form.login.clone(),
                    kind: FieldKind::Text,
                    disabled: busy,
                    oninput: move |value| oninput.call((Input::Login, value)),
                }
            }
        }
    }
}

#[component]
fn Server(
    title: &'static str,
    prefix: &'static str,
    host: String,
    port: String,
    security: Security,
    host_error: Option<String>,
    port_error: Option<String>,
    inputs: (Input, Input, Input),
    busy: bool,
    oninput: EventHandler<(Input, String)>,
) -> Element {
    let s = use_strings();
    let (host_input, port_input, security_input) = inputs;
    rsx! {
        fieldset { class: "server",
            legend { {title} }
            div { class: "server-row",
                TextField {
                    id: "{prefix}-host",
                    label: s.field_host,
                    value: host,
                    kind: FieldKind::Text,
                    error: host_error,
                    disabled: busy,
                    oninput: move |value| oninput.call((host_input, value)),
                }
                TextField {
                    id: "{prefix}-port",
                    label: s.field_port,
                    value: port,
                    kind: FieldKind::Number,
                    error: port_error,
                    disabled: busy,
                    oninput: move |value| oninput.call((port_input, value)),
                }
                div { class: "field",
                    label { class: "field-label", r#for: "{prefix}-security", {s.field_security} }
                    select {
                        id: "{prefix}-security",
                        disabled: busy,
                        onchange: move |event| oninput.call((security_input, event.value())),
                        option { value: "tls", selected: security == Security::Tls, {s.security_tls} }
                        option { value: "starttls", selected: security == Security::StartTls, {s.security_starttls} }
                    }
                }
            }
        }
    }
}

#[component]
fn OAuthForm(
    form: AccountForm,
    errors: FieldErrors,
    busy: bool,
    oninput: EventHandler<(Input, String)>,
    onoauth: EventHandler<()>,
    onpassword_instead: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        form {
            class: "account-form",
            "novalidate": true,
            onsubmit: move |event| {
                event.prevent_default();
                onoauth.call(());
            },
            TextField {
                id: "address",
                label: s.field_address,
                value: form.address.clone(),
                kind: FieldKind::Email,
                error: errors.get(&Field::Address).map(|error| field_error(s, *error)),
                disabled: busy,
                oninput: move |value| oninput.call((Input::Address, value)),
            }
            if busy {
                p { class: "muted", role: "status", {s.oauth_waiting} }
            }
            PrimaryButton { label: s.continue_in_browser, busy, onclick: move |()| onoauth.call(()) }
            TextButton { label: s.use_password_instead, onclick: move |()| onpassword_instead.call(()) }
        }
    }
}

fn field_error(s: &Strings, error: FieldError) -> String {
    match error {
        FieldError::Required => s.error_required,
        FieldError::BadAddress => s.error_address,
        FieldError::BadHost => s.error_host,
        FieldError::BadPort => s.error_port,
    }
    .to_owned()
}
