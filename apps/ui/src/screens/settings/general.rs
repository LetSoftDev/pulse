//! The *Messages*, *Notifications*, *Storage* and *Appearance* groups.

use dioxus::prelude::*;
use pulse_core::model::{Category, LanguageSetting, NotificationSettings, Theme};

use crate::components::{PillSelect, Segmented, SettingRow, SettingsGroup, Switch};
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
        (Category::Chat, s.category_chats, Some(s.notify_chats_about)),
        (
            Category::OtherMail,
            s.category_other,
            Some(s.notify_other_about),
        ),
        (Category::Newsletter, s.category_newsletters, None),
    ];
    rsx! {
        SettingsGroup { id: "settings-notifications", title: s.notifications,
            div { class: "settings-card",
                SettingRow { title: s.notify_content, note: s.notify_content_about,
                    PillSelect {
                        label: s.notify_content,
                        options: vec![
                            s.notify_sender_and_text.to_owned(),
                            s.notify_sender_only.to_owned(),
                            s.notify_nothing.to_owned(),
                        ],
                        selected: index_of(&CONTENTS, &notifications.content),
                        onselect: move |index: usize| onchange.call(SettingChange::Content(CONTENTS[index])),
                    }
                }
                for (category, label, note) in switches {
                    Switch {
                        key: "{category:?}",
                        label,
                        note,
                        checked: notifications.notifies(category),
                        onchange: move |on: bool| onchange.call(SettingChange::Notify(category, on)),
                    }
                }
            }
        }
    }
}

/// How messages are sent.
#[component]
pub(super) fn MessagesGroup(undo_send: bool, onchange: EventHandler<SettingChange>) -> Element {
    let s = use_strings();
    rsx! {
        SettingsGroup { id: "settings-messages", title: s.messages,
            div { class: "settings-card",
                Switch {
                    label: s.undo_send,
                    note: s.undo_send_about,
                    checked: undo_send,
                    onchange: move |on: bool| onchange.call(SettingChange::UndoSend(on)),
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
        SettingsGroup { id: "settings-storage", title: s.storage, note: s.cache_note,
            div { class: "settings-card",
                SettingRow { title: s.cache_limit,
                    PillSelect {
                        label: s.cache_limit,
                        options: CACHE_CHOICES.iter().map(|bytes| cache_label(*bytes, s)).collect::<Vec<_>>(),
                        selected: cache_choice(cache_bytes),
                        onselect: move |index: usize| onchange.call(SettingChange::CacheBytes(CACHE_CHOICES[index])),
                    }
                }
            }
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
        SettingsGroup { id: "settings-appearance", title: s.appearance,
            div { class: "settings-card",
                SettingRow { title: s.theme,
                    Segmented {
                        label: s.theme,
                        options: vec![s.theme_system.to_owned(), s.theme_light.to_owned(), s.theme_dark.to_owned()],
                        selected: index_of(&THEMES, &theme),
                        onselect: move |index: usize| onchange.call(SettingChange::Theme(THEMES[index])),
                    }
                }
                SettingRow { title: s.language,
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
}
