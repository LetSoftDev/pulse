//! The open conversation over the facade: header, pages, read state and
//! the actions on messages and files.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::{ChatListItem, MessageView};
use pulse_core::{AttachmentId, ConversationId, CoreResult, MessageId, OutboxJobId, Timestamp};

use super::chat_actions::{DeleteQuestionDialog, ask_delete, chat_handler};
use super::chat_search;
use super::composer::{Change, ComposerContainer, Owner, edit_draft, save_now};
use super::env::{AppEnv, SaveDownload};
use super::original::{self, OriginalContainer};
use super::state::AppState;
use crate::components::FileState;
use crate::context::{use_strings, use_window_focus};
use crate::i18n::{Strings, error_text};
use crate::screens::ConversationPane;
use crate::view::chat_menu::{ChatAction, chat_actions};
use crate::view::chat_rows::row;
use crate::view::chat_search::ChatSearchEvent;
use crate::view::files::eml_name;
use crate::view::pages::{PAGE_SIZE, has_more, merge_older, refresh_newest};
use crate::view::refresh::should_mark_read;
use crate::view::timeline::{QuoteView, build, first_unread, quote};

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

/// The conversation pane for `id` (keyed by `id`: opening another
/// conversation mounts a fresh one).
#[component]
pub fn ConversationContainer(id: ConversationId) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let header = use_header(env.pulse.clone(), id, state);
    let pages = use_pages(env.pulse.clone(), id, state);
    use_mark_read(env.pulse.clone(), id, header, state);
    let hits = chat_search::use_hits(env.pulse.clone(), id, state, s);
    chat_search::use_jump(env.pulse.clone(), id, pages, state);
    let reply_to = use_memo(move || state.composer.read().reply_to);
    let item = match &*header.read() {
        Some(Ok(item)) => item.clone(),
        // Gone, or its account is being removed: say so; the list still
        // works.
        Some(Err(error)) => return unavailable(error_text(s, error).headline),
        None => return rsx! { section { class: "conversation" } },
    };
    let (now, tz) = (env.clock.now(), &env.time_zone);
    let (items, reply) = {
        let messages = pages.messages.read();
        let new_from = (pages.new_from)().flatten();
        let items = build(&messages, new_from, now, tz, s);
        (items, reply_quote(&messages, reply_to(), s))
    };
    let found = hits.read().clone().flatten();
    let search = chat_search::view(state, found.as_deref(), now, tz, s);
    let on = PaneHandlers::new(&env, state, (id, item.account_id), pages, now, s);
    let shown = (state.original)().is_some();
    rsx! {
        ConversationPane {
            hidden: shown,
            header: row(&item, now, tz, s),
            chat_actions: chat_actions(&item),
            search,
            highlighted: (state.highlight)(),
            items,
            has_more: (pages.more)(),
            loading_more: (pages.loading)(),
            notice: (state.notice)(),
            file_states: (state.files)(),
            composer: rsx! { ComposerContainer { conversation: id, account: item.account_id, reply } },
            onchat: on.chat,
            onsearch: on.search,
            onmore: on.more,
            onreply: on.reply,
            onshow_original: on.show_original,
            onsave_original: on.save_original,
            ondelete: on.delete,
            onfile: on.file,
            onretry: on.retry,
            onedit: on.edit,
        }
        if shown {
            OriginalContainer { onsave: on.save_original }
        }
        DeleteQuestionDialog {}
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
    s: &Strings,
) -> Option<QuoteView> {
    let reply = reply_to?;
    messages
        .iter()
        .find(|view| view.message.id == reply)
        .map(|view| quote(&view.message, s))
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
    show_original: EventHandler<MessageId>,
    save_original: EventHandler<MessageId>,
    delete: EventHandler<MessageId>,
    file: EventHandler<AttachmentId>,
    retry: EventHandler<OutboxJobId>,
    edit: EventHandler<OutboxJobId>,
}

