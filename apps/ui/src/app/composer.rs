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
//! saved, so the client can save it when the window closes.
//!
//! [`DraftKeeper`]: super::drafts::DraftKeeper

use std::sync::Arc;
use std::time::Duration;

use dioxus::html::FileData;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::rules::Recipients;
use pulse_core::services::SendRequest;
use pulse_core::{AccountId, ConversationId};

use super::env::AppEnv;
use super::photos::use_draft_photos;
use super::state::AppState;
use crate::components::{Composer, ComposerFile};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::composer::Composer as Draft;
use crate::view::files::{check_attach_size, mime_for, type_badge};
use crate::view::format::file_size;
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
) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let owner = (conversation, account);
    use_draft(env.clone(), conversation, state, s);
    use_save_on_leave(env.clone(), owner, state);
    let photos = use_draft_photos(env.pulse.clone(), state);
    let recipients = use_recipients(env.pulse.clone(), conversation, state);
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
            photo: photos.read().get(&file.blob).cloned().unwrap_or_default(),
        })
        .collect();
    let env_edit = env.clone();
    let edit = move |change: Change| edit_draft(&env_edit, owner, state, change);
    let (remove, clear_reply) = (edit.clone(), edit.clone());
    let (env_send, env_files) = (env.clone(), env);
    rsx! {
        Composer {
            text: shown.text.clone(),
            files,
            reply: reply.filter(|_| shown.reply_to.is_some()),
            recipients: recipients.read().clone().flatten().and_then(|to| recipients_view(&to, thread, s)),
            can_send: ready && shown.can_send(),
            busy: !ready || shown.sending,
            oninput: move |text| edit(Change::Text(text)),
            onsend: move |()| {
                spawn(send(env_send.clone(), conversation, state, s));
            },
            onattach: move |picked| {
                spawn(attach(env_files.clone(), owner, picked, state, s));
            },
            onremove_file: move |index| remove(Change::RemoveFile(index)),
            onclear_reply: move |()| clear_reply(Change::ClearReply),
        }
    }
}

/// Whom the composer's message would go to; read again when the draft
/// answers another message and when the conversation changes.
fn use_recipients(
    pulse: Arc<dyn Pulse>,
    conversation: ConversationId,
    state: AppState,
) -> Resource<Option<Recipients>> {
    let addressed = use_memo(move || {
        let composer = state.composer.read();
        (composer.reply_to, composer.bcc.clone())
    });
    use_resource(move || {
        let _ = (state.conversation)();
        let (pulse, (reply_to, bcc)) = (pulse.clone(), addressed());
        async move {
            let request = SendRequest {
                conversation,
                body_text: String::new(),
                bcc,
                attachments: Vec::new(),
                reply_to,
                forward_of: None,
                draft_revision: None,
            };
            pulse.recipients(request).await.ok()
        }
    })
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
/// so the window closing before the autosave still saves it.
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

/// Sends the composer's message. The composer is read-only meanwhile; on
/// success it is emptied, on failure the text stays and the error shows.
pub async fn send(env: AppEnv, conversation: ConversationId, state: AppState, s: &'static Strings) {
    let (mut composer, mut notice) = (state.composer, state.notice);
    let guard = env.drafts.lock().lock_owned().await;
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
        Ok((_, Err(error))) => notice.set(Some(error_text(s, error).headline.to_owned())),
        Err(_) => notice.set(Some(s.error_storage.to_owned())),
    }
}

/// Adds picked files to the draft (each at most 25 MiB, refused before it
/// is read), then saves the draft so it refers to them.
pub async fn attach(
    env: AppEnv,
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
        match env.pulse.attach_file(name, mime, bytes.to_vec()).await {
            Ok(attachment) => {
                // A file stored for a draft that is gone is collected at
                // the next start.
                let accepted = {
                    let mut draft = composer.write();
                    let accepted = draft.may_save(owner.0);
                    if accepted {
                        draft.files.push(attachment);
                        draft.edited();
                    }
                    accepted
                };
                if accepted {
                    remember_pending(&env, owner, state);
                }
            }
            Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
        }
    }
    save_now(env, owner, state, None).await;
}
