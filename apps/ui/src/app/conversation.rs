//! The open conversation over the facade: header, pages, read state and
//! the actions on messages and files.

use std::sync::Arc;

use dioxus::html::FileData;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Account, Direction, PeopleBook};
use pulse_core::views::{AccountView, ChatListItem, MessageView};
use pulse_core::{ConversationId, CoreResult, MessageId, OutboxJobId, Timestamp};

use super::attach::attach;
use super::blocked::{self, use_blocked};
use super::chat_actions::{DeleteTarget, ask_delete, chat_handler};
use super::chat_search;
use super::composer::{self, ComposerContainer};
use super::copy_code::{Copied, copy_code};
use super::encryption;
use super::env::{AppEnv, SaveDownload};
use super::files;
use super::forward;
use super::lock;
use super::original::{self, OriginalContainer};
use super::previews::use_previews;
use super::state::AppState;
use super::take_back::take_back;
use crate::components::{BlockedLine, FileRequest};
use crate::context::{use_strings, use_window_focus};
use crate::i18n::{Strings, error_text};
use crate::screens::ConversationPane;
use crate::view::addresses;
use crate::view::authors;
use crate::view::blocked::{BlockOffer, without_reply};
use crate::view::chat_menu::{ChatAction, chat_actions};
use crate::view::chat_rows::row;
use crate::view::chat_search::ChatSearchEvent;
use crate::view::codes;
use crate::view::encryption::{answers_encrypted, fill as fill_encryption, mark_clear};
use crate::view::files::eml_name;
use crate::view::meetings;
use crate::view::names;
use crate::view::pages::{PAGE_SIZE, has_more, merge_older, refresh_newest};
use crate::view::photos;
use crate::view::read_marks::Visit;
use crate::view::subjects;
use crate::view::timeline::{QuoteView, build, first_unread, quote};
use crate::view::uploads;

/// The loaded part of a conversation.
#[derive(Clone, Copy)]
pub(super) struct Pages {
    /// The messages loaded, oldest first.
    pub(super) messages: Signal<Vec<MessageView>>,
    /// Whether older messages may exist.
    pub(super) more: Signal<bool>,
    /// Where *New* goes, decided on the first page (outer `None`: not yet).
    new_from: Signal<Option<Option<MessageId>>>,
    /// An older page is loading.
    loading: Signal<bool>,
}

impl Pages {
    /// Whether the first page is there (read in a reactive scope: it runs
    /// again once it is).
    pub(super) fn loaded(self) -> bool {
        self.new_from.read().is_some()
    }

    /// Whether `message` is loaded.
    pub(super) fn has(self, message: MessageId) -> bool {
        let messages = self.messages.peek();
        messages.iter().any(|view| view.message.id == message)
    }
}