impl PaneHandlers {
    /// `now` stands in for a message's date when it is not on the page.
    fn new(
        env: &AppEnv,
        state: AppState,
        owner: Owner,
        pages: Pages,
        now: Timestamp,
        s: &'static Strings,
    ) -> Self {
        let (id, messages) = (owner.0, pages.messages);
        let (env_more, env_reply, env_original) = (env.clone(), env.clone(), env.clone());
        let (env_file, env_retry, env_edit) = (env.clone(), env.clone(), env.clone());
        Self {
            chat: chat_handler(env, state, id, s),
            search: chat_search::handler(state),
            delete: EventHandler::new(move |message| ask_delete(state, message)),
            show_original: EventHandler::new(move |message| original::show(state, message)),
            more: EventHandler::new(move |()| {
                spawn(load_older(env_more.pulse.clone(), id, pages));
            }),
            reply: EventHandler::new(move |message| {
                edit_draft(&env_reply, owner, state, Change::Reply(message));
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
            file: EventHandler::new(move |attachment| {
                let name = file_name(&messages.peek(), attachment);
                let (pulse, save) = (
                    env_file.pulse.clone(),
                    env_file.platform.save_download.clone(),
                );
                spawn(save_attachment(pulse, save, attachment, name, state, s));
            }),
            retry: EventHandler::new(move |job| {
                spawn(retry(env_retry.pulse.clone(), job, state, s));
            }),
            edit: EventHandler::new(move |job| {
                spawn(edit(env_edit.clone(), owner, job, state, s));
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

/// *Show earlier messages* (and a jump to a search hit).
pub(super) async fn load_older(pulse: Arc<dyn Pulse>, id: ConversationId, pages: Pages) {
    let Pages {
        mut messages,
        mut more,
        mut loading,
        ..
    } = pages;
    if *loading.peek() {
        return;
    }
    loading.set(true);
    let oldest = messages.peek().first().map(|view| view.message.id);
    if let Ok(page) = pulse.conversation_page(id, oldest, PAGE_SIZE).await {
        more.set(has_more(page.len(), PAGE_SIZE));
        let merged = merge_older(&messages.peek(), page);
        messages.set(merged);
    }
    loading.set(false);
}

/// Marks the conversation read while it shows unread messages and the
/// window has focus (plan U11, I5); runs again when either changes.
fn use_mark_read(
    pulse: Arc<dyn Pulse>,
    id: ConversationId,
    header: Resource<CoreResult<ChatListItem>>,
    state: AppState,
) {
    let focus = use_window_focus();
    use_effect(move || {
        let focused = focus.is_none_or(|focused| focused());
        let Some(Ok(item)) = &*header.read() else {
            return;
        };
        if should_mark_read(Some(id), item, focused) {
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

fn file_name(messages: &[MessageView], attachment: AttachmentId) -> String {
    messages
        .iter()
        .flat_map(|view| &view.message.attachments)
        .find(|file| file.id == attachment)
        .map_or_else(|| "file".to_owned(), |file| file.meta.file_name.clone())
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

/// A file card's download: the attachment's bytes into Downloads.
pub async fn save_attachment(
    pulse: Arc<dyn Pulse>,
    save: SaveDownload,
    attachment: AttachmentId,
    name: String,
    state: AppState,
    s: &'static Strings,
) {
    let (mut files, mut notice) = (state.files, state.notice);
    files.write().insert(attachment, FileState::Working);
    let outcome = match pulse.attachment_content(attachment).await {
        Ok(content) => save(name, content)
            .await
            .map_err(|_| s.error_save.to_owned()),
        Err(error) => Err(error_text(s, &error).headline.to_owned()),
    };
    match outcome {
        Ok(saved) => {
            files.write().insert(attachment, FileState::Saved);
            notice.set(Some((s.saved_to)(&saved)));
        }
        Err(reason) => {
            files.write().insert(attachment, FileState::Failed(reason));
        }
    }
}

/// *Try again* and *Send again*.
pub async fn retry(pulse: Arc<dyn Pulse>, job: OutboxJobId, state: AppState, s: &'static Strings) {
    if let Err(error) = pulse.resend_outbox(job).await {
        let mut notice = state.notice;
        notice.set(Some(error_text(s, &error).headline.to_owned()));
    }
}

/// *Edit*: the failed message goes back into the draft. What is in the
/// composer is saved first, so the reload loses nothing typed.
pub async fn edit(
    env: AppEnv,
    owner: Owner,
    job: OutboxJobId,
    state: AppState,
    s: &'static Strings,
) {
    save_now(env.clone(), owner, state, None).await;
    let (mut draft, mut notice) = (state.draft, state.notice);
    match env.pulse.cancel_outbox(job).await {
        Ok(()) => {
            // The composer is reloaded from the core, which now holds the
            // message too: an older unsaved draft must not overwrite it.
            env.drafts.forget(owner.0);
            draft += 1;
        }
        Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
    }
}
