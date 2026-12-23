//! Every screen with sample data, for `cargo xtask preview` and the
//! Russian-screens test.

use dioxus::prelude::*;
use pulse_core::AccountId;
use pulse_core::model::{
    AccountActivity, Category, Endpoint, FoundServers, ImageSender, MailServers, ProviderKind,
    Security, Settings,
};

use super::conversations::{
    conversation, conversation_delete, conversation_delete_chat, conversation_files,
    conversation_forwarded, conversation_menu, conversation_original,
    conversation_original_remembered, conversation_original_text, conversation_search,
    conversation_thread,
};
use super::fixtures::{account, address, chat_rows};
use super::people::{forward, forward_ready, new_chat, new_chat_accounts, people_tab};
use crate::app::wipe::failed_text;
use crate::components::{Banner, BannerTone, ConfirmDialog, InfoDialog, TextButton};
use crate::context::use_strings;
use crate::i18n::error_text;
use crate::screens::{
    AddAccountScreen, AddStep, BrowserSignIn, ChatListPanel, DesktopLayout, EmptyPane, ImportPanel,
    SettingsPane, StartErrorScreen, StartProblem, Tab, WelcomeScreen,
};
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors};
use crate::view::accounts::{account_banner, account_row};
use crate::view::export::{ExportForm, ImportForm, PassphraseProblem};
use crate::view::image_senders::image_sender_rows;
use crate::view::removal::Removal;

