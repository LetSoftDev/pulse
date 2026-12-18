//! The open conversation over the facade: header, pages, read state and
//! the actions on messages and files.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::ports::Clock;
use pulse_core::views::{ChatListItem, MessageView};
use pulse_core::{AttachmentId, ConversationId, CoreResult, MessageId, OutboxJobId};

use super::composer::{Change, ComposerContainer, Owner, apply, autosave, save_now};
use super::env::{AppEnv, SaveDownload};
use super::state::AppState;
use crate::components::FileState;
use crate::context::{use_strings, use_window_focus};
use crate::i18n::{Strings, error_text};
use crate::screens::ConversationPane;
use crate::view::chat_rows::row;
use crate::view::files::eml_name;
use crate::view::pages::{PAGE_SIZE, has_more, merge_older, refresh_newest};
use crate::view::refresh::should_mark_read;
use crate::view::timeline::{build, first_unread, quote};

/// The loaded part of a conversation.
#[derive(Clone, Copy)]
struct Pages {
    /// The messages loaded, oldest first.
    messages: Signal<Vec<MessageView>>,
    /// Whether older messages may exist.
    more: Signal<bool>,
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
    let pulse = env.pulse.clone();
    let header = use_resource(move || {
        let _ = ((state.chats)(), (state.conversation)());
        let pulse = pulse.clone();
        async move { pulse.chat(id).await }
    });
    let pages = use_pages(env.pulse.clone(), id, state);
    use_mark_read(env.pulse.clone(), id, header, state);
    let reply_to = use_memo(move || state.composer.read().reply_to);
    let item = match &*header.read() {
        Some(Ok(item)) => item.clone(),
        Some(Err(error)) => {
            // Gone, or its account is being removed: say so; the list
            // still works.
            let text = error_text(s, error).headline;
            return rsx! {
                section { class: "conversation",
                    p { class: "notice", role: "status", {text} }
                }
            };
        }
        None => return rsx! { section { class: "conversation" } },
    };
    let now = env.clock.now();
    let messages = pages.messages;
    let items = build(
        &messages.read(),
        (pages.new_from)().flatten(),
        now,
        &env.time_zone,
        s,
    );
    let reply = reply_to().and_then(|reply| {
        messages
            .read()
            .iter()
            .find(|view| view.message.id == reply)
            .map(|view| quote(&view.message, s))
    });
    let owner = (id, item.account_id);
    let save = env.platform.save_download.clone();
    let save_file = save.clone();
    let (pulse_more, pulse_retry, pulse_edit) =
        (env.pulse.clone(), env.pulse.clone(), env.pulse.clone());
    let (pulse_original, pulse_file, pulse_reply) =
        (env.pulse.clone(), env.pulse.clone(), env.pulse.clone());
    let (clock_edit, clock_reply) = (env.clock.clone(), env.clock.clone());
    let time_zone = env.time_zone.clone();
    rsx! {
        ConversationPane {
            header: row(&item, now, &env.time_zone, s),
            items,
            has_more: (pages.more)(),
            loading_more: (pages.loading)(),
            notice: (state.notice)(),
            file_states: (state.files)(),
            composer: rsx! { ComposerContainer { conversation: id, account: item.account_id, reply } },
            onmore: move |()| {
                spawn(load_older(pulse_more.clone(), id, pages));
            },
            onreply: move |message| {
                if apply(state, id, Change::Reply(message)) {
                    spawn(autosave(pulse_reply.clone(), clock_reply.clone(), owner, state));
                }
            },
            onsave_original: move |message: MessageId| {
                let date = messages.peek().iter().find(|v| v.message.id == message).map(|v| v.message.date);
                let name = eml_name(date.unwrap_or(now), &time_zone);
                spawn(save_original(pulse_original.clone(), save.clone(), message, name, state, s));
            },
            onfile: move |attachment| {
                let name = file_name(&messages.peek(), attachment);
                spawn(save_attachment(pulse_file.clone(), save_file.clone(), attachment, name, state, s));
            },
            onretry: move |job| {
                spawn(retry(pulse_retry.clone(), job, state, s));
            },
            onedit: move |job| {
                spawn(edit(pulse_edit.clone(), clock_edit.clone(), owner, job, state, s));
            },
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

/// *Show earlier messages*.
async fn load_older(pulse: Arc<dyn Pulse>, id: ConversationId, pages: Pages) {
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
    pulse: Arc<dyn Pulse>,
    clock: Arc<dyn Clock>,
    owner: Owner,
    job: OutboxJobId,
    state: AppState,
    s: &'static Strings,
) {
    save_now(pulse.clone(), clock, owner, state, None).await;
    let (mut draft, mut notice) = (state.draft, state.notice);
    match pulse.cancel_outbox(job).await {
        Ok(()) => draft += 1,
        Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
    }
}