/// The conversation pane for `id` (keyed by `id`: opening another
/// conversation mounts a fresh one).
#[component]
pub fn ConversationContainer(id: ConversationId, accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let header = use_header(env.pulse.clone(), id, state);
    let pages = use_pages(env.pulse.clone(), id, state);
    use_mark_read(env.pulse.clone(), id, (header, pages), state);
    let previews = use_previews(env.pulse.clone(), pages.messages);
    let blocked = use_blocked(env.pulse.clone(), state);
    let hits = chat_search::use_hits(env.pulse.clone(), id, state, s);
    chat_search::use_jump(env.pulse.clone(), id, pages, state, s);
    let codes = use_memo(move || codes::codes(&pages.messages.read()));
    let code_copied = use_signal(Copied::default);
    let reply_to = use_memo(move || state.composer.read().reply_to);
    let item = match &*header.read() {
        Some(Ok(item)) => item.clone(),
        // Gone, or its account is being removed: say so; the list still
        // works.
        Some(Err(error)) => return unavailable(error_text(s, error).headline),
        None => return rsx! { section { class: "conversation" } },
    };
    let mut known = accounts.into_iter().map(|view| view.account);
    let Some(account) = known.find(|account| account.id == item.account_id) else {
        return unavailable(s.error_not_found);
    };
    let own = account.own_addresses();
    let (now, tz) = (env.clock.now(), &env.time_zone);
    let book = (state.book)();
    let thread = item.peer.is_none();
    let person: Vec<_> = item.peer.iter().chain(&item.joined).cloned().collect();
    let (items, reply, open_answer, has_incoming) = {
        let messages = pages.messages.read();
        let new_from = (pages.new_from)().flatten();
        let mut items = build(&messages, new_from, now, tz, s);
        let locked = lock::is_closed(state, id);
        let title = item.title.as_deref().unwrap_or_default();
        addresses::fill(&mut items, &messages, &person);
        subjects::fill(&mut items, &messages, title, locked);
        photos::fill(&mut items, &previews.photos.read());
        let invitations = previews.invitations.read();
        meetings::fill(&mut items, &messages, &invitations, now, tz, s);
        codes::fill(&mut items, &codes.read());
        if thread {
            let blocked = blocked.read();
            let blocked = blocked.as_deref().unwrap_or_default();
            authors::fill(&mut items, &messages, blocked);
        }
        names::fill(&mut items, &messages, &book, s);
        if item.blocked {
            without_reply(&mut items);
        }
        uploads::fill(&mut items, &messages, &state.uploads.read(), s);
        fill_encryption(&mut items, &state.decrypting.read());
        if locked {
            mark_clear(&mut items, s);
        }
        let has_incoming = messages
            .iter()
            .any(|view| view.message.direction == Direction::Incoming);
        let reply = reply_quote(&messages, reply_to(), &book, s);
        let open_answer = answers_encrypted(&messages, reply_to());
        (items, reply, open_answer, has_incoming)
    };
    let found = hits.read().clone().flatten();
    let search = chat_search::view(state, found.as_deref(), now, tz, s);
    let on = PaneHandlers::new(&env, state, (id, account), pages, now, s);
    let shown = (state.original)().is_some();
    rsx! {
        ConversationPane {
            hidden: shown,
            header: row(&item, &book, now, tz, s),
            chat_actions: chat_actions(&item, has_incoming),
            search,
            highlighted: (state.highlight)(),
            replying_to: reply_to(),
            items,
            has_more: (pages.more)(),
            loading_more: (pages.loading)(),
            notice: (state.notice)(),
            file_states: (state.files)(),
            code_copied: code_copied().message,
            composer: rsx! {
                if item.blocked {
                    BlockedLine { onunblock: move |()| on.chat.call(ChatAction::Unblock) }
                } else {
                    ComposerContainer { conversation: id, account: item.account_id, own, person, thread, reply, answers_encrypted: open_answer }
                }
            },
            onchat: on.chat,
            onsearch: on.search,
            onmore: on.more,
            oncopy_code: move |code| copy_code(&env.platform.copy_text, state, code, code_copied, s),
            onreply: on.reply,
            onforward: on.forward,
            onshow_original: on.show_original,
            onsave_original: on.save_original,
            onblock: on.block,
            ondelete: on.delete,
            ondecrypt: on.decrypt,
            onfile: on.file,
            onretry: on.retry,
            onedit: on.edit,
            onconfirm: on.confirm,
            ondropfiles: on.drop_files,
        }
        if shown {
            OriginalContainer { onsave: on.save_original }
        }
    }
}

/// The conversation's row (its title, avatar and chat menu), read again
/// whenever the list or the conversation changes.
fn use_header(
    pulse: Arc<dyn Pulse>,
    id: ConversationId,
    state: AppState,
) -> Resource<CoreResult<ChatListItem>> {
    use_resource(move || {
        let _ = ((state.chats)(), (state.conversation)());
        let pulse = pulse.clone();
        async move { pulse.chat(id).await }
    })
}

/// The quote of the message the draft replies to, when it is on the page.
fn reply_quote(
    messages: &[MessageView],
    reply_to: Option<MessageId>,
    book: &PeopleBook,
    s: &Strings,
) -> Option<QuoteView> {
    let reply = reply_to?;
    messages
        .iter()
        .find(|view| view.message.id == reply)
        .map(|view| quote(&view.message, book, s))
}

