//! Settings (plan U19, U35–U37): accounts, notifications, storage,
//! theme and language.

mod accounts;
mod general;

use dioxus::prelude::*;
use pulse_core::model::Settings;

use crate::context::use_strings;
use crate::view::accounts::AccountRowView;
use crate::view::settings::SettingChange;

use accounts::AccountsGroup;
use general::{AppearanceGroup, NotificationsGroup, StorageGroup};

/// The settings pane.
#[component]
pub fn SettingsPane(
    accounts: Vec<AccountRowView>,
    settings: Settings,
    onadd: EventHandler<()>,
    onchange: EventHandler<SettingChange>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "conversation settings", "aria-label": s.settings,
            h2 { class: "conversation-title", {s.settings} }
            div { class: "settings-body",
                AccountsGroup { accounts, onadd }
                NotificationsGroup { notifications: settings.notifications, onchange }
                StorageGroup { cache_bytes: settings.attachment_cache_bytes, onchange }
                AppearanceGroup { theme: settings.theme, language: settings.language, onchange }
            }
        }
    }
}
