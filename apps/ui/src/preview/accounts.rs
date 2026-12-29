//! The account screens of the gallery: connecting mail (P02–P04) and the
//! settings of a connected account.

use dioxus::prelude::*;
use pulse_core::EmailAddress;
use pulse_core::model::{
    AccountActivity, Endpoint, FoundServers, MailServers, ProviderKind, Security,
};

use super::fixtures::account;
use super::gallery::list;
use crate::context::use_strings;
use crate::i18n::error_text;
use crate::screens::{
    AddAccountScreen, AddStep, BrowserSignIn, DesktopLayout, EditAccountPane, Tab,
};
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors};

/// The add-account screen at `step`; `browser`: this build signs in to
/// Google and Microsoft in the browser.
fn add_account_at(step: AddStep, form: AccountForm, busy: bool, browser: bool) -> Element {
    add_account_with(step, form, FieldErrors::new(), busy, browser)
}

fn add_account_with(
    step: AddStep,
    form: AccountForm,
    errors: FieldErrors,
    busy: bool,
    browser: bool,
) -> Element {
    let s = use_strings();
    let failed = errors.contains_key(&Field::ImapPort);
    let check_servers = form.has_found_servers();
    let error = failed.then(|| error_text(s, &pulse_core::CoreError::Network("down".into())));
    rsx! {
        AddAccountScreen {
            step,
            form,
            show_servers: failed || check_servers,
            check_servers,
            errors,
            busy,
            error,
            browser_sign_in: BrowserSignIn { gmail: browser, outlook: browser },
            about_open: false,
            onprovider: |_| {},
            onabout: |()| {},
            oninput: |_| {},
            ontoggle_servers: |()| {},
            onsubmit: |()| {},
            onoauth: |()| {},
            oncancel_oauth: |()| {},
            onpassword_instead: |()| {},
            onback: |()| {},
        }
    }
}

pub(super) fn add_account() -> Element {
    let form = AccountForm::for_provider(ProviderKind::Generic);
    add_account_at(AddStep::Provider, form, false, true)
}

/// A build without OAuth clients: app passwords.
pub(super) fn add_account_no_browser() -> Element {
    let form = AccountForm::for_provider(ProviderKind::Generic);
    add_account_at(AddStep::Provider, form, false, false)
}

/// Adding another account: next to the chat list.
pub(super) fn add_account_second() -> Element {
    rsx! {
        DesktopLayout {
            list: list(false, Tab::Settings),
            pane: add_account_servers(),
        }
    }
}

fn typed_form() -> AccountForm {
    let mut form = AccountForm::for_provider(ProviderKind::Generic);
    form.address = "anna@studio.example".into();
    form.password = "synthetic-password".into();
    form
}

pub(super) fn add_account_form() -> Element {
    add_account_at(AddStep::Form, typed_form(), false, true)
}

pub(super) fn add_account_refused() -> Element {
    let errors = FieldErrors::from([(Field::Password, FieldError::Refused)]);
    add_account_with(AddStep::Form, typed_form(), errors, false, true)
}

pub(super) fn add_account_servers() -> Element {
    let mut form = typed_form();
    form.suggest_servers();
    form.imap_port = "99999".into();
    let errors = FieldErrors::from([(Field::ImapPort, FieldError::BadPort)]);
    add_account_with(AddStep::Form, form, errors, false, true)
}

/// The domain announced servers of another company.
pub(super) fn add_account_check() -> Element {
    let server = |host: &str, port| Endpoint {
        host: host.into(),
        port,
        security: Security::Tls,
    };
    let mut form = typed_form();
    form.apply_search(Some(FoundServers {
        servers: MailServers {
            imap: server("imap.hosting.example", 993),
            smtp: server("smtp.hosting.example", 465),
            login: None,
        },
        confirm: true,
    }));
    add_account_at(AddStep::Form, form, false, true)
}

fn gmail_form() -> AccountForm {
    let mut form = AccountForm::for_provider(ProviderKind::Gmail);
    form.address = "anna@gmail.example".into();
    form
}

pub(super) fn add_account_oauth() -> Element {
    add_account_at(AddStep::OAuth, gmail_form(), false, true)
}

pub(super) fn add_account_waiting() -> Element {
    add_account_at(AddStep::OAuth, gmail_form(), true, true)
}

/// The settings of a connected account. `in_browser`: it signs in in the
/// browser.
fn edit_account_with(in_browser: bool) -> Element {
    let mut view = account("work@company.example", AccountActivity::Idle);
    if !in_browser {
        view.account.aliases = EmailAddress::parse("nina@studio.example")
            .into_iter()
            .collect();
        view.account.signature = Some("Nina Weber\nStudio North".into());
    }
    rsx! {
        DesktopLayout {
            list: list(false, Tab::Settings),
            pane: rsx! {
                EditAccountPane {
                    form: AccountForm::for_account(&view.account),
                    in_browser,
                    errors: FieldErrors::new(),
                    show_servers: !in_browser,
                    busy: false,
                    error: None,
                    oninput: |_| {},
                    onaddress: |_| {},
                    ontoggle_servers: |()| {},
                    onsave: |()| {},
                    oncancel: |()| {},
                }
            },
        }
    }
}

pub(super) fn edit_account() -> Element {
    edit_account_with(false)
}

pub(super) fn edit_account_browser() -> Element {
    edit_account_with(true)
}
