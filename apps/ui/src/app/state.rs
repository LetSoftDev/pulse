//! The signals the containers share, provided by [`App`](super::App).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::model::{AppLock, AutoLock, BookAccess, Category, PeopleBook};
use pulse_core::{AccountId, AttachmentId, ConversationId, MessageId};

use super::blocked::Blocking;
use super::chat_actions::DeleteQuestion;
use super::encryption::MakingKey;
use super::forward::{Forward, Forwards};
use super::join::Joining;
use super::key_check::Checking;
use super::lock::ShownLock;
use super::new_chat::{NewChat, PickedAddresses};
use super::original::ShownOriginal;
use super::remind::Reminding;
use super::row_menu::RowMenu;
use super::send_later::SendingLater;
use super::unsubscribe::Unsubscribing;
use super::wipe::WipeStep;
use crate::components::{FileState, PickerPlace};
use crate::view::app_lock::OwnerQuestion;
use crate::view::chat_search::Highlight;
use crate::view::composer::Composer;
use crate::view::refresh::Refresh;
use crate::view::removal::{Removal, RemovalQuestion};
use crate::view::search_filters::SearchFilters;
use crate::view::templates::{TemplateForm, TemplatePick};
use crate::view::uploads::Uploads;

/// What the right pane shows. No `Debug`: *New chat* holds an address,
/// *Forward* a message's first line.
#[derive(Clone, PartialEq, Eq)]
pub enum Pane {
    /// Nothing open.
    Empty,
    /// A conversation.
    Conversation(ConversationId),
    /// Settings.
    Settings,
    /// Adding an account.
    AddAccount,
    /// The settings of one account.
    EditAccount(AccountId),
    /// P11 *New chat*.
    NewChat(NewChat),
    /// The *People* tab.
    People,
    /// The *Files* tab.
    Files,
    /// Forwarding a message.
    Forward(Box<Forward>),
}

/// The shared UI state. Generation counters are bumped when the core
/// says a view is stale (plan decision 5); resources read them.
#[derive(Clone, Copy)]
pub struct AppState {
    /// The right pane.
    pub pane: Signal<Pane>,
    /// The chat list's category.
    pub category: Signal<Category>,
    /// Whether the chat list shows the category's archive.
    pub archive: Signal<bool>,
    /// The search text.
    pub search: Signal<String>,
    /// Its filters; only while there is a text, or starred messages are
    /// looked for.
    pub search_filters: Signal<SearchFilters>,
    /// Bumped to move the keyboard focus to the search across all chats.
    pub search_focus: Signal<u64>,
    /// The search inside the open chat: `None` while closed, else what
    /// the user typed (plan U42).
    pub chat_search: Signal<Option<String>>,
    /// Bumped to move the keyboard focus to that search while it is open.
    pub chat_search_focus: Signal<u64>,
    /// It looks for starred messages only.
    pub chat_search_starred: Signal<bool>,
    /// Bumped to move the keyboard focus to the composer.
    pub composer_focus: Signal<u64>,
    /// Bumped to print the original that is shown.
    pub print_original: Signal<u64>,
    /// The message the open chat scrolls to and highlights (a chosen
    /// search hit).
    pub highlight: Signal<Option<Highlight>>,
    /// The original shown over the open chat (plan U30); `None` while
    /// the chat shows.
    pub original: Signal<Option<ShownOriginal>>,
    /// Chat list generation.
    pub chats: Signal<u64>,
    /// Unread messages in the chats.
    pub unread: Signal<u32>,
    /// Open conversation generation.
    pub conversation: Signal<u64>,
    /// Accounts generation.
    pub accounts: Signal<u64>,
    /// The names and photos of the user's address book; empty while they do
    /// not want them. Only for what is shown (ADR 0037).
    pub book: Signal<Arc<PeopleBook>>,
    /// Whether that book could be read last; `None` until it was tried.
    pub book_access: Signal<Option<BookAccess>>,
    /// When it was last asked for, in milliseconds.
    pub book_asked: Signal<Option<i64>>,
    /// Whether Pulse is locked, and when it locks. Closed until the core was
    /// asked.
    pub app_lock: Signal<AppLock>,
    /// The system's question before that lock opens or changes.
    pub owner_question: Signal<OwnerQuestion>,
    /// Settings generation.
    pub settings: Signal<u64>,
    /// Held from reading the settings to storing the edited copy, so two
    /// quick changes (theme, then language) both land.
    pub settings_lock: Signal<Arc<tokio::sync::Mutex<()>>>,
    /// The open conversation's composer.
    pub composer: Signal<Composer>,
    /// Bumped to reload the draft from the core (after *Edit*).
    pub draft: Signal<u64>,
    /// Bumped when messages moved between chats: what the open one has loaded
    /// may have gaps, so it is opened anew.
    pub regrouped: Signal<u64>,
    /// The notice line of the open pane (under the timeline, or at the
    /// top of Settings).
    pub notice: Signal<Option<String>>,
    /// The line above the chat list: an action on a chat that is not open
    /// failed.
    pub list_notice: Signal<Option<String>>,
    /// The menu a right click opened on a chat-list row.
    pub row_menu: Signal<Option<RowMenu>>,
    /// Where the downloads of the files on screen stand.
    pub files: Signal<HashMap<AttachmentId, FileState>>,
    /// How much of the messages being sent is out.
    pub uploads: Signal<Uploads>,
    /// Accounts being removed from Settings, with their progress.
    pub removals: Signal<Vec<Removal>>,
    /// The open question before removing an account.
    pub removal_question: Signal<Option<RemovalQuestion>>,
    /// The message all emoji are open for, and where they go.
    pub picking_emoji: Signal<Option<(MessageId, PickerPlace)>>,
    /// The open list of templates over the message being written.
    pub picking_template: Signal<Option<TemplatePick>>,
    /// Bumped to open that list.
    pub insert_template: Signal<u64>,
    /// The open form of a template in Settings.
    pub editing_template: Signal<Option<TemplateForm>>,
    /// How many of these forms were opened.
    pub template_forms: Signal<u64>,
    /// Whether the dialog of the user's own accent is open.
    pub picking_accent: Signal<bool>,
    /// The open question before a key is made for an account.
    pub making_key: Signal<Option<MakingKey>>,
    /// Whose key the open dialog shows.
    pub checking_key: Signal<Option<Checking>>,
    /// A `mailto:` link not followed yet.
    pub mail_link: Signal<Option<NewChat>>,
    /// The lock beside the composer; `None` until it is known.
    pub lock: Signal<Option<ShownLock>>,
    /// The addresses picked in *New chat*, for the chat that opens; its
    /// composer takes them.
    pub picked: Signal<Option<PickedAddresses>>,
    /// The chat whose lock is about to open: the question is shown.
    pub unlocking: Signal<Option<ConversationId>>,
    /// The messages being decrypted.
    pub decrypting: Signal<HashSet<MessageId>>,
    /// The open question before deleting a message or a chat on the
    /// server.
    pub delete_question: Signal<Option<DeleteQuestion>>,
    /// The open question before a sender is blocked.
    pub blocking: Signal<Option<Blocking>>,
    /// The open dialog that joins the addresses of a person.
    pub joining: Signal<Option<Joining>>,
    /// The open dialog that asks when a chat comes back.
    pub reminding: Signal<Option<Reminding>>,
    /// The open dialog that asks when a message goes out.
    pub sending_later: Signal<Option<SendingLater>>,
    /// Leaving a newsletter: the question, the wait, the outcome.
    pub unsubscribing: Signal<Option<Unsubscribing>>,
    /// Forwards being sent, and those that failed out of sight.
    pub forwards: Signal<Forwards>,
    /// Deleting all local data: the question, the wait, the outcome.
    pub wipe: Signal<WipeStep>,
}

