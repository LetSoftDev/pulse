//! Every screen with sample data, for `cargo xtask preview` and the
//! Russian-screens test.

use dioxus::prelude::*;
use pulse_core::AccountId;
use pulse_core::model::{
    AccountActivity, AutoLock, Category, Fingerprint, ImageSender, OwnMessages, Rgb, Settings,
};

use super::accounts::{
    add_account, add_account_check, add_account_form, add_account_no_browser, add_account_oauth,
    add_account_refused, add_account_second, add_account_servers, add_account_waiting,
    edit_account, edit_account_browser,
};
use super::address_book::{chats_contacts, people_contacts};
use super::conversations::{
    conversation, conversation_block, conversation_blocked, conversation_codes,
    conversation_delete, conversation_delete_chat, conversation_drop, conversation_emoji,
    conversation_encrypted, conversation_files, conversation_forwarded, conversation_key_changed,
    conversation_later, conversation_lock_held, conversation_lock_open, conversation_lock_question,
    conversation_meetings, conversation_menu, conversation_new_address, conversation_original,
    conversation_original_remembered, conversation_original_text, conversation_reactions,
    conversation_search, conversation_sender, conversation_thread,
};
use super::encryption::{
    key_changed, key_compare, key_unknown, settings_encryption, settings_replace_key,
};
use super::files::{files_empty, files_tab};
use super::fixtures::{account, address, chat_rows};
use super::joining::{conversation_joined, join_asked, join_choice, people_joined};
use super::newsletter::{
    unsubscribe_accepted, unsubscribe_asking, unsubscribe_failed, unsubscribe_not_offered,
    unsubscribe_page, unsubscribe_question,
};
use super::people::{
    forward, forward_encrypted, forward_ready, forward_sealed, new_chat, new_chat_accounts,
    new_chat_link, people_card, people_tab,
};
use super::reactions::quick_reactions;
use super::reminders::{archived_rows, remind};
use super::search::{search_nothing, search_results, search_starred};
use super::send_later::send_later;
use super::templates::{template_delete, template_form, template_picker, templates};
use crate::app::wipe::failed_text;
use crate::components::{
    Banner, BannerTone, ChatContextMenu, ConfirmDialog, InfoDialog, MenuPoint, TextButton,
};
use crate::context::use_strings;
use crate::i18n::error_text;
use crate::screens::{
    ChatListPanel, DesktopLayout, EmptyPane, LockedScreen, OwnAccentDialog, SettingsPane,
    StartErrorScreen, StartProblem, Tab, WelcomeScreen,
};
use crate::view::accounts::{account_banner, account_row};
use crate::view::chat_menu::ChatAction;
use crate::view::chat_rows::ChatRowView;
use crate::view::encryption::encryption_row;
use crate::view::export::{ExportForm, ImportForm, PassphraseProblem};
use crate::view::image_senders::image_sender_rows;
use crate::view::removal::Removal;
use crate::view::templates::template_rows;

