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
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::{
    AccountId, BlobId, ConversationId, CoreError, EmailAddress, EncryptionError, Timestamp,
};

use super::addressing::use_addressing;
use super::attach::{attach, use_pasted_files};
use super::drafts::use_appended_text;
use super::env::AppEnv;
use super::lock::GoesOut;
use super::photos::use_draft_photos;
use super::state::AppState;
use super::templates::{self, TemplatePickerContainer, use_templates};
use super::{key_check, lock, send_later};
use crate::components::{Composer, ComposerFile};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::address_choice::address_choice;
use crate::view::composer::Composer as Draft;
use crate::view::files::type_badge;
use crate::view::format::file_size;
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
    /// The user's addresses in that account, the main one first.
    own: Vec<EmailAddress>,
    /// The addresses of the person the chat is with, the main one first;
    /// empty in a thread.
    person: Vec<EmailAddress>,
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
    use_appended_text(&env.drafts, conversation, state);
    use_save_on_leave(env.clone(), owner, state);
    use_pasted_files(env.clone(), owner, state, s);
    let templates = use_templates(env.pulse.clone(), state);
    let photos = use_draft_photos(env.pulse.clone(), state);
    let addressing = use_addressing(
        env.pulse.clone(),
        (conversation, person.len() > 1),
        state,
        s,
    );
    let shown_lock = (state.lock)().filter(|shown| shown.chat == conversation);
    let current = state.composer.read().clone();
    // Until the lock of this very message is known, the user cannot see how
    // it goes out.
    let lock_known = shown_lock
        .as_ref()
        .is_some_and(|shown| shown.asked == current.addressed(conversation));
    // Until this conversation's draft is loaded, nothing of another one
    // shows, and nothing can be typed or sent.
    let ready = current.is_for(conversation);
    let shown = if ready { current } else { Draft::default() };
    let env_edit = env.clone();
    let edit = move |change: Change| {
        edit_draft(&env_edit, owner, state, change);
    };
    let (remove, clear_reply) = (edit.clone(), edit.clone());
    let (change_from, change_to, unsign) = (edit.clone(), edit.clone(), edit.clone());
    let addressing = addressing();
    // What the user picked shows at once; how it goes out is asked meanwhile.
    let from = addressing.as_ref().map(|found| found.from.clone());
    let from = picked_or(shown.from.as_ref(), &own, from);
    let to = addressing.as_ref().and_then(|found| found.to.clone());
    let to = picked_or(shown.to.as_ref(), &person, to);
    let signature = addressing
        .as_ref()
        .and_then(|found| found.signature.clone());
    let (env_send, env_files, env_slash) = (env.clone(), env.clone(), env.clone());
    let pulse = env.pulse;
    rsx! {
        Composer {
            text: shown.text.clone(),
            files: composer_files(&shown, &photos.read(), s),
            reply: reply.filter(|_| shown.reply_to.is_some()),
            recipients: addressing.and_then(|found| recipients_view(&found.recipients, &state.book.read(), thread, s)),
            sender: from.and_then(|from| address_choice(&own, &from)),
            receiver: to.and_then(|to| address_choice(&person, &to)),
            signature: signature.filter(|_| !shown.unsigned),
            answers_encrypted,
            lock: shown_lock.and_then(|shown| shown.lock),
            can_send: ready && lock_known && shown.can_send(),
            busy: !ready || shown.sending,
            focus: (state.composer_focus)(),
            oninput: move |text: String| {
                templates::typed_beside(state, &text);
                edit(Change::Text(text));
            },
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
            onfrom: move |index: usize| {
                if let Some(from) = own.get(index) {
                    change_from(Change::From(from.clone()));
                }
            },
            onto: move |index: usize| {
                if let Some(to) = person.get(index) {
                    change_to(Change::To(to.clone()));
                }
            },
            onunsign: move |()| unsign(Change::Unsigned),
            onslash: move |()| templates::slash(&env_slash, owner, state, &templates.peek()),
        }
        TemplatePickerContainer { owner, templates }
    }
}

/// The address the user `picked`, if it is among the `offered`, else the one
/// the core `found`.
fn picked_or(
    picked: Option<&EmailAddress>,
    offered: &[EmailAddress],
    found: Option<EmailAddress>,
) -> Option<EmailAddress> {
    let picked = picked.filter(|picked| offered.contains(picked));
    picked.cloned().or(found)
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
    /// Another address to write from was picked.
    From(EmailAddress),
    /// Another address of the person to write to was picked.
    To(EmailAddress),
    /// The signature was taken off.
    Unsigned,
}

