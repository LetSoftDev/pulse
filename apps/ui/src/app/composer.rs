//! The composer over the facade: the draft (loaded, autosaved after a
//! pause, saved when the conversation closes), files and sending.
//!
//! The composer signal is shared, so every save and send first checks
//! that it holds this conversation's loaded draft and that no send is in
//! flight (`Composer::may_save`). Saves and sends take the draft lock and
//! run their facade call as a tokio task, so leaving the conversation
//! (which cancels this scope's tasks) never cuts one off half-way.
//!
//! Every accepted edit is also kept in the [`DraftKeeper`] until it is
//! saved, so the client can save it when Pulse quits.
//!
//! [`DraftKeeper`]: super::drafts::DraftKeeper

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::rules::Recipients;
use pulse_core::services::SendRequest;
use pulse_core::{AccountId, BlobId, ConversationId, CoreError, EncryptionError, Timestamp};

use super::attach::{attach, use_pasted_files};
use super::env::AppEnv;
use super::lock::ShownLock;
use super::photos::use_draft_photos;
use super::state::AppState;
use super::{key_check, lock, send_later};
use crate::components::{Composer, ComposerFile};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::composer::Composer as Draft;
use crate::view::files::type_badge;
use crate::view::format::file_size;
use crate::view::lock::lock_view;
use crate::view::photos::PhotoState;
use crate::view::recipients::recipients_view;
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
    /// Whether several people get what is written here.
    thread: bool,
    reply: Option<QuoteView>,
    /// Whether it answers an encrypted message.
    answers_encrypted: bool,
) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let owner = (conversation, account);
    use_draft(env.clone(), conversation, state, s);
    use_save_on_leave(env.clone(), owner, state);
    use_pasted_files(env.clone(), owner, state, s);
    let photos = use_draft_photos(env.pulse.clone(), state);
    let recipients = use_addressing(env.pulse.clone(), conversation, state, s);
    let shown_lock = (state.lock)().filter(|shown| shown.chat == conversation);
    // Until the lock is known, the user cannot see how a message goes out.
    let lock_known = shown_lock.is_some();
    let current = state.composer.read().clone();
    // Until this conversation's draft is loaded, nothing of another one
    // shows, and nothing can be typed or sent.
    let ready = current.is_for(conversation);
    let shown = if ready { current } else { Draft::default() };
    let env_edit = env.clone();
    let edit = move |change: Change| edit_draft(&env_edit, owner, state, change);
    let (remove, clear_reply) = (edit.clone(), edit.clone());
    let (env_send, env_files, pulse) = (env.clone(), env.clone(), env.pulse);
    rsx! {
        Composer {
            text: shown.text.clone(),
            files: composer_files(&shown, &photos.read(), s),
            reply: reply.filter(|_| shown.reply_to.is_some()),
            recipients: recipients().and_then(|to| recipients_view(&to, thread, s)),
            answers_encrypted,
            lock: shown_lock.and_then(|shown| shown.lock),
            can_send: ready && lock_known && shown.can_send(),
            busy: !ready || shown.sending,
            focus: (state.composer_focus)(),
            oninput: move |text| edit(Change::Text(text)),
            onsend: move |()| {
                spawn(send(env_send.clone(), conversation, None, state, s));
            },
            onsend_later: move |()| send_later::ask(state, conversation),
            onattach: move |picked| {
                spawn(attach(env_files.clone(), owner, picked, state, s));
            },
            onremove_file: move |index| remove(Change::RemoveFile(index)),
            onclear_reply: move |()| clear_reply(Change::ClearReply),
            onlock: move |()| lock::toggle(pulse.clone(), state, conversation, s),
            onkey: move |address| key_check::ask(state, account, address),
        }
    }
}

/// The files of `draft` as the composer shows them.
fn composer_files(
    draft: &Draft,
    photos: &HashMap<BlobId, PhotoState>,
    s: &Strings,
) -> Vec<ComposerFile> {
    let files = draft.files.iter().map(|file| ComposerFile {
        name: file.file_name.clone(),
        size: file_size(file.size, s),
        badge: type_badge(&file.file_name, s),
        photo: photos.get(&file.blob).cloned().unwrap_or_default(),
    });
    files.collect()
}

