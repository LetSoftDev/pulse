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
use super::namesakes::NewAddressContainer;
use super::original::{self, OriginalContainer};
use super::pages::{Pages, load_older, use_pages};
use super::previews::use_previews;
use super::print::{self, PrintRequest};
use super::reactions::{self, EmojiPickerContainer, HeldReactionContainer, use_emoji_picking};
use super::state::AppState;
use super::take_back::take_back;
use crate::components::{BlockedLine, FileRequest};
use crate::context::{use_language, use_strings, use_window_focus};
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
use crate::view::photos;
use crate::view::reactions::{
    HeldReaction, ReactionTap, Wording, close as close_reactions, fill as fill_reactions,
    on_message,
};
use crate::view::read_marks::Visit;
use crate::view::subjects;
use crate::view::timeline::{QuoteView, build, quote};
use crate::view::uploads;

/// The conversation pane for `id` (keyed by `id`: opening another
/// conversation mounts a fresh one).
#[component]
pub fn ConversationContainer(id: ConversationId, accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let language = use_language();
    let header = use_header(env.pulse.clone(), id, state);
    let pages = use_pages(env.pulse.clone(), id, state);
    use_mark_read(env.pulse.clone(), id, (header, pages), state);
    let previews = use_previews(env.pulse.clone(), pages.messages);
    let blocked = use_blocked(env.pulse.clone(), state);
    let hits = chat_search::use_hits(env.pulse.clone(), id, state, s);
    chat_search::use_jump(env.pulse.clone(), id, pages, state, s);
    let codes = use_memo(move || codes::codes(&pages.messages.read()));
    let code_copied = use_signal(Copied::default);
    let mut picking = use_emoji_picking(state, pages.messages);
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
        let wording = Wording {
            book: &book,
            thread,
            language,
        };
        fill_reactions(&mut items, &messages, wording);
        if item.blocked {
            without_reply(&mut items);
            close_reactions(&mut items);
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
    let picked = picking().and_then(|(message, place)| {
        let reactions = on_message(&items, message)?.clone();
        Some((message, place, reactions))
    });
    let held = HeldReaction::latest(&pages.messages.read(), now);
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
            picking_for: picked.as_ref().map(|(message, ..)| *message),
            items,
            has_more: (pages.more)(),
            loading_more: (pages.loading)(),
            notice: (state.notice)(),
            file_states: (state.files)(),
            code_copied: code_copied().message,
            toast: rsx! {
                if let Some(held) = held {
                    HeldReactionContainer { key: "{held.job}", held, onundo: on.unreact }
                }
            },
            composer: rsx! {
                if item.blocked {
                    BlockedLine { onunblock: move |()| on.chat.call(ChatAction::Unblock) }
                } else {
                    NewAddressContainer { item: item.clone(), onblock: move |()| on.chat.call(ChatAction::Block) }
                    ComposerContainer { conversation: id, account: item.account_id, own, person, thread, reply, answers_encrypted: open_answer }
                }
            },
            onchat: on.chat,
            onsearch: on.search,
            onmore: on.more,
            oncopy_code: move |code| copy_code(&env.platform.copy_text, state, code, code_copied, s),
            onreact: on.react,
            onpickemoji: move |picked| picking.set(Some(picked)),
            onreply: on.reply,
            onforward: on.forward,
            onshow_original: on.show_original,
            onstar: on.star,
            onprint: move |message| on.print.call(PrintRequest { message, original: None }),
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
        if let Some((message, place, reactions)) = picked {
            EmojiPickerContainer {
                place,
                reactions,
                ontap: move |tap| on.react.call((message, tap)),
                onclose: move |()| reactions::stop_picking(state),
            }
        }
        if shown {
            OriginalContainer { onsave: on.save_original, onprint: on.print }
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
    react: EventHandler<(MessageId, ReactionTap)>,
    unreact: EventHandler<OutboxJobId>,
    reply: EventHandler<MessageId>,
    forward: EventHandler<MessageId>,
    show_original: EventHandler<MessageId>,
    star: EventHandler<(MessageId, bool)>,
    print: EventHandler<PrintRequest>,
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
        let (env_react, env_unreact) = (env.clone(), env.clone());
        let env_star = env.clone();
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
            star: EventHandler::new(move |(message, starred)| {
                spawn(star(env_star.pulse.clone(), (message, starred), state, s));
            }),
            print: print::handler(env, state, messages, s),
            more: EventHandler::new(move |()| {
                spawn(load_older(env_more.pulse.clone(), id, pages));
            }),
            react: EventHandler::new(move |(message, tap)| {
                let pulse = env_react.pulse.clone();
                match tap {
                    ReactionTap::Put(emoji) => {
                        spawn(reactions::react(pulse, (message, emoji), state, s))
                    }
                    ReactionTap::TakeOff(job) => spawn(reactions::cancel(pulse, job, state, s)),
                };
            }),
            unreact: EventHandler::new(move |job| {
                spawn(reactions::cancel(env_unreact.pulse.clone(), job, state, s));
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

/// *Star* and *Remove star*.
pub async fn star(
    pulse: Arc<dyn Pulse>,
    (message, starred): (MessageId, bool),
    state: AppState,
    s: &'static Strings,
) {
    if let Err(error) = pulse.set_starred(message, starred).await {
        let mut notice = state.notice;
        notice.set(Some(error_text(s, &error).headline.to_owned()));
    }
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
