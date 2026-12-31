//! Settings (plan U19, U26–U29, U35–U37): accounts, encryption, starting at
//! login, the lock, templates, notifications, storage, blocked senders, remote images,
//! colours, language, the user's data, and
//! deleting it all.

mod accounts;
mod appearance;
mod blocked;
mod colour_sliders;
mod data;
mod encryption;
mod general;
mod images;
mod own_accent;
mod templates;

use dioxus::prelude::*;
use pulse_core::model::{AutoLock, ImageSender, Settings};
use pulse_core::{AccountId, EmailAddress, TemplateId};

use crate::context::use_strings;
use crate::view::accounts::AccountRowView;
use crate::view::app_lock::OwnerQuestion;
use crate::view::encryption::{EncryptionRowView, KeyRequest};
use crate::view::export::ExportForm;
use crate::view::image_senders::ImageSenderRow;
use crate::view::removal::Removal;
use crate::view::settings::SettingChange;
use crate::view::templates::TemplateRow;

use accounts::AccountsGroup;
use appearance::{AppearanceGroup, LanguageGroup};
use blocked::BlockedSendersGroup;
pub use data::ExportInput;
use data::{DangerGroup, DataGroup};
use encryption::EncryptionGroup;
use general::{GeneralGroup, MessagesGroup, NotificationsGroup, StorageGroup};
use images::ImageSendersGroup;
pub use own_accent::OwnAccentDialog;
use templates::TemplatesGroup;

/// The settings pane. `removals` are accounts being removed (they have
/// left `accounts`); `encryption` are the keys, and `onkey` makes, replaces or
/// saves one; `picking_accent` is whether the dialog of the user's own accent
/// is open; `contacts_refused` is whether macOS keeps the contacts from Pulse;
/// `lock` is when Pulse locks, `owner_question` the system's question before that
/// changes, and `onlock` asks it;
/// `is_default_mail` is `None` if this Pulse cannot be, and
/// `ondefaultmail` asks macOS for it; `onedit_template` opens the form of one
/// of the `templates`,
/// or of a new one; `blocked` are the blocked senders, and
/// `onunblock` takes one off; `image_senders` are those whose remote images load,
/// and `onforget` takes one off; `notice` is the pane's notice line; `export` is the
/// export form of *Your data*; `onwipe` asks to delete all local data.
#[component]
pub fn SettingsPane(
    accounts: Vec<AccountRowView>,
    removals: Vec<Removal>,
    encryption: Vec<EncryptionRowView>,
    settings: Settings,
    #[props(default)] picking_accent: bool,
    #[props(default)] onpicking_accent: EventHandler<bool>,
    contacts_refused: bool,
    lock: AutoLock,
    #[props(default)] owner_question: OwnerQuestion,
    onlock: EventHandler<AutoLock>,
    is_default_mail: Option<bool>,
    ondefaultmail: EventHandler<()>,
    templates: Vec<TemplateRow>,
    onedit_template: EventHandler<Option<TemplateId>>,
    blocked: Vec<EmailAddress>,
    onunblock: EventHandler<EmailAddress>,
    image_senders: Vec<ImageSenderRow>,
    notice: Option<String>,
    onadd: EventHandler<()>,
    onedit: EventHandler<AccountId>,
    onremove: EventHandler<AccountId>,
    onkey: EventHandler<KeyRequest>,
    onchange: EventHandler<SettingChange>,
    onforget: EventHandler<ImageSender>,
    export: ExportForm,
    onexport: EventHandler<ExportInput>,
    onwipe: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let exporting = export.busy;
    rsx! {
        section { class: "conversation settings", "aria-label": s.settings,
            div { class: "settings-body",
                h2 { class: "settings-title", {s.settings} }
                if let Some(notice) = notice {
                    p { class: "notice settings-notice", role: "status", {notice} }
                }
                AccountsGroup { accounts, removals, onadd, onedit, onremove }
                EncryptionGroup {
                    accounts: encryption,
                    busy: exporting,
                    onkey,
                    oncopy: move |()| onexport.call(ExportInput::Open),
                }
                GeneralGroup {
                    open_at_login: settings.open_at_login,
                    show_contacts: settings.show_contacts,
                    contacts_refused,
                    lock,
                    owner_question,
                    onlock,
                    is_default_mail,
                    onchange,
                    ondefaultmail,
                }
                MessagesGroup { undo_send: settings.undo_send, onchange }
                TemplatesGroup { templates, onedit: onedit_template }
                NotificationsGroup { notifications: settings.notifications, onchange }
                StorageGroup { cache_bytes: settings.attachment_cache_bytes, onchange }
                BlockedSendersGroup { senders: blocked, onunblock }
                ImageSendersGroup { senders: image_senders, onforget }
                AppearanceGroup { settings, picking: picking_accent, onpicking: onpicking_accent, onchange }
                LanguageGroup { language: settings.language, onchange }
                DataGroup { export, onexport }
                DangerGroup { busy: exporting, onwipe }
            }
        }
    }
}
