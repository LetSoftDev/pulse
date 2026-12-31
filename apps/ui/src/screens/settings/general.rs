//! The *General*, *Messages*, *Notifications* and *Storage* groups.

use dioxus::prelude::*;
use pulse_core::model::{AutoLock, Category, NotificationSettings};

use crate::components::{PillSelect, SettingRow, SettingsGroup, SoftButton, Switch};
use crate::context::use_strings;
use crate::view::app_lock::{AUTO_LOCKS, OwnerQuestion, auto_lock_label, lock_note};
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
/// read the contacts the user wants to see. `lock` is when Pulse locks,
/// and `owner_question` stands before it changes. There is no switch for the default mail
/// app: macOS knows no "none", only another app.
#[component]
pub(super) fn GeneralGroup(
    open_at_login: bool,
    show_contacts: bool,
    contacts_refused: bool,
    lock: AutoLock,
    owner_question: OwnerQuestion,
    onlock: EventHandler<AutoLock>,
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
                SettingRow { title: s.app_lock, note: lock_note(owner_question, s),
                    // A new list each time: after a no it must not keep what
                    // the user picked.
                    for asking in [owner_question == OwnerQuestion::Asking] {
                        PillSelect {
                            key: "{asking}",
                            label: s.app_lock,
                            options: AUTO_LOCKS.map(|auto| auto_lock_label(auto, s).to_owned()).to_vec(),
                            selected: index_of(&AUTO_LOCKS, &lock),
                            disabled: asking,
                            onselect: move |index: usize| onlock.call(AUTO_LOCKS[index]),
                        }
                    }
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

#[cfg(test)]
mod tests {
    use dioxus::dioxus_core::{Mutation, Mutations};

    use super::*;
    use crate::i18n::Language;

    /// After a no the page would keep showing what the user picked: `selected`
    /// is what it was before, so there would be nothing to draw.
    #[test]
    fn the_choice_of_the_lock_is_drawn_anew_for_each_question() {
        let mut dom = VirtualDom::new(|| {
            use_context_provider(|| Signal::new(Language::English));
            let question = use_context_provider(|| Signal::new(OwnerQuestion::Idle));
            rsx! {
                GeneralGroup {
                    open_at_login: false,
                    show_contacts: false,
                    contacts_refused: false,
                    lock: AutoLock::Off,
                    owner_question: question(),
                    onlock: |_| {},
                    is_default_mail: None,
                    onchange: |_| {},
                    ondefaultmail: |()| {},
                }
            }
        });
        dom.rebuild(&mut Mutations::default());
        for question in [OwnerQuestion::Asking, OwnerQuestion::Idle] {
            dom.in_scope(ScopeId::APP, || {
                consume_context::<Signal<OwnerQuestion>>().set(question);
            });
            let mut drawn = Mutations::default();
            dom.render_immediate(&mut drawn);
            let anew = drawn
                .edits
                .iter()
                .any(|edit| matches!(edit, Mutation::LoadTemplate { .. }));
            assert!(anew, "{question:?}: {:?}", drawn.edits);
        }
    }
}