/// An edit by the user from the composer or a message (*Reply*): applied
/// if it may be, then kept as pending and autosaved after the pause. Returns
/// whether it was applied.
pub fn edit_draft(env: &AppEnv, owner: Owner, state: AppState, change: Change) -> bool {
    let applied = may_edit(env, owner, state) && apply(state, owner.0, change);
    if applied {
        remember_pending(env, owner, state);
        spawn(autosave(env.clone(), owner, state));
    }
    applied
}

/// Whether the message of `owner` takes an edit now. Not while its draft is
/// about to be loaded anew: the edit would be lost.
pub(super) fn may_edit(env: &AppEnv, owner: Owner, state: AppState) -> bool {
    !env.drafts.is_behind(owner.0) && state.composer.peek().may_save(owner.0)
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
        Change::Reply(message) => {
            draft.reply_to = Some(message);
            // It goes to the address that wrote it.
            draft.to = None;
        }
        Change::From(from) if draft.from.as_ref() == Some(&from) => return false,
        Change::From(from) => draft.from = Some(from),
        Change::To(to) if draft.to.as_ref() == Some(&to) => return false,
        Change::To(to) => draft.to = Some(to),
        Change::Unsigned => draft.unsigned = true,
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
            let appended = env.drafts.appended(conversation);
            match env.pulse.draft(conversation).await {
                Ok(draft) => {
                    let mut draft = Draft::load(conversation, draft);
                    let mut picked = state.picked;
                    let ours = picked
                        .peek()
                        .as_ref()
                        .is_some_and(|picked| picked.chat == conversation);
                    if let Some(picked) = ours.then(|| picked.take()).flatten() {
                        draft.from = picked.from.or(draft.from);
                        draft.to = picked.to.or(draft.to);
                    }
                    composer.set(draft);
                    env.drafts.loaded(conversation, appended);
                }
                Err(error) => {
                    composer.set(Draft::default());
                    notice.set(Some(error_text(s, &error).headline.to_owned()));
                }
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
            if drafts.is_behind(owner.0) {
                return;
            }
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
        let behind = env.drafts.is_behind(conversation);
        if changed || behind || !composer.may_save(conversation) {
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

/// Sends the composer's message, encrypted if the user sees a closed lock,
/// from and to the addresses they see: now, or `at` the time they chose. The composer
/// is read-only meanwhile; on success it is emptied, on failure the text stays
/// and the error shows.
/// Nothing happens while the lock holds it back. The lock is the one of this
/// moment, not of when the work starts: the user may open another chat.
pub fn send(
    env: AppEnv,
    conversation: ConversationId,
    at: Option<Timestamp>,
    state: AppState,
    s: &'static Strings,
) -> impl Future<Output = ()> {
    let how = lock::goes_out(state, conversation);
    async move {
        if let Some(how) = how {
            send_as(env, conversation, (at, how), state, s).await;
        }
    }
}

async fn send_as(
    env: AppEnv,
    conversation: ConversationId,
    (at, how): (Option<Timestamp>, GoesOut),
    state: AppState,
    s: &'static Strings,
) {
    let (mut composer, mut notice) = (state.composer, state.notice);
    let guard = env.drafts.lock().lock_owned().await;
    // Its stored draft has more than the user saw, and is loaded in a moment.
    if env.drafts.is_behind(conversation) {
        return;
    }
    let request = {
        let mut draft = composer.write();
        let request = draft
            .may_save(conversation)
            .then(|| draft.send_request(conversation, how.encrypted))
            .flatten();
        let Some(mut request) = request else {
            return;
        };
        request.send_at = at;
        request.from = Some(how.from);
        request.to = how.to;
        draft.sending = true;
        request
    };
    let (pulse, drafts) = (env.pulse.clone(), env.drafts.clone());
    let result = tokio::spawn(async move {
        let sent = pulse.send_message(request).await;
        // The core deleted the draft the message was sent from; closing the
        // window must not bring it back. One not sent stays pending.
        if sent.is_ok() {
            drafts.forget(conversation);
        }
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
