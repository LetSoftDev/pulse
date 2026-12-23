//! P02–P04 Connect email: the provider, then the browser sign-in or the
//! password form (with the servers).

mod browser;
mod password;
mod providers;

use dioxus::prelude::*;
use pulse_core::model::ProviderKind;

use self::browser::{BrowserForm, BrowserWaiting};
use self::password::PasswordForm;
use self::providers::{PrivacyNote, Providers};
use crate::components::{BackButton, Logo};
use crate::context::use_strings;
use crate::i18n::{ErrorText, Strings};
use crate::view::account_form::{AccountForm, FieldError, FieldErrors, Input};

/// Where the screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddStep {
    /// Choosing Gmail, Outlook or another server.
    Provider,
    /// The password form.
    Form,
    /// The browser sign-in (Gmail, Outlook): the address, then waiting.
    OAuth,
}

/// Which providers this build signs in to in the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrowserSignIn {
    /// Google.
    pub gmail: bool,
    /// Microsoft.
    pub outlook: bool,
}

impl BrowserSignIn {
    /// Whether `provider` is signed in to in the browser.
    #[must_use]
    pub const fn covers(self, provider: ProviderKind) -> bool {
        match provider {
            ProviderKind::Gmail => self.gmail,
            ProviderKind::Outlook => self.outlook,
            ProviderKind::Generic => false,
        }
    }

    /// Whether accounts at `provider` can be added at all: Microsoft
    /// takes no passwords from mail apps any more, app passwords included.
    #[must_use]
    pub const fn offers(self, provider: ProviderKind) -> bool {
        self.outlook || !matches!(provider, ProviderKind::Outlook)
    }
}

/// The add-account screen. `busy`: the account is being added; in the
/// browser sign-in that shows the waiting card.
#[component]
pub fn AddAccountScreen(
    step: AddStep,
    form: AccountForm,
    errors: FieldErrors,
    show_servers: bool,
    /// The servers belong to another company than the address: asks the
    /// user to look at them.
    #[props(default)]
    check_servers: bool,
    busy: bool,
    error: Option<ErrorText>,
    browser_sign_in: BrowserSignIn,
    about_open: bool,
    onprovider: EventHandler<ProviderKind>,
    onabout: EventHandler<()>,
    oninput: EventHandler<(Input, String)>,
    ontoggle_servers: EventHandler<()>,
    onsubmit: EventHandler<()>,
    /// *Continue in browser* and *Open browser again*.
    onoauth: EventHandler<()>,
    /// *Cancel* while waiting for the browser.
    oncancel_oauth: EventHandler<()>,
    onpassword_instead: EventHandler<()>,
    /// *Back*: to the providers, or out of the screen.
    onback: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let provider = form.provider;
    let (title, lead) = heading(s, step, provider);
    rsx! {
        div { class: "connect",
            BackButton { label: s.back, onclick: move |()| onback.call(()) }
            main { class: if step == AddStep::Form { "connect-main form" } else { "connect-main" },
                header { class: "connect-header",
                    Logo { size: if step == AddStep::Form { 44 } else { 52 }, label: s.app_name }
                    h1 { class: "connect-title", {title} }
                    p { class: "connect-lead", {lead} }
                }
                match step {
                    AddStep::Provider => rsx! {
                        Providers { browser_sign_in, onprovider }
                    },
                    AddStep::Form => rsx! {
                        PasswordForm { form, errors, show_servers, check_servers, busy, error, oninput, ontoggle_servers, onsubmit }
                    },
                    AddStep::OAuth if busy => rsx! {
                        BrowserWaiting { provider, onagain: onoauth, oncancel: oncancel_oauth }
                    },
                    AddStep::OAuth => rsx! {
                        BrowserForm { form, errors, error, oninput, onoauth, onpassword_instead }
                    },
                }
                if step != AddStep::Form {
                    PrivacyNote {
                        in_browser: step == AddStep::OAuth || (browser_sign_in.gmail && browser_sign_in.outlook),
                        about_open,
                        onabout,
                    }
                }
            }
        }
    }
}

/// The title and the line under it.
const fn heading(
    s: &Strings,
    step: AddStep,
    provider: ProviderKind,
) -> (&'static str, &'static str) {
    match (step, provider) {
        (AddStep::Provider | AddStep::OAuth, _) => (s.connect_title, s.connect_lead),
        (AddStep::Form, ProviderKind::Generic) => (s.provider_other, s.password_lead),
        (AddStep::Form, _) => (provider_name(s, provider), s.app_password_lead),
    }
}

const fn provider_name(s: &Strings, provider: ProviderKind) -> &'static str {
    match provider {
        ProviderKind::Gmail => s.provider_gmail,
        ProviderKind::Outlook => s.provider_outlook,
        ProviderKind::Generic => s.provider_other,
    }
}

/// Why the account was not added, above the form's button.
#[component]
fn FormError(error: ErrorText) -> Element {
    rsx! {
        div { class: "form-error", role: "alert",
            p { {error.headline} }
            if let Some(detail) = error.detail {
                p { class: "muted", {detail} }
            }
        }
    }
}

fn field_error(s: &Strings, error: FieldError) -> String {
    match error {
        FieldError::Required => s.error_required,
        FieldError::BadAddress => s.error_address,
        FieldError::BadHost => s.error_host,
        FieldError::BadPort => s.error_port,
        FieldError::Refused => s.error_password_refused,
    }
    .to_owned()
}
