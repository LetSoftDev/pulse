//! Settings (plan U19, U26–U29, U35–U37): accounts, notifications,
//! storage, remote images, theme and language, and the user's data.

mod accounts;
mod data;
mod general;
mod images;

use dioxus::prelude::*;
use pulse_core::AccountId;
use pulse_core::model::{ImageSender, Settings};

use crate::context::use_strings;
use crate::view::accounts::AccountRowView;
use crate::view::export::ExportForm;
use crate::view::image_senders::ImageSenderRow;
use crate::view::removal::Removal;
use crate::view::settings::SettingChange;

use accounts::AccountsGroup;
use data::DataGroup;
pub use data::ExportInput;
use general::{AppearanceGroup, NotificationsGroup, StorageGroup};
use images::ImageSendersGroup;

/// The settings pane. `removals` are accounts being removed (they have
/// left `accounts`); `image_senders` are those whose remote images load,
/// and `onforget` takes one off; `notice` is the pane's notice line; `export` is the
/// export form of *Your data*; `onwipe` asks to delete all local data.
#[component]
pub fn SettingsPane(
    accounts: Vec<AccountRowView>,
    removals: Vec<Removal>,
    settings: Settings,
    image_senders: Vec<ImageSenderRow>,
    notice: Option<String>,
    onadd: EventHandler<()>,
    onedit: EventHandler<AccountId>,
    onremove: EventHandler<AccountId>,
    onchange: EventHandler<SettingChange>,
    onforget: EventHandler<ImageSender>,
    export: ExportForm,
    onexport: EventHandler<ExportInput>,
    onwipe: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "conversation settings", "aria-label": s.settings,
            h2 { class: "pane-title", {s.settings} }
            if let Some(notice) = notice {
                p { class: "notice settings-notice", role: "status", {notice} }
            }
            div { class: "settings-body",
                AccountsGroup { accounts, removals, onadd, onedit, onremove }
                NotificationsGroup { notifications: settings.notifications, onchange }
                StorageGroup { cache_bytes: settings.attachment_cache_bytes, onchange }
                ImageSendersGroup { senders: image_senders, onforget }
                AppearanceGroup { theme: settings.theme, language: settings.language, onchange }
                DataGroup { export, onexport, onwipe }
            }
        }
    }
}