impl AppState {
    /// Fresh state: nothing open, the Chats category.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pane: Signal::new(Pane::Empty),
            category: Signal::new(Category::Chat),
            archive: Signal::new(false),
            search: Signal::new(String::new()),
            search_filters: Signal::new(SearchFilters::default()),
            search_focus: Signal::new(0),
            chat_search: Signal::new(None),
            chat_search_focus: Signal::new(0),
            chat_search_starred: Signal::new(false),
            composer_focus: Signal::new(0),
            print_original: Signal::new(0),
            highlight: Signal::new(None),
            original: Signal::new(None),
            chats: Signal::new(0),
            unread: Signal::new(0),
            conversation: Signal::new(0),
            accounts: Signal::new(0),
            book: Signal::new(Arc::default()),
            book_access: Signal::new(None),
            book_asked: Signal::new(None),
            app_lock: Signal::new(AppLock {
                auto: AutoLock::Off,
                locked: true,
            }),
            owner_question: Signal::new(OwnerQuestion::Idle),
            settings: Signal::new(0),
            settings_lock: Signal::new(Arc::new(tokio::sync::Mutex::new(()))),
            composer: Signal::new(Composer::default()),
            draft: Signal::new(0),
            regrouped: Signal::new(0),
            notice: Signal::new(None),
            list_notice: Signal::new(None),
            mail_link: Signal::new(None),
            row_menu: Signal::new(None),
            files: Signal::new(HashMap::new()),
            uploads: Signal::new(Uploads::new()),
            removals: Signal::new(Vec::new()),
            removal_question: Signal::new(None),
            picking_emoji: Signal::new(None),
            picking_template: Signal::new(None),
            insert_template: Signal::new(0),
            editing_template: Signal::new(None),
            template_forms: Signal::new(0),
            picking_accent: Signal::new(false),
            making_key: Signal::new(None),
            checking_key: Signal::new(None),
            lock: Signal::new(None),
            picked: Signal::new(None),
            unlocking: Signal::new(None),
            decrypting: Signal::new(HashSet::new()),
            delete_question: Signal::new(None),
            blocking: Signal::new(None),
            joining: Signal::new(None),
            reminding: Signal::new(None),
            sending_later: Signal::new(None),
            unsubscribing: Signal::new(None),
            forwards: Signal::new(Forwards::default()),
            wipe: Signal::new(WipeStep::Idle),
        }
    }

    /// The open conversation, if any.
    #[must_use]
    pub fn open_conversation(&self) -> Option<ConversationId> {
        match *self.pane.peek() {
            Pane::Conversation(id) => Some(id),
            _ => None,
        }
    }

    /// Bumps the generations `refresh` names.
    pub fn refresh(mut self, refresh: Refresh) {
        if refresh.chats {
            self.chats += 1;
        }
        if refresh.conversation {
            self.conversation += 1;
        }
        if refresh.accounts {
            self.accounts += 1;
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
