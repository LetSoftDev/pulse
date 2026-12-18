//! The composer over the facade: the draft (loaded, autosaved after a
//! pause, saved when the conversation closes), files and sending.
//!
//! The composer signal is shared, so every save and send first checks
//! that it holds this conversation's loaded draft and that no send is in
//! flight (`Composer::may_save`). Saves and sends take the draft lock and
//! run their facade call as a tokio task, so leaving the conversation
//! (which cancels this scope's tasks) never cuts one off half-way.

use std::sync::Arc;
use std::time::Duration;

use dioxus::html::FileData;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::ports::Clock;
use pulse_core::{AccountId, ConversationId};

use super::env::AppEnv;
use super::state::AppState;
use crate::components::{Composer, ComposerFile};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::composer::Composer as Draft;
use crate::view::files::{check_attach_size, mime_for, type_badge};
use crate::view::format::file_size;
use crate::view::timeline::QuoteView;

/// The pause after the last edit before the draft is saved (plan U22).
const AUTOSAVE_PAUSE: Duration = Duration::from_millis(800);

/// Whose draft: the conversation and its account.
pub type Owner = (ConversationId, AccountId);

/// The composer of the open conversation; `reply` is the quote of the
/// message replied to, when it is on the page.
#[component]
pub fn ComposerContainer(
    conversation: ConversationId,
    account: AccountId,
    reply: Option<QuoteView>,
) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let owner = (conversation, account);
    use_draft(env.pulse.clone(), conversation, state, s);
    use_save_on_leave(env.pulse.clone(), env.clock.clone(), owner, state);
    let current = state.composer.read().clone();
    // Until this conversation's draft is loaded, nothing of another one
    // shows, and nothing can be typed or sent.
    let ready = current.is_for(conversation);
    let shown = if ready { current } else { Draft::default() };
    let files: Vec<_> = shown
        .files
        .iter()
        .map(|file| ComposerFile {
            name: file.file_name.clone(),
            size: file_size(file.size, s),
            badge: type_badge(&file.file_name, s),
        })
        .collect();
    let (pulse, clock) = (env.pulse.clone(), env.clock.clone());
    let edit = move |change: Change| {
        if apply(state, conversation, change) {
            spawn(autosave(pulse.clone(), clock.clone(), owner, state));
        }
    };
    let (remove, clear_reply) = (edit.clone(), edit.clone());
    let (pulse_send, pulse_files, clock_files) =
        (env.pulse.clone(), env.pulse.clone(), env.clock.clone());
    rsx! {
        Composer {
            text: shown.text.clone(),
            files,
            reply: reply.filter(|_| shown.reply_to.is_some()),
            can_send: ready && shown.can_send(),
            busy: !ready || shown.sending,
            oninput: move |text| edit(Change::Text(text)),
            onsend: move |()| {
                spawn(send(pulse_send.clone(), conversation, state, s));
            },
            onattach: move |picked| {
                spawn(attach(pulse_files.clone(), clock_files.clone(), owner, picked, state, s));
            },
            onremove_file: move |index| remove(Change::RemoveFile(index)),
            onclear_reply: move |()| clear_reply(Change::ClearReply),
        }
    }
}

/// An edit by the user.
#[derive(Clone)]
pub enum Change {
    /// The text changed.
    Text(String),
    /// The file at this index was removed.
    RemoveFile(usize),
    /// The reply chip was closed.
    ClearReply,
    /// *Reply* on a message.
    Reply(pulse_core::MessageId),
}

/// Applies `change` to the composer if it holds `conversation`'s draft
/// and no send is in flight; returns whether it did (then the draft is
/// due for an autosave).
pub fn apply(state: AppState, conversation: ConversationId, change: Change) -> bool {
    let mut composer = state.composer;
    let mut draft = composer.write();
    if !draft.may_save(conversation) {
        return false;
    }
    match change {
        Change::Text(text) => draft.text = text,
        Change::RemoveFile(index) if index < draft.files.len() => {
            draft.files.remove(index);
        }
        Change::RemoveFile(_) => return false,
        Change::ClearReply => draft.reply_to = None,
        Change::Reply(message) => draft.reply_to = Some(message),
    }
    draft.edited();
    true
}

/// Loads the conversation's draft when it opens and after *Edit*. If it
/// cannot be read, the composer stays unavailable rather than empty (an
/// empty composer would save over the stored draft).
fn use_draft(
    pulse: Arc<dyn Pulse>,
    conversation: ConversationId,
    state: AppState,
    s: &'static Strings,
) {
    let _draft = use_resource(move || {
        let _ = (state.draft)();
        let pulse = pulse.clone();
        async move {
            let (mut composer, mut notice) = (state.composer, state.notice);
            match pulse.draft(conversation).await {
                Ok(draft) => composer.set(Draft::load(conversation, draft)),
                Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
            }
        }
    });
}