/// A screen of the gallery: its file name and its body.
pub type Screen = (&'static str, fn() -> Element);

/// The screens, by file name.
pub const SCREENS: &[Screen] = &[
    ("start-error", start_error),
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
    ("new-chat", new_chat),
    ("new-chat-accounts", new_chat_accounts),
    ("forward", forward),
    ("forward-ready", forward_ready),
    ("people", people_tab),
    ("conversation", conversation),
    ("conversation-menu", conversation_menu),
    ("conversation-delete", conversation_delete),
    ("conversation-delete-chat", conversation_delete_chat),
    ("conversation-search", conversation_search),
    ("conversation-forwarded", conversation_forwarded),
    ("conversation-files", conversation_files),
    ("conversation-thread", conversation_thread),
    ("conversation-original", conversation_original),
    ("conversation-original-text", conversation_original_text),
    (
        "conversation-original-remembered",
        conversation_original_remembered,
    ),
    ("settings", settings),
    ("settings-remove", settings_remove),
    ("settings-export", settings_export),
    ("settings-wipe", settings_wipe),
    ("settings-wipe-left", settings_wipe_left),
    ("settings-wipe-failed", settings_wipe_failed),
];

fn start_error() -> Element {
    rsx! { StartErrorScreen { problem: StartProblem::MasterKeyMissing, onquit: |()| {} } }
}

fn welcome_screen(about_open: bool, import: ImportForm) -> Element {
    rsx! {
        WelcomeScreen {
            about_open,
            onconnect: |()| {},
            onabout: |()| {},
            import: rsx! { ImportPanel { import, onimport: |_| {} } },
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

/// The add-account screen at `step`; `browser`: this build signs in to
/// Google and Microsoft in the browser.
fn add_account_at(step: AddStep, form: AccountForm, busy: bool, browser: bool) -> Element {
    add_account_with(step, form, FieldErrors::new(), busy, browser)
}

fn add_account_with(
    step: AddStep,
    form: AccountForm,
    errors: FieldErrors,
    busy: bool,
    browser: bool,
) -> Element {
    let s = use_strings();
    let failed = errors.contains_key(&Field::ImapPort);
    let check_servers = form.has_found_servers();
    let error = failed.then(|| error_text(s, &pulse_core::CoreError::Network("down".into())));
    rsx! {
        AddAccountScreen {
            step,
            form,
            show_servers: failed || check_servers,
            check_servers,
            errors,
            busy,
            error,
            browser_sign_in: BrowserSignIn { gmail: browser, outlook: browser },
            about_open: false,
            onprovider: |_| {},
            onabout: |()| {},
            oninput: |_| {},
            ontoggle_servers: |()| {},
            onsubmit: |()| {},
            onoauth: |()| {},
            oncancel_oauth: |()| {},
            onpassword_instead: |()| {},
            onback: |()| {},
        }
    }
}

fn add_account() -> Element {
    let form = AccountForm::for_provider(ProviderKind::Generic);
    add_account_at(AddStep::Provider, form, false, true)
}

/// A build without OAuth clients: app passwords.
fn add_account_no_browser() -> Element {
    let form = AccountForm::for_provider(ProviderKind::Generic);
    add_account_at(AddStep::Provider, form, false, false)
}

/// Adding another account: next to the chat list.
fn add_account_second() -> Element {
    rsx! {
        DesktopLayout {
            pane_open: true,
            list: list(false, Tab::Settings),
            pane: add_account_servers(),
        }
    }
}

fn typed_form() -> AccountForm {
    let mut form = AccountForm::for_provider(ProviderKind::Generic);
    form.address = "anna@studio.example".into();
    form.password = "synthetic-password".into();
    form
}

fn add_account_form() -> Element {
    add_account_at(AddStep::Form, typed_form(), false, true)
}

fn add_account_refused() -> Element {
    let errors = FieldErrors::from([(Field::Password, FieldError::Refused)]);
    add_account_with(AddStep::Form, typed_form(), errors, false, true)
}

fn add_account_servers() -> Element {
    let mut form = typed_form();
    form.suggest_servers();
    form.imap_port = "99999".into();
    let errors = FieldErrors::from([(Field::ImapPort, FieldError::BadPort)]);
    add_account_with(AddStep::Form, form, errors, false, true)
}

/// The domain announced servers of another company.
fn add_account_check() -> Element {
    let server = |host: &str, port| Endpoint {
        host: host.into(),
        port,
        security: Security::Tls,
    };
    let mut form = typed_form();
    form.apply_search(Some(FoundServers {
        servers: MailServers {
            imap: server("imap.hosting.example", 993),
            smtp: server("smtp.hosting.example", 465),
            login: None,
        },
        confirm: true,
    }));
    add_account_at(AddStep::Form, form, false, true)
}

fn gmail_form() -> AccountForm {
    let mut form = AccountForm::for_provider(ProviderKind::Gmail);
    form.address = "anna@gmail.example".into();
    form
}

fn add_account_oauth() -> Element {
    add_account_at(AddStep::OAuth, gmail_form(), false, true)
}

fn add_account_waiting() -> Element {
    add_account_at(AddStep::OAuth, gmail_form(), true, true)
}

/// The chat list, `selected` with its first row open.
pub(super) fn list(selected: bool, tab: Tab) -> Element {
    list_of(selected, tab, false)
}

/// The chat list; with `archive`, the archive of one chat.
fn list_of(selected: bool, tab: Tab, archive: bool) -> Element {
    let s = use_strings();
    let mut rows = chat_rows(s);
    if archive {
        rows.truncate(1);
    }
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
            onarchive: |_| {},
            ontab: |_| {},
            onnew_chat: |()| {},
        }
    }
}

fn chats() -> Element {
    rsx! {
        DesktopLayout { pane_open: false, list: list(false, Tab::Chats), pane: rsx! { EmptyPane {} } }
    }
}

/// The archive of the Chats category.
fn chats_archive() -> Element {
    rsx! {
        DesktopLayout { pane_open: false, list: list_of(false, Tab::Chats, true), pane: rsx! { EmptyPane {} } }
    }
}

fn settings() -> Element {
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
    let accounts = [
        account("me@pulse.example", AccountActivity::Idle),
        account("work@company.example", AccountActivity::NeedsSignIn),
    ];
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
            pane_open: true,
            list: list(false, Tab::Settings),
            pane: rsx! {
                SettingsPane {
                    accounts: accounts.iter().map(|a| account_row(a, s)).collect::<Vec<_>>(),
                    removals,
                    settings: Settings::default(),
                    image_senders: image_sender_rows(&senders, &accounts),
                    onforget: |_| {},
                    notice: None,
                    onadd: |()| {},
                    onremove: |_| {},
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