/// A screen of the gallery: its file name and its body.
pub type Screen = (&'static str, fn() -> Element);

/// The screens, by file name.
pub const SCREENS: &[Screen] = &[
    ("start-error", start_error),
    ("locked", locked),
    ("locked-failed", locked_failed),
    ("welcome", welcome),
    ("welcome-data", welcome_data),
    ("welcome-import", welcome_import),
    ("add-account", add_account),
    ("add-account-no-browser", add_account_no_browser),
    ("add-account-second", add_account_second),
    ("add-account-form", add_account_form),
    ("add-account-refused", add_account_refused),
    ("add-account-servers", add_account_servers),
    ("add-account-check", add_account_check),
    ("add-account-oauth", add_account_oauth),
    ("add-account-waiting", add_account_waiting),
    ("chats", chats),
    ("chats-archive", chats_archive),
    ("chats-menu", chats_menu),
    ("new-chat", new_chat),
    ("new-chat-accounts", new_chat_accounts),
    ("new-chat-link", new_chat_link),
    ("forward", forward),
    ("forward-ready", forward_ready),
    ("forward-encrypted", forward_encrypted),
    ("forward-sealed", forward_sealed),
    ("people", people_tab),
    ("people-card", people_card),
    ("people-joined", people_joined),
    ("people-contacts", people_contacts),
    ("chats-contacts", chats_contacts),
    ("key-unknown", key_unknown),
    ("key-compare", key_compare),
    ("key-changed", key_changed),
    ("files", files_tab),
    ("files-empty", files_empty),
    ("conversation", conversation),
    ("conversation-menu", conversation_menu),
    ("conversation-delete", conversation_delete),
    ("conversation-delete-chat", conversation_delete_chat),
    ("conversation-search", conversation_search),
    ("conversation-forwarded", conversation_forwarded),
    ("conversation-files", conversation_files),
    ("conversation-encrypted", conversation_encrypted),
    ("conversation-lock-open", conversation_lock_open),
    ("conversation-lock-held", conversation_lock_held),
    ("conversation-key-changed", conversation_key_changed),
    ("conversation-lock-question", conversation_lock_question),
    ("conversation-thread", conversation_thread),
    ("conversation-drop", conversation_drop),
    ("conversation-sender", conversation_sender),
    ("conversation-later", conversation_later),
    ("conversation-codes", conversation_codes),
    ("conversation-reactions", conversation_reactions),
    ("conversation-emoji", conversation_emoji),
    ("quick-reactions", quick_reactions),
    ("conversation-block", conversation_block),
    ("conversation-blocked", conversation_blocked),
    ("conversation-new-address", conversation_new_address),
    ("conversation-meetings", conversation_meetings),
    ("conversation-joined", conversation_joined),
    ("template-picker", template_picker),
    ("template-form", template_form),
    ("template-delete", template_delete),
    ("join", join_choice),
    ("join-question", join_asked),
    ("search", search_results),
    ("search-nothing", search_nothing),
    ("search-starred", search_starred),
    ("send-later", send_later),
    ("remind", remind),
    ("unsubscribe-asking", unsubscribe_asking),
    ("unsubscribe", unsubscribe_question),
    ("unsubscribe-page", unsubscribe_page),
    ("unsubscribe-not-offered", unsubscribe_not_offered),
    ("unsubscribe-accepted", unsubscribe_accepted),
    ("unsubscribe-failed", unsubscribe_failed),
    ("conversation-original", conversation_original),
    ("conversation-original-text", conversation_original_text),
    (
        "conversation-original-remembered",
        conversation_original_remembered,
    ),
    ("settings", settings),
    ("settings-own-accent", settings_own_accent),
    ("settings-own-messages", settings_own_messages),
    ("settings-account", edit_account),
    ("settings-account-browser", edit_account_browser),
    ("settings-remove", settings_remove),
    ("settings-export", settings_export),
    ("settings-encryption", settings_encryption),
    ("settings-replace-key", settings_replace_key),
    ("settings-wipe", settings_wipe),
    ("settings-wipe-left", settings_wipe_left),
    ("settings-wipe-failed", settings_wipe_failed),
];

fn start_error() -> Element {
    rsx! { StartErrorScreen { problem: StartProblem::MasterKeyMissing, onquit: |()| {} } }
}

fn locked() -> Element {
    rsx! { LockedScreen { asking: false, failed: None, onunlock: |()| {} } }
}

fn locked_failed() -> Element {
    let s = use_strings();
    rsx! { LockedScreen { asking: false, failed: Some(s.app_lock_failed), onunlock: |()| {} } }
}

fn welcome_screen(about_open: bool, import: ImportForm) -> Element {
    rsx! {
        WelcomeScreen {
            about_open,
            onconnect: |()| {},
            onabout: |()| {},
            import,
            onimport: |_| {},
        }
    }
}

fn welcome() -> Element {
    welcome_screen(false, ImportForm::default())
}

fn welcome_data() -> Element {
    welcome_screen(true, ImportForm::default())
}

/// The import form after a wrong passphrase.
fn welcome_import() -> Element {
    let s = use_strings();
    let wrong = pulse_core::CoreError::from(pulse_core::ExportFileError::WrongPassphrase);
    let import = ImportForm {
        open: true,
        error: Some(error_text(s, &wrong).headline.to_owned()),
        ..ImportForm::default()
    };
    welcome_screen(false, import)
}

/// The chat list, `selected` with its first row open.
pub(super) fn list(selected: bool, tab: Tab) -> Element {
    list_of(chat_rows(use_strings()), selected, tab, false)
}

/// The chat list with `rows`; with `archive`, it is the archive.
pub(super) fn list_of(rows: Vec<ChatRowView>, selected: bool, tab: Tab, archive: bool) -> Element {
    let s = use_strings();
    let selected = selected.then(|| rows[0].id);
    let offline = account("me@pulse.example", AccountActivity::NeedsSignIn);
    let banner = account_banner(&offline, s);
    rsx! {
        ChatListPanel {
            rows,
            selected,
            category: Category::Chat,
            search: "",
            searching: false,
            archive,
            tab,
            unread: true,
            banners: rsx! {
                if let Some(banner) = banner {
                    Banner { text: banner.text, tone: BannerTone::Danger,
                        TextButton { label: s.sign_in, onclick: |()| {} }
                    }
                }
            },
            oncategory: |_| {},
            onsearch: |_| {},
            onopen: |_| {},
            onmenu: |_| {},
            onarchive: |_| {},
            ontab: |_| {},
            onnew_chat: |()| {},
        }
    }
}

pub(super) fn chats() -> Element {
    rsx! {
        DesktopLayout { list: list(false, Tab::Chats), pane: rsx! { EmptyPane {} } }
    }
}

/// The archive of the Chats category.
fn chats_archive() -> Element {
    let rows = archived_rows(use_strings());
    rsx! {
        DesktopLayout { list: list_of(rows, false, Tab::Chats, true), pane: rsx! { EmptyPane {} } }
    }
}

/// The menu a right click opened on the first chat.
fn chats_menu() -> Element {
    rsx! {
        {chats()}
        ChatContextMenu {
            actions: vec![
                ChatAction::MarkRead,
                ChatAction::Unpin,
                ChatAction::Mute,
                ChatAction::Remind,
                ChatAction::Archive,
                ChatAction::MoveTo(Category::OtherMail),
                ChatAction::MoveTo(Category::Newsletter),
                ChatAction::Delete,
            ],
            at: MenuPoint { x: 160.0, y: 330.0 },
            onaction: |_| {},
            onclose: |()| {},
        }
    }
}

pub(super) fn settings() -> Element {
    settings_screen(false, ExportForm::default())
}

fn settings_remove() -> Element {
    settings_screen(true, ExportForm::default())
}

/// The export form with passphrases that differ.
fn settings_export() -> Element {
    let export = ExportForm {
        open: true,
        passphrase: "correct horse".into(),
        again: "correct hor".into(),
        problem: Some(PassphraseProblem::Different),
        ..ExportForm::default()
    };
    settings_screen(false, export)
}

/// The question before deleting all local data.
fn settings_wipe() -> Element {
    let s = use_strings();
    rsx! {
        {settings()}
        ConfirmDialog {
            title: s.wipe_title,
            text: s.wipe_text,
            warning: s.wipe_warning,
            confirm: s.wipe_confirm,
            danger: true,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

/// After a wipe that left two sign-ins in the keychain.
fn settings_wipe_left() -> Element {
    let s = use_strings();
    rsx! {
        {settings()}
        InfoDialog {
            title: s.wipe_done_title,
            text: (s.wipe_keychain_left)(2),
            close: s.quit,
            onclose: |()| {},
        }
    }
}

/// The picker of the user's own accent.
fn settings_own_accent() -> Element {
    let settings = Settings {
        own_accent: Rgb::new(0x24, 0x81, 0xCC),
        ..use_context::<Settings>()
    };
    rsx! {
        {self::settings()}
        OwnAccentDialog { settings, onapply: |_| {}, oncancel: |()| {} }
    }
}

/// The same picker at a gradient for messages.
fn settings_own_messages() -> Element {
    let settings = Settings {
        own_accent: Rgb::new(0x24, 0x81, 0xCC),
        own_messages: OwnMessages::Gradient(Rgb::new(0x3D, 0xF8, 0xF1), Rgb::new(0xC0, 0x60, 0xF0)),
        ..use_context::<Settings>()
    };
    rsx! {
        {self::settings()}
        OwnAccentDialog { settings, messages: true, onapply: |_| {}, oncancel: |()| {} }
    }
}

/// After a wipe that could not delete every file and left two sign-ins
/// in the keychain.
fn settings_wipe_failed() -> Element {
    let s = use_strings();
    rsx! {
        {settings()}
        InfoDialog {
            title: s.wipe_failed_title,
            text: failed_text(s, 2),
            close: s.quit,
            onclose: |()| {},
        }
    }
}

/// Settings with `export`; with `removing`, an account being removed and
/// the question before removing another.
fn settings_screen(removing: bool, export: ExportForm) -> Element {
    let s = use_strings();
    let mut accounts = [
        account("me@pulse.example", AccountActivity::Idle),
        account("work@company.example", AccountActivity::NeedsSignIn),
    ];
    accounts[0].unreadable = 3;
    let key = Fingerprint::new("4F1C09AB27D35E68F0B1C2D3E4F5061728394A5B");
    accounts[0].encryption_key = Some(key);
    let senders = [ImageSender {
        account_id: accounts[0].account.id,
        address: address("news@shop.example"),
    }];
    let mut removals = Vec::new();
    if removing {
        let mut removal = Removal::new(AccountId::new(), "old@mail.pulse.example".into());
        (removal.deleted, removal.total) = (120, 500);
        removals.push(removal);
    }
    rsx! {
        DesktopLayout {
            list: list(false, Tab::Settings),
            pane: rsx! {
                SettingsPane {
                    accounts: accounts.iter().map(|a| account_row(a, s)).collect::<Vec<_>>(),
                    removals,
                    encryption: accounts.iter().map(encryption_row).collect::<Vec<_>>(),
                    settings: use_context::<Settings>(),
                    contacts_refused: false,
                    lock: AutoLock::FiveMinutes,
                    onlock: |_| {},
                    is_default_mail: Some(removing),
                    ondefaultmail: |()| {},
                    templates: template_rows(&templates()),
                    onedit_template: |_| {},
                    blocked: vec![address("win@casino.example")],
                    onunblock: |_| {},
                    image_senders: image_sender_rows(&senders, &accounts),
                    onforget: |_| {},
                    notice: None,
                    onadd: |()| {},
                    onedit: |_| {},
                    onremove: |_| {},
                    onkey: |_| {},
                    onchange: |_| {},
                    export,
                    onexport: |_| {},
                    onwipe: |()| {},
                }
            },
        }
        if removing {
            ConfirmDialog {
                title: (s.remove_account_title)("work@company.example"),
                text: s.remove_account_text,
                warning: (s.uncertain_sends_warning)(2),
                confirm: s.remove,
                danger: true,
                onconfirm: |()| {},
                oncancel: |()| {},
            }
        }
    }
}