/// Saves a changed draft when the conversation closes (plan U22).
fn use_save_on_leave(pulse: Arc<dyn Pulse>, clock: Arc<dyn Clock>, owner: Owner, state: AppState) {
    use_drop(move || {
        // The app's signals are gone when the whole app closes.
        let (Ok(composer), Ok(lock)) = (state.composer.try_peek(), state.draft_lock.try_peek())
        else {
            return;
        };
        if composer.generation == 0 || !composer.may_save(owner.0) {
            return;
        }
        let draft = composer.to_draft(owner.0, owner.1, clock.now());
        let lock = Arc::clone(&lock);
        let pulse = pulse.clone();
        tokio::spawn(async move {
            let _saving = lock.lock().await;
            let _ = pulse.save_draft(draft).await;
        });
    });
}

/// Saves the draft after [`AUTOSAVE_PAUSE`], unless it changed meanwhile
/// (a later autosave then saves it).
pub async fn autosave(pulse: Arc<dyn Pulse>, clock: Arc<dyn Clock>, owner: Owner, state: AppState) {
    let generation = state.composer.peek().generation;
    tokio::time::sleep(AUTOSAVE_PAUSE).await;
    save_now(pulse, clock, owner, state, Some(generation)).await;
}

/// Saves the draft now if it may be saved (and, with `generation`, only
/// if it is still that edit).
pub async fn save_now(
    pulse: Arc<dyn Pulse>,
    clock: Arc<dyn Clock>,
    (conversation, account): Owner,
    state: AppState,
    generation: Option<u64>,
) {
    let lock = Arc::clone(&state.draft_lock.peek());
    let guard = lock.lock_owned().await;
    let draft = {
        let composer = state.composer.peek();
        let changed = generation.is_some_and(|generation| generation != composer.generation);
        if changed || !composer.may_save(conversation) {
            return;
        }
        composer.to_draft(conversation, account, clock.now())
    };
    let at = draft.updated_at;
    let saved = tokio::spawn(async move {
        let saved = pulse.save_draft(draft).await;
        drop(guard);
        saved
    })
    .await;
    if matches!(saved, Ok(Ok(()))) {
        let mut composer = state.composer;
        let mut current = composer.write();
        if current.is_for(conversation) {
            current.saved(at);
        }
    }
}

/// Sends the composer's message. The composer is read-only meanwhile; on
/// success it is emptied, on failure the text stays and the error shows.
pub async fn send(
    pulse: Arc<dyn Pulse>,
    conversation: ConversationId,
    state: AppState,
    s: &'static Strings,
) {
    let (mut composer, mut notice) = (state.composer, state.notice);
    let lock = Arc::clone(&state.draft_lock.peek());
    let guard = lock.lock_owned().await;
    let request = {
        let mut draft = composer.write();
        let request = draft
            .may_save(conversation)
            .then(|| draft.send_request(conversation))
            .flatten();
        let Some(request) = request else {
            return;
        };
        draft.sending = true;
        request
    };
    let result = tokio::spawn(async move {
        let sent = pulse.send_message(request).await;
        drop(guard);
        sent
    })
    .await;
    let mut draft = composer.write();
    if !draft.is_for(conversation) {
        return;
    }
    draft.sending = false;
    match result {
        Ok(Ok(_)) => {
            draft.sent();
            notice.set(None);
        }
        Ok(Err(error)) => notice.set(Some(error_text(s, &error).headline.to_owned())),
        Err(_) => notice.set(Some(s.error_storage.to_owned())),
    }
}

/// Adds picked files to the draft (each at most 25 MiB, refused before it
/// is read), then saves the draft so it refers to them.
pub async fn attach(
    pulse: Arc<dyn Pulse>,
    clock: Arc<dyn Clock>,
    owner: Owner,
    picked: Vec<FileData>,
    state: AppState,
    s: &'static Strings,
) {
    let (mut composer, mut notice) = (state.composer, state.notice);
    for file in picked {
        let name = file.name();
        if check_attach_size(file.size()).is_err() {
            notice.set(Some((s.file_too_large)(&name)));
            continue;
        }
        let Ok(bytes) = file.read_bytes().await else {
            notice.set(Some(s.error_storage.to_owned()));
            continue;
        };
        let mime = mime_for(&name).to_owned();
        match pulse.attach_file(name, mime, bytes.to_vec()).await {
            Ok(attachment) => {
                // A file stored for a draft that is gone is collected at
                // the next start.
                let mut draft = composer.write();
                if draft.may_save(owner.0) {
                    draft.files.push(attachment);
                    draft.edited();
                }
            }
            Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
        }
    }
    save_now(pulse, clock, owner, state, None).await;
}
