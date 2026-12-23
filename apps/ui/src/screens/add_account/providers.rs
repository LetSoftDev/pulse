//! P02: choosing the provider.

use dioxus::prelude::*;
use pulse_core::model::ProviderKind;

use super::{BrowserSignIn, provider_name};
use crate::components::{Icon, IconName};
use crate::context::use_strings;
use crate::i18n::Strings;

/// The three providers.
#[component]
pub fn Providers(
    browser_sign_in: BrowserSignIn,
    onprovider: EventHandler<ProviderKind>,
) -> Element {
    let s = use_strings();
    let all = [
        ProviderKind::Gmail,
        ProviderKind::Outlook,
        ProviderKind::Generic,
    ];
    rsx! {
        div { class: "providers",
            for provider in all {
                button {
                    key: "{provider_name(s, provider)}",
                    r#type: "button",
                    class: "provider",
                    disabled: !browser_sign_in.offers(provider),
                    onclick: move |_| onprovider.call(provider),
                    ProviderMark { provider }
                    span { class: "provider-text",
                        span { class: "provider-name", {provider_name(s, provider)} }
                        span { class: "provider-hint", {hint(s, provider, browser_sign_in)} }
                    }
                    if browser_sign_in.offers(provider) {
                        Icon { name: IconName::Next, size: 22 }
                    }
                }
            }
        }
    }
}

/// What happens to the password (`in_browser`: it is typed there, not
/// here) and, opened, to the data.
#[component]
pub fn PrivacyNote(in_browser: bool, about_open: bool, onabout: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        footer { class: "connect-footer",
            p { class: "connect-note",
                Icon { name: IconName::Lock, size: 18 }
                span { {if in_browser { s.browser_note } else { s.password_note }} }
            }
            button {
                r#type: "button",
                class: "connect-about",
                "aria-expanded": if about_open { "true" } else { "false" },
                "aria-controls": "data-info",
                onclick: move |_| onabout.call(()),
                {s.data_info_button}
            }
            if about_open {
                p { id: "data-info", class: "data-info", role: "note", {s.data_info_text} }
            }
        }
    }
}

const fn hint(s: &Strings, provider: ProviderKind, browser: BrowserSignIn) -> &'static str {
    match provider {
        ProviderKind::Generic => s.provider_other_hint,
        ProviderKind::Gmail if browser.gmail => s.provider_gmail_hint,
        ProviderKind::Gmail => s.provider_app_password_hint,
        ProviderKind::Outlook if browser.outlook => s.provider_outlook_hint,
        ProviderKind::Outlook => s.provider_unavailable_hint,
    }
}

/// The round mark of a provider: its initial, or an @ (no logos: they are
/// the providers' trademarks).
#[component]
pub fn ProviderMark(provider: ProviderKind) -> Element {
    rsx! {
        span { class: "provider-mark", "aria-hidden": "true",
            match provider {
                ProviderKind::Gmail => rsx! { "G" },
                ProviderKind::Outlook => rsx! { "O" },
                ProviderKind::Generic => rsx! { Icon { name: IconName::At } },
            }
        }
    }
}
