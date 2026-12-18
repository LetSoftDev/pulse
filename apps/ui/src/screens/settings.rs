//! Settings in M3.1 (plan U19): accounts, theme, language.

use dioxus::prelude::*;
use pulse_core::model::{LanguageSetting, Theme};

use crate::components::{Segmented, TextButton};
use crate::context::use_strings;
use crate::view::accounts::AccountRowView;

const THEMES: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];
const LANGUAGES: [LanguageSetting; 3] = [
    LanguageSetting::System,
    LanguageSetting::English,
    LanguageSetting::Russian,
];

/// The settings pane.
#[component]
pub fn SettingsPane(
    accounts: Vec<AccountRowView>,
    theme: Theme,
    language: LanguageSetting,
    onadd: EventHandler<()>,
    ontheme: EventHandler<Theme>,
    onlanguage: EventHandler<LanguageSetting>,
) -> Element {
    let s = use_strings();
    let theme_index = THEMES.iter().position(|t| *t == theme).unwrap_or(0);
    let language_index = LANGUAGES.iter().position(|l| *l == language).unwrap_or(0);
    rsx! {
        section { class: "conversation settings", "aria-label": s.settings,
            h2 { class: "conversation-title", {s.settings} }
            div { class: "settings-body",
                section { class: "settings-group", "aria-labelledby": "settings-accounts",
                    h3 { id: "settings-accounts", {s.accounts} }
                    ul { class: "account-list",
                        for account in accounts {
                            li { key: "{account.id}", class: "account-row",
                                span { class: "account-address", {account.address} }
                                span {
                                    class: if account.needs_attention { "account-state danger" } else { "account-state" },
                                    {account.state}
                                }
                            }
                        }
                    }
                    TextButton { label: s.add_account, onclick: move |()| onadd.call(()) }
                }
                section { class: "settings-group", "aria-labelledby": "settings-appearance",
                    h3 { id: "settings-appearance", {s.appearance} }
                    div { class: "setting",
                        span { class: "setting-label", {s.theme} }
                        Segmented {
                            label: s.theme,
                            options: vec![s.theme_system.to_owned(), s.theme_light.to_owned(), s.theme_dark.to_owned()],
                            selected: theme_index,
                            onselect: move |index: usize| ontheme.call(THEMES[index]),
                        }
                    }
                    div { class: "setting",
                        span { class: "setting-label", {s.language} }
                        Segmented {
                            label: s.language,
                            options: vec![
                                s.language_system.to_owned(),
                                s.language_english.to_owned(),
                                s.language_russian.to_owned(),
                            ],
                            selected: language_index,
                            onselect: move |index: usize| onlanguage.call(LANGUAGES[index]),
                        }
                    }
                }
            }
        }
    }
}
