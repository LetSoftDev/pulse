//! The *General*, *Messages*, *Notifications* and *Storage* groups.

use dioxus::prelude::*;
use pulse_core::model::{Category, NotificationSettings};

use crate::components::{PillSelect, SettingRow, SettingsGroup, SoftButton, Switch};
use crate::context::use_strings;
use crate::view::settings::{
    CACHE_CHOICES, CONTENTS, SettingChange, cache_choice, cache_label, index_of,
};

/// What notifications show, and for which categories (plan U36).
#[component]
pub(super) fn NotificationsGroup(
    notifications: NotificationSettings,
    onchange: EventHandler<SettingChange>,
) -> Element {
    let s = use_strings();
    let switches = [
        (Category::Chat, s.category_chats, s.notify_chats_about),
        (Category::OtherMail, s.category_other, s.notify_other_about),
        (
            Category::Newsletter,
            s.category_newsletters,
            s.notify_newsletters_about,
        ),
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

/// How Pulse behaves on this Mac. `contacts_refused`: macOS does not let it
/// read the contacts the user wants to see. There is no switch for the default mail
/// app: macOS knows no "none", only another app.
#[component]
pub(super) fn GeneralGroup(
    open_at_login: bool,
    show_contacts: bool,
    contacts_refused: bool,
    is_default_mail: Option<bool>,
    onchange: EventHandler<SettingChange>,
    ondefaultmail: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        SettingsGroup { id: "settings-general", title: s.general,
            div { class: "settings-card",
                Switch {
                    label: s.open_at_login,
                    note: s.open_at_login_about,
                    checked: open_at_login,
                    onchange: move |on: bool| onchange.call(SettingChange::OpenAtLogin(on)),
                }
                Switch {
                    label: s.show_contacts,
                    note: if show_contacts && contacts_refused { s.show_contacts_refused } else { s.show_contacts_about },
                    checked: show_contacts,
                    onchange: move |on: bool| onchange.call(SettingChange::ShowContacts(on)),
                }
                match is_default_mail {
                    Some(true) => rsx! {
                        SettingRow { title: s.default_mail, note: s.default_mail_is_pulse }
                    },
                    Some(false) => rsx! {
                        SettingRow { title: s.default_mail, note: s.default_mail_about,
                            SoftButton { label: s.default_mail_use, onclick: ondefaultmail }
                        }
                    },
                    None => rsx! {},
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