/// The pane when the conversation cannot be shown: `text` says why.
fn unavailable(text: &str) -> Element {
    rsx! {
        section { class: "conversation",
            p { class: "notice", role: "status", {text} }
        }
    }
}

/// What the conversation pane's buttons do.
struct PaneHandlers {
    chat: EventHandler<ChatAction>,
    search: EventHandler<ChatSearchEvent>,
    more: EventHandler<()>,
    reply: EventHandler<MessageId>,
    forward: EventHandler<MessageId>,
    show_original: EventHandler<MessageId>,
    save_original: EventHandler<MessageId>,
    block: EventHandler<BlockOffer>,
    delete: EventHandler<MessageId>,
    decrypt: EventHandler<MessageId>,
    file: EventHandler<FileRequest>,
    retry: EventHandler<OutboxJobId>,
    edit: EventHandler<OutboxJobId>,
    confirm: EventHandler<OutboxJobId>,
    drop_files: EventHandler<Vec<FileData>>,
}

impl PaneHandlers {
    /// `now` stands in for a message's date when it is not on the page.
    fn new(
        env: &AppEnv,
        state: AppState,
        (id, account): (ConversationId, Account),
        pages: Pages,
        now: Timestamp,
        s: &'static Strings,
    ) -> Self {
        let (owner, messages) = ((id, account.id), pages.messages);
        let (env_more, env_reply, env_original) = (env.clone(), env.clone(), env.clone());
        let (env_retry, env_edit, env_confirm) = (env.clone(), env.clone(), env.clone());
        let (env_drop, env_decrypt) = (env.clone(), env.clone());
        Self {
            chat: chat_handler(env, state, id, s),
            search: chat_search::handler(state),
            block: blocked::handler(env, state, id, s),
            delete: EventHandler::new(move |message| {
                ask_delete(state, DeleteTarget::Message(message))
            }),
            decrypt: EventHandler::new(move |message| {
                encryption::decrypt(env_decrypt.pulse.clone(), state, (id, message), s);
            }),
            show_original: EventHandler::new(move |message| original::show(state, message)),
            more: EventHandler::new(move |()| {
                spawn(load_older(env_more.pulse.clone(), id, pages));
            }),
            reply: EventHandler::new(move |message| {
                composer::reply_to(&env_reply, owner, state, message);
            }),
            forward: EventHandler::new(move |message| {
                forward::open(state, &messages.peek(), message, &account);
            }),
            save_original: EventHandler::new(move |message: MessageId| {
                let env = &env_original;
                let found = messages
                    .peek()
                    .iter()
                    .find(|v| v.message.id == message)
                    .map(|v| v.message.date);
                let name = eml_name(found.unwrap_or(now), &env.time_zone);
                let (pulse, save) = (env.pulse.clone(), env.platform.save_download.clone());
                spawn(save_original(pulse, save, message, name, state, s));
            }),
            file: files::handler(
                env,
                state,
                move |file| files::file_name(&messages.peek(), file),
                s,
            ),
            retry: EventHandler::new(move |job| {
                spawn(retry(env_retry.pulse.clone(), job, state, s));
            }),
            edit: EventHandler::new(move |job| {
                spawn(take_back(env_edit.clone(), owner, job, state, s));
            }),
            confirm: EventHandler::new(move |job| {
                spawn(confirm(env_confirm.pulse.clone(), job, state, s));
            }),
            drop_files: EventHandler::new(move |files| {
                spawn(attach(env_drop.clone(), owner, files, state, s));
            }),
        }
    }
}

/// The newest page, loaded on open and after every change to the
/// conversation; older pages loaded on demand stay (plan U21).
fn use_pages(pulse: Arc<dyn Pulse>, id: ConversationId, state: AppState) -> Pages {
    let pages = Pages {
        messages: use_signal(Vec::new),
        more: use_signal(|| false),
        new_from: use_signal(|| None),
        loading: use_signal(|| false),
    };
    let _newest = use_resource(move || {
        let _ = (state.conversation)();
        let pulse = pulse.clone();
        async move {
            let Ok(page) = pulse.conversation_page(id, None, PAGE_SIZE).await else {
                return;
            };
            let Pages {
                mut messages,
                mut more,
                mut new_from,
                ..
            } = pages;
            if new_from.peek().is_none() {
                new_from.set(Some(first_unread(&page)));
            }
            let page_len = page.len();
            let merged = refresh_newest(&messages.peek(), page);
            // Only the newest page is loaded (first load, or replaced by
            // many new messages): older ones exist if it was full.
            if merged.len() == page_len {
                more.set(has_more(page_len, PAGE_SIZE));
            }
            messages.set(merged);
        }
    });
    pages
}

