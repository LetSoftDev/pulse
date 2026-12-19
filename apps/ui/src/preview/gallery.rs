//! Every screen with sample data, for `cargo xtask preview` and the
//! Russian-screens test.

use dioxus::prelude::*;
use pulse_core::AccountId;
use pulse_core::model::{AccountActivity, Category, ProviderKind, Settings};

use super::fixtures::{account, anna_timeline, chat_rows, forwarded_timeline};
use crate::components::{Banner, BannerTone, Composer, ComposerFile, ConfirmDialog, TextButton};
use crate::context::use_strings;
use crate::i18n::error_text;
use crate::screens::{
    AddAccountScreen, AddStep, ChatListPanel, ConversationPane, DesktopLayout, EmptyPane,
    ImportPanel, SettingsPane, StartErrorScreen, StartProblem, Tab, WelcomeScreen,
};
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors};
use crate::view::accounts::{account_banner, account_row};
use crate::view::chat_menu::ChatAction;
use crate::view::chat_search::{ChatSearchView, HitRow};
use crate::view::export::{ExportForm, ImportForm, PassphraseProblem};
use crate::view::removal::Removal;
use crate::view::timeline::{QuoteView, TimelineItem};

/// A screen of the gallery: its file name and its body.
pub type Screen = (&'static str, fn() -> Element);

/// The screens, by file name.
pub const SCREENS: &[Screen] = &[
    ("start-error", start_error),
    ("welcome", welcome),
    ("welcome-data", welcome_data),
    ("welcome-import", welcome_import),
    ("add-account", add_account),
    ("add-account-form", add_account_form),
    ("add-account-oauth", add_account_oauth),
    ("chats", chats),
    ("chats-archive", chats_archive),
    ("conversation", conversation),
    ("conversation-menu", conversation_menu),
    ("conversation-delete", conversation_delete),
    ("conversation-search", conversation_search),
    ("conversation-forwarded", conversation_forwarded),
    ("settings", settings),
    ("settings-remove", settings_remove),
    ("settings-export", settings_export),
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

fn add_account_screen(
    step: AddStep,
    form: AccountForm,
    errors: FieldErrors,
    show_servers: bool,
) -> Element {
    let s = use_strings();
    let error = (step == AddStep::Form)
        .then(|| error_text(s, &pulse_core::CoreError::Auth("refused".into())));
    rsx! {
        AddAccountScreen {
            step,
            form,
            errors,
            show_servers,
            busy: false,
            error,
            can_cancel: false,
            onprovider: |_| {},
            oninput: |_| {},
            ontoggle_servers: |()| {},
            onsubmit: |()| {},
            onoauth: |()| {},
            onpassword_instead: |()| {},
            onback: |()| {},
            oncancel: |()| {},
        }
    }
}

fn add_account() -> Element {
    add_account_screen(
        AddStep::Provider,
        AccountForm::for_provider(ProviderKind::Generic),
        FieldErrors::new(),
        false,
    )
}

fn add_account_form() -> Element {
    let mut form = AccountForm::for_provider(ProviderKind::Generic);
    form.address = "anna@mail.pulse.example".into();
    form.suggest_servers();
    form.imap_port = "99999".into();
    let errors = FieldErrors::from([
        (Field::Password, FieldError::Required),
        (Field::ImapPort, FieldError::BadPort),
    ]);
    add_account_screen(AddStep::Form, form, errors, true)
}

fn add_account_oauth() -> Element {
    let mut form = AccountForm::for_provider(ProviderKind::Gmail);
    form.address = "anna@gmail.example".into();
    add_account_screen(AddStep::OAuth, form, FieldErrors::new(), false)
}

fn list(selected: bool, tab: Tab) -> Element {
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

/// What a conversation screen of the gallery shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// Anna's conversation.
    Plain,
    /// Its chat menu open, for a chat sorted by hand.
    Menu,
    /// The search for "Friday" inside it, its newest hit highlighted.
    Search,
    /// The conversation with forwarded messages instead.
    Forwarded,
}

fn conversation() -> Element {
    conversation_screen(Shown::Plain)
}

fn conversation_menu() -> Element {
    conversation_screen(Shown::Menu)
}

fn conversation_search() -> Element {
    conversation_screen(Shown::Search)
}

fn conversation_forwarded() -> Element {
    conversation_screen(Shown::Forwarded)
}

/// The question before deleting a message on the server.
fn conversation_delete() -> Element {
    let s = use_strings();
    rsx! {
        {conversation_screen(Shown::Plain)}
        ConfirmDialog {
            title: s.delete_message_title,
            text: s.delete_message_text,
            confirm: s.delete,
            danger: true,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

/// Anna's conversation as `shown` says.
fn conversation_screen(shown: Shown) -> Element {
    let s = use_strings();
    let rows = chat_rows(s);
    let items = if shown == Shown::Forwarded {
        forwarded_timeline(s)
    } else {
        anna_timeline(s)
    };
    let menu_open = shown == Shown::Menu;
    let search = (shown == Shown::Search).then(|| friday_search(&items));
    let highlighted = search.as_ref().map(|search| search.hits[0].id);
    let quote = anna_quote(&items);
    rsx! {
        DesktopLayout {
            pane_open: true,
            list: list(true, Tab::Chats),
            pane: rsx! {
                ConversationPane {
                    header: rows[0].clone(),
                    chat_actions: vec![
                        ChatAction::Archive,
                        ChatAction::MoveTo(Category::OtherMail),
                        ChatAction::MoveTo(Category::Newsletter),
                        ChatAction::SortAutomatically,
                    ],
                    menu_open,
                    search,
                    highlighted,
                    items,
                    has_more: true,
                    notice: Some((s.saved_to)("Contract.pdf")),
                    composer: rsx! {
                        Composer {
                            text: "One month is fine",
                            files: vec![ComposerFile { name: "Inventory.xlsx".into(), size: "212 KB".into(), badge: "XLSX".into() }],
                            reply: quote,
                            can_send: true,
                            oninput: |_| {},
                            onsend: |()| {},
                            onattach: |_| {},
                            onremove_file: |_| {},
                            onclear_reply: |()| {},
                        }
                    },
                    onchat: |_| {},
                    onsearch: |_| {},
                    onmore: |()| {},
                    onreply: |_| {},
                    onsave_original: |_| {},
                    ondelete: |_| {},
                    onfile: |_| {},
                    onretry: |_| {},
                    onedit: |_| {},
                }
            },
        }
    }
}

/// The reply the composer shows: Anna's first message without files.
fn anna_quote(items: &[TimelineItem]) -> Option<QuoteView> {
    items.iter().find_map(|item| match item {
        TimelineItem::Message(bubble) if !bubble.outgoing && bubble.files.is_empty() => {
            Some(QuoteView {
                author: "Anna".into(),
                text: bubble.text.clone(),
            })
        }
        _ => None,
    })
}

/// The search for "Friday" in `items`: the bubbles that mention it,
/// newest first.
fn friday_search(items: &[TimelineItem]) -> ChatSearchView {
    let hits = items
        .iter()
        .rev()
        .filter_map(|item| match item {
            TimelineItem::Message(bubble) if bubble.text.contains("Friday") => Some(HitRow {
                id: bubble.id,
                snippet: bubble.text.clone(),
                date: bubble.time_line.clone(),
            }),
            _ => None,
        })
        .collect();
    ChatSearchView {
        text: "Friday".into(),
        hits,
        no_results: false,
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

/// Settings with `export`; with `removing`, an account being removed and
/// the question before removing another.
fn settings_screen(removing: bool, export: ExportForm) -> Element {
    let s = use_strings();
    let accounts = [
        account("me@pulse.example", AccountActivity::Idle),
        account("work@company.example", AccountActivity::NeedsSignIn),
    ];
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
                    notice: None,
                    onadd: |()| {},
                    onremove: |_| {},
                    onchange: |_| {},
                    export,
                    onexport: |_| {},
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