/// Whom the composer's message would go to; its lock goes to
/// [`AppState::lock`]. Read again when the draft answers another message,
/// when the conversation changes, and when anything about the account does
/// (its key, somebody else's). If that fails, what was known stays: the core
/// looks at the lock again before it sends.
fn use_addressing(
    pulse: Arc<dyn Pulse>,
    conversation: ConversationId,
    state: AppState,
    s: &'static Strings,
) -> Signal<Option<Recipients>> {
    let mut recipients = use_signal(|| None);
    let addressed = use_memo(move || {
        let composer = state.composer.read();
        (composer.reply_to, composer.bcc.clone())
    });
    let _addressing = use_resource(move || {
        let _ = ((state.conversation)(), (state.chats)());
        let (pulse, (reply_to, bcc)) = (pulse.clone(), addressed());
        async move {
            let request = SendRequest {
                conversation,
                body_text: String::new(),
                bcc,
                attachments: Vec::new(),
                reply_to,
                forward_of: None,
                reveals_encrypted: false,
                encrypted: false,
                draft_revision: None,
                send_at: None,
            };
            let (mut lock, mut notice) = (state.lock, state.notice);
            match pulse.recipients(request).await {
                Ok(found) => {
                    lock.set(Some(ShownLock {
                        chat: conversation,
                        lock: lock_view(&found, s),
                    }));
                    recipients.set(Some(found.recipients));
                }
                Err(error) if recipients.peek().is_none() => {
                    notice.set(Some(error_text(s, &error).headline.to_owned()));
                }
                Err(_) => {}
            }
        }
    });
    recipients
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

/// An edit by the user from the composer or a message (*Reply*): applied
/// if it may be, then kept as pending and autosaved after the pause.
pub fn edit_draft(env: &AppEnv, owner: Owner, state: AppState, change: Change) {
    if apply(state, owner.0, change) {
        remember_pending(env, owner, state);
        spawn(autosave(env.clone(), owner, state));
    }
}

/// Applies `change` to the composer if it holds `conversation`'s draft
/// and no send is in flight; returns whether it did (then the draft is
/// due for [`remember_pending`] and an autosave).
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

/// The draft answers `message`; the user can type the answer at once.
pub(super) fn reply_to(
    env: &AppEnv,
    owner: Owner,
    state: AppState,
    message: pulse_core::MessageId,
) {
    edit_draft(env, owner, state, Change::Reply(message));
    let mut focus = state.composer_focus;
    focus += 1;
}

/// Loads the conversation's draft when it opens and after *Edit*. If it
/// cannot be read, the composer stays unavailable rather than empty (an
/// empty composer would save over the stored draft).
///
/// It is read under the draft lock: a save, a send or a message taken back
/// that is still under way changes it.
fn use_draft(env: AppEnv, conversation: ConversationId, state: AppState, s: &'static Strings) {
    let mut opening = use_hook(|| CopyValue::new(true));
    let _draft = use_resource(move || {
        let _ = (state.draft)();
        let env = env.clone();
        async move {
            let (mut composer, mut notice) = (state.composer, state.notice);
            // What an earlier visit left may be out of date: nothing can
            // be typed into it while the lock is awaited.
            if opening.replace(false) {
                composer.set(Draft::default());
            }
            let _saving = env.drafts.lock().lock_owned().await;
            match env.pulse.draft(conversation).await {
                Ok(draft) => composer.set(Draft::load(conversation, draft)),
                Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
            }
        }
    });
}

/// Saves a changed draft when the conversation closes (plan U22).
fn use_save_on_leave(env: AppEnv, owner: Owner, state: AppState) {
    use_drop(move || {
        // The app's signals are gone when the whole app closes; the
        // client then saves the pending draft.
        let Ok(composer) = state.composer.try_peek() else {
            return;
        };
        if composer.generation == 0 || !composer.may_save(owner.0) {
            return;
        }
        let generation = composer.generation;
        let draft = composer.to_draft(owner.0, owner.1, env.clock.now());
        let (pulse, drafts) = (env.pulse.clone(), env.drafts.clone());
        tokio::spawn(async move {
            let lock = drafts.lock();
            let _saving = lock.lock().await;
            if pulse.save_draft(draft).await.is_ok() {
                drafts.saved(owner.0, generation);
            }
        });
    });
}

/// Keeps the composer's draft as the unsaved one after an accepted edit,
/// so quitting before the autosave still saves it.
pub fn remember_pending(env: &AppEnv, (conversation, account): Owner, state: AppState) {
    let composer = state.composer.peek();
    if composer.may_save(conversation) {
        let draft = composer.to_draft(conversation, account, env.clock.now());
        env.drafts.remember(composer.generation, draft);
    }
}

/// Saves the draft after the autosave pause, unless it changed meanwhile
/// (a later autosave then saves it).
pub async fn autosave(env: AppEnv, owner: Owner, state: AppState) {
    let generation = state.composer.peek().generation;
    tokio::time::sleep(AUTOSAVE_PAUSE).await;
    save_now(env, owner, state, Some(generation)).await;
}

/// Saves the draft now if it may be saved (and, with `generation`, only
/// if it is still that edit). The pending draft is dropped once the
/// edit it holds is saved.
pub async fn save_now(
    env: AppEnv,
    (conversation, account): Owner,
    state: AppState,
    generation: Option<u64>,
) {
    let guard = env.drafts.lock().lock_owned().await;
    let (draft, saving) = {
        let composer = state.composer.peek();
        let changed = generation.is_some_and(|generation| generation != composer.generation);
        if changed || !composer.may_save(conversation) {
            return;
        }
        let draft = composer.to_draft(conversation, account, env.clock.now());
        (draft, composer.generation)
    };
    let at = draft.updated_at;
    let (pulse, drafts) = (env.pulse.clone(), env.drafts.clone());
    let saved = tokio::spawn(async move {
        let saved = pulse.save_draft(draft).await;
        if saved.is_ok() {
            drafts.saved(conversation, saving);
        }
        (guard, saved)
    })
    .await;
    // The lock is held until the composer knows, too.
    if matches!(saved, Ok((_, Ok(())))) {
        let mut composer = state.composer;
        let mut current = composer.write();
        if current.is_for(conversation) {
            current.saved(at);
        }
    }
}

/// Sends the composer's message, encrypted if the user sees a closed lock:
/// now, or `at` the time they chose. The composer is read-only meanwhile; on
/// success it is emptied, on failure the text stays and the error shows.
/// Nothing happens while the lock holds it back. The lock is the one of this
/// moment, not of when the work starts: the user may open another chat.
pub fn send(
    env: AppEnv,
    conversation: ConversationId,
    at: Option<Timestamp>,
    state: AppState,
    s: &'static Strings,
) -> impl Future<Output = ()> {
    let seals = lock::seals(state, conversation);
    async move {
        if let Some(encrypted) = seals {
            send_as(env, conversation, (at, encrypted), state, s).await;
        }
    }
}

async fn send_as(
    env: AppEnv,
    conversation: ConversationId,
    (at, encrypted): (Option<Timestamp>, bool),
    state: AppState,
    s: &'static Strings,
) {
    let (mut composer, mut notice) = (state.composer, state.notice);
    let guard = env.drafts.lock().lock_owned().await;
    let request = {
        let mut draft = composer.write();
        let request = draft
            .may_save(conversation)
            .then(|| draft.send_request(conversation, encrypted))
            .flatten();
        let Some(mut request) = request else {
            return;
        };
        request.send_at = at;
        draft.sending = true;
        request
    };
    // The core deletes the draft the message was sent from; closing the
    // window now must not bring it back.
    env.drafts.forget(conversation);
    let pulse = env.pulse.clone();
    let result = tokio::spawn(async move {
        let sent = pulse.send_message(request).await;
        (guard, sent)
    })
    .await;
    let mut draft = composer.write();
    if !draft.is_for(conversation) {
        return;
    }
    draft.sending = false;
    match &result {
        Ok((_, Ok(_))) => {
            draft.sent();
            notice.set(None);
        }
        Ok((_, Err(error))) => {
            lock::read_again_after(state, error);
            // The dialog stayed open past the time it offered.
            let passed = matches!(error, CoreError::Validation(_))
                && EncryptionError::of(error).is_none()
                && at.is_some_and(|at| at <= env.clock.now());
            let text = if passed {
                s.when_passed
            } else {
                error_text(s, error).headline
            };
            notice.set(Some(text.to_owned()));
        }
        Err(_) => notice.set(Some(s.error_storage.to_owned())),
    }
}
