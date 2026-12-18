//! The *Notifications*, *Storage* and *Appearance* groups.

use dioxus::prelude::*;
use pulse_core::model::{Category, LanguageSetting, NotificationSettings, Theme};

use crate::components::{Segmented, Select, Switch};
use crate::context::use_strings;
use crate::view::settings::{
    CACHE_CHOICES, CONTENTS, LANGUAGES, SettingChange, THEMES, cache_choice, cache_label, index_of,
};

/// What notifications show, and for which categories (plan U36).
#[component]
pub(super) fn NotificationsGroup(
    notifications: NotificationSettings,
    onchange: EventHandler<SettingChange>,
) -> Element {
    let s = use_strings();
    let switches = [
        (Category::Chat, s.category_chats),
        (Category::OtherMail, s.category_other),
        (Category::Newsletter, s.category_newsletters),
    ];
    rsx! {
        section { class: "settings-group", "aria-labelledby": "settings-notifications",
            h3 { id: "settings-notifications", {s.notifications} }
            Select {
                label: s.notify_content,
                options: vec![
                    s.notify_sender_and_text.to_owned(),
                    s.notify_sender_only.to_owned(),
                    s.notify_nothing.to_owned(),
                ],
                selected: index_of(&CONTENTS, &notifications.content),
                onselect: move |index: usize| onchange.call(SettingChange::Content(CONTENTS[index])),
            }
            div { class: "setting", role: "group", "aria-labelledby": "settings-notify-for",
                span { id: "settings-notify-for", class: "setting-label", {s.notify_for} }
                for (category, label) in switches {
                    Switch {
                        key: "{category:?}",
                        label,
                        checked: notifications.notifies(category),
                        onchange: move |on: bool| onchange.call(SettingChange::Notify(category, on)),
                    }
                }
            }
        }
    }
}

/// The attachment cache limit (plan U37).
#[component]
pub(super) fn StorageGroup(cache_bytes: u64, onchange: EventHandler<SettingChange>) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "settings-group", "aria-labelledby": "settings-storage",
            h3 { id: "settings-storage", {s.storage} }
            Select {
                label: s.cache_limit,
                options: CACHE_CHOICES.iter().map(|bytes| cache_label(*bytes, s)).collect::<Vec<_>>(),
                selected: cache_choice(cache_bytes),
                onselect: move |index: usize| onchange.call(SettingChange::CacheBytes(CACHE_CHOICES[index])),
            }
            p { class: "setting-note", {s.cache_note} }
        }
    }
}

/// Theme and language.
#[component]
pub(super) fn AppearanceGroup(
    theme: Theme,
    language: LanguageSetting,
    onchange: EventHandler<SettingChange>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "settings-group", "aria-labelledby": "settings-appearance",
            h3 { id: "settings-appearance", {s.appearance} }
            div { class: "setting",
                span { class: "setting-label", {s.theme} }
                Segmented {
                    label: s.theme,
                    options: vec![s.theme_system.to_owned(), s.theme_light.to_owned(), s.theme_dark.to_owned()],
                    selected: index_of(&THEMES, &theme),
                    onselect: move |index: usize| onchange.call(SettingChange::Theme(THEMES[index])),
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
                    selected: index_of(&LANGUAGES, &language),
                    onselect: move |index: usize| onchange.call(SettingChange::Language(LANGUAGES[index])),
                }
            }
        }
    }
}
