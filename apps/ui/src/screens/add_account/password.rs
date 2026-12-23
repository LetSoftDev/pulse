//! P04: the password form and its server settings.

use dioxus::prelude::*;
use pulse_core::model::{ProviderKind, Security};

use super::{FormError, field_error};
use crate::components::{FieldKind, Icon, IconName, Select, TextField};
use crate::context::use_strings;
use crate::i18n::ErrorText;
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors, Input};

/// The securities the select offers, in its order.
const SECURITIES: [Security; 2] = [Security::Tls, Security::StartTls];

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

/// The *Server settings* disclosure, which names the servers *Connect*
/// will use, and, open, the IMAP and SMTP servers and the login.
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
    let servers = form.servers().map_or_else(
        || s.servers_from_address.to_owned(),
        |(imap, smtp)| format!("{imap}, {smtp}"),
    );
    rsx! {
        button {
            r#type: "button",
            class: "disclosure",
            "aria-expanded": if show_servers { "true" } else { "false" },
            "aria-controls": "servers",
            onclick: move |_| ontoggle_servers.call(()),
            span { class: "disclosure-text",
                span { class: "disclosure-title", {s.server_settings} }
                span { class: "disclosure-note", {servers} }
            }
            Icon { name: if show_servers { IconName::Up } else { IconName::Down }, size: 22 }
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
                    hint: s.field_login_hint,
                    placeholder: form.address.clone(),
                    optional: true,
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
    let names = SECURITIES.map(|security| match security {
        Security::Tls => s.security_tls.to_owned(),
        Security::StartTls => s.security_starttls.to_owned(),
    });
    let chosen = SECURITIES.iter().position(|one| *one == security);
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
                Select {
                    label: s.field_security,
                    options: names.to_vec(),
                    selected: chosen.unwrap_or(0),
                    disabled: busy,
                    onselect: move |index: usize| {
                        if let Some(security) = SECURITIES.get(index) {
                            oninput.call((security_input, security.as_str().to_owned()));
                        }
                    },
                }
            }
        }
    }
}