/// Says that a page is loading while it lives: a jump that is given up in
/// the middle of one must not leave the chat loading for ever.
struct Loading(Signal<bool>);

impl Loading {
    fn start(mut loading: Signal<bool>) -> Self {
        loading.set(true);
        Self(loading)
    }
}

impl Drop for Loading {
    fn drop(&mut self) {
        // The chat may be gone, and its signals with it.
        if let Ok(mut loading) = self.0.try_write() {
            *loading = false;
        }
    }
}

/// *Show earlier messages* (and a jump to a search hit).
pub(super) async fn load_older(pulse: Arc<dyn Pulse>, id: ConversationId, pages: Pages) {
    let Pages {
        mut messages,
        mut more,
        loading,
        ..
    } = pages;
    if *loading.peek() {
        return;
    }
    let _loading = Loading::start(loading);
    let oldest = messages.peek().first().map(|view| view.message.id);
    if let Ok(page) = pulse.conversation_page(id, oldest, PAGE_SIZE).await {
        more.set(has_more(page.len(), PAGE_SIZE));
        let merged = merge_older(&messages.peek(), page);
        messages.set(merged);
    }
}

/// Marks the conversation read when it shows new unread messages and the
/// window has focus ([`Visit::should_mark_read`]); runs again when either
/// changes.
fn use_mark_read(
    pulse: Arc<dyn Pulse>,
    id: ConversationId,
    (header, pages): (Resource<CoreResult<ChatListItem>>, Pages),
    state: AppState,
) {
    let focus = use_window_focus();
    let mut visit = use_hook(|| CopyValue::new(Visit::default()));
    use_effect(move || {
        let focused = focus.is_none_or(|focused| focused());
        let Some(Ok(item)) = &*header.read() else {
            return;
        };
        let messages = pages.messages.read();
        if visit.write().should_mark_read(item, &messages, focused) {
            let pulse = pulse.clone();
            let mut chats = state.chats;
            // Not tied to the effect: it finishes even if the
            // conversation closes meanwhile.
            dioxus::core::spawn_forever(async move {
                if pulse.mark_read(id).await.is_ok() {
                    chats += 1;
                }
            });
        }
    });
}

/// *Save original*: the message's source as an `.eml` in Downloads.
pub async fn save_original(
    pulse: Arc<dyn Pulse>,
    save: SaveDownload,
    message: MessageId,
    name: String,
    state: AppState,
    s: &'static Strings,
) {
    let mut notice = state.notice;
    let text = match pulse.message_source(message).await {
        Ok(source) => match save(name, source).await {
            Ok(saved) => (s.saved_to)(&saved),
            Err(_) => s.error_save.to_owned(),
        },
        Err(error) => error_text(s, &error).headline.to_owned(),
    };
    notice.set(Some(text));
}

/// *It arrived*.
pub async fn confirm(
    pulse: Arc<dyn Pulse>,
    job: OutboxJobId,
    state: AppState,
    s: &'static Strings,
) {
    if let Err(error) = pulse.confirm_outbox(job).await {
        let mut notice = state.notice;
        notice.set(Some(error_text(s, &error).headline.to_owned()));
    }
}

/// *Try again* and *Send again*.
pub async fn retry(pulse: Arc<dyn Pulse>, job: OutboxJobId, state: AppState, s: &'static Strings) {
    if let Err(error) = pulse.resend_outbox(job).await {
        lock::read_again_after(state, &error);
        let mut notice = state.notice;
        notice.set(Some(error_text(s, &error).headline.to_owned()));
    }
}
