//! Settings (plan U19, U35–U37): accounts, notifications, storage,
//! theme and language.

mod accounts;
mod general;

use dioxus::prelude::*;
use pulse_core::AccountId;
use pulse_core::model::Settings;

use crate::context::use_strings;
use crate::view::accounts::AccountRowView;
use crate::view::removal::Removal;
use crate::view::settings::SettingChange;

use accounts::AccountsGroup;
use general::{AppearanceGroup, NotificationsGroup, StorageGroup};

/// The settings pane. `removals` are accounts being removed (they have
/// left `accounts`); `notice` is the pane's notice line.
#[component]
pub fn SettingsPane(
    accounts: Vec<AccountRowView>,
    removals: Vec<Removal>,
    settings: Settings,
    notice: Option<String>,
    onadd: EventHandler<()>,
    onremove: EventHandler<AccountId>,
    onchange: EventHandler<SettingChange>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "conversation settings", "aria-label": s.settings,
            h2 { class: "conversation-title", {s.settings} }
            if let Some(notice) = notice {
                p { class: "notice settings-notice", role: "status", {notice} }
            }
            div { class: "settings-body",
                AccountsGroup { accounts, removals, onadd, onremove }
                NotificationsGroup { notifications: settings.notifications, onchange }
                StorageGroup { cache_bytes: settings.attachment_cache_bytes, onchange }
                AppearanceGroup { theme: settings.theme, language: settings.language, onchange }
            }
        }
    }
}
