//! The *End-to-end encryption* group (ADR 0025): for each account *Turn
//! on…*, or its key and what can be done with it. Marked as experimental until an
//! independent audit (technical specification, AC-04).

use dioxus::prelude::*;

use crate::components::{SettingsGroup, SoftButton};
use crate::context::use_strings;
use crate::view::encryption::{EncryptionRowView, KeyRequest};

/// The accounts' keys. `oncopy` opens the export form, whose file holds
/// them.
#[component]
pub(super) fn EncryptionGroup(
    accounts: Vec<EncryptionRowView>,
    /// An export runs.
    busy: bool,
    onkey: EventHandler<KeyRequest>,
    oncopy: EventHandler<()>,
) -> Element {
    let s = use_strings();
    if accounts.is_empty() {
        return rsx! {};
    }
    rsx! {
        SettingsGroup {
            id: "settings-encryption",
            title: s.encryption_title,
            note: s.encryption_note.to_owned(),
            ul { class: "settings-card",
                for account in accounts {
                    EncryptionRow { key: "{account.id}", account, busy, onkey, oncopy }
                }
            }
        }
    }
}

#[component]
fn EncryptionRow(
    account: EncryptionRowView,
    busy: bool,
    onkey: EventHandler<KeyRequest>,
    oncopy: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let id = account.id;
    let named = |label: &str| format!("{label} {}", account.address);
    rsx! {
        li { class: "setting-row",
            div { class: "setting-text",
                span { class: "setting-title address", {account.address.clone()} }
                if let Some(fingerprint) = account.fingerprint.clone() {
                    span { class: "setting-about", {s.encryption_on} }
                    span { class: "fingerprint", {fingerprint} }
                    span { class: "setting-about", {s.encryption_copy_note} }
                } else {
                    span { class: "setting-about", {s.encryption_off} }
                }
            }
            if account.fingerprint.is_some() {
                div { class: "setting-buttons",
                    SoftButton {
                        label: s.encryption_save_copy,
                        aria_label: named(s.encryption_save_copy),
                        disabled: busy,
                        onclick: move |()| oncopy.call(()),
                    }
                    SoftButton {
                        label: s.encryption_save_public,
                        aria_label: named(s.encryption_save_public),
                        onclick: move |()| onkey.call(KeyRequest::SavePublic(id)),
                    }
                    SoftButton {
                        label: s.encryption_replace,
                        aria_label: named(s.encryption_replace),
                        disabled: busy,
                        onclick: move |()| onkey.call(KeyRequest::Replace(id)),
                    }
                }
            } else {
                SoftButton {
                    label: s.encryption_open,
                    aria_label: named(s.encryption_open),
                    onclick: move |()| onkey.call(KeyRequest::TurnOn(id)),
                }
            }
        }
    }
}
