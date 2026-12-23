//! The fields that the forms for a new and a connected account share.

use dioxus::prelude::*;
use pulse_core::model::Security;

use crate::components::{FieldKind, Icon, IconName, Select, TextField};
use crate::context::use_strings;
use crate::i18n::{ErrorText, Strings};
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors, Input};
use crate::view::history::HistoryDepth;
use crate::view::settings::index_of;

/// The securities the select offers, in its order.
const SECURITIES: [Security; 2] = [Security::Tls, Security::StartTls];

/// How much of the mailbox's history to download.
#[component]
pub(super) fn HistoryField(
    history: HistoryDepth,
    busy: bool,
    oninput: EventHandler<(Input, String)>,
) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "setting",
            Select {
                label: s.field_history,
                options: HistoryDepth::CHOICES.map(|choice| choice.label(s).to_owned()).to_vec(),
                selected: index_of(&HistoryDepth::CHOICES, &history),
                disabled: busy,
                onselect: move |index: usize| oninput.call((Input::History, index.to_string())),
            }
            p { class: "setting-note", {s.field_history_hint} }
        }
    }
}

/// The *Server settings* disclosure, which names the servers in use, and, open, the IMAP and SMTP servers and the login.
#[component]
pub(super) fn ServerSettings(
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

/// Why the form was refused, above its button.
#[component]
pub(super) fn FormError(error: ErrorText) -> Element {
    rsx! {
        div { class: "form-error", role: "alert",
            p { {error.headline} }
            if let Some(detail) = error.detail {
                p { class: "muted", {detail} }
            }
        }
    }
}

/// What is wrong with a field, for the user.
pub(super) fn field_error(s: &Strings, error: FieldError) -> String {
    match error {
        FieldError::Required => s.error_required,
        FieldError::BadAddress => s.error_address,
        FieldError::BadHost => s.error_host,
        FieldError::BadPort => s.error_port,
        FieldError::Refused => s.error_password_refused,
    }
    .to_owned()
}
