//! The lock of a chat over the facade (ADR 0027): closing it takes one
//! click, opening it a question.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::Lock;
use pulse_core::{ConversationId, CoreError, EmailAddress, EncryptionError};

use super::env::AppEnv;
use super::state::AppState;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::composer::Addressed;
use crate::view::lock::LockView;
use crate::view::refresh::Refresh;

/// The lock the user sees beside the composer: a message goes out as it
/// says. No `Debug`, like [`LockView`].
#[derive(Clone, PartialEq, Eq)]
pub struct ShownLock {
    /// Whose composer it is.
    pub chat: ConversationId,
    /// The lock; `None` if there is nothing to choose.
    pub lock: Option<LockView>,
    /// The address the message goes out from, which the lock is about.
    pub from: EmailAddress,
    /// The address of the person it goes to; `None` in a thread.
    pub to: Option<EmailAddress>,
    /// What the composer held when the core was asked. The lock says nothing
    /// about a message that is addressed otherwise by now.
    pub asked: Addressed,
}

/// How a message goes out, as the user sees it. No `Debug`, like
/// [`ShownLock`].
#[derive(Clone, PartialEq, Eq)]
pub struct GoesOut {
    /// Encrypted, or in the clear.
    pub encrypted: bool,
    /// The address it goes out from.
    pub from: EmailAddress,
    /// The address of the person it goes to; `None` in a thread.
    pub to: Option<EmailAddress>,
}

/// How a message written in `chat` goes out. `None` if none may go out: the
/// lock holds it back, or is not known yet for what the composer holds.
pub fn goes_out(state: AppState, chat: ConversationId) -> Option<GoesOut> {
    let shown = state.lock.peek();
    let shown = shown.as_ref().filter(|shown| shown.chat == chat)?;
    if shown.asked != state.composer.peek().addressed(chat) {
        return None;
    }
    let lock = shown.lock.as_ref();
    let held = lock.is_some_and(|lock| lock.held.is_some());
    (!held).then(|| GoesOut {
        encrypted: lock.is_some_and(|lock| lock.closed),
        from: shown.from.clone(),
        to: shown.to.clone(),
    })
}

/// Whether the user sees a closed lock beside the composer of `chat`. Follows
/// it when it changes.
pub fn is_closed(state: AppState, chat: ConversationId) -> bool {
    let shown = state.lock.read();
    let shown = shown.as_ref().filter(|shown| shown.chat == chat);
    shown
        .and_then(|shown| shown.lock.as_ref())
        .is_some_and(|lock| lock.closed)
}

/// Another chat opens: its lock is not known, and no question about the last
/// one stays.
pub fn forget(state: AppState) {
    let mut lock = state.lock;
    lock.set(None);
    cancel(state);
}

/// The core refused to send as the lock said: what the user sees is out of
/// date, so it is read again.
pub fn read_again_after(state: AppState, error: &CoreError) {
    if EncryptionError::of(error).is_some() {
        state.refresh(Refresh {
            chats: true,
            ..Refresh::default()
        });
    }
}

/// The lock button of `chat`.
pub fn toggle(pulse: Arc<dyn Pulse>, state: AppState, chat: ConversationId, s: &'static Strings) {
    let shown = state.lock.peek().clone();
    let Some(lock) = shown
        .filter(|shown| shown.chat == chat)
        .and_then(|shown| shown.lock)
    else {
        return;
    };
    if lock.closed {
        let mut unlocking = state.unlocking;
        unlocking.set(Some(chat));
    } else {
        set(pulse, state, (chat, Lock::Closed), s);
    }
}

/// *Open the lock*: the question was answered.
pub fn open(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    let mut unlocking = state.unlocking;
    if let Some(chat) = unlocking.take() {
        set(pulse, state, (chat, Lock::Open), s);
    }
}

/// Closes the question; the lock stays closed.
pub fn cancel(state: AppState) {
    let mut unlocking = state.unlocking;
    unlocking.set(None);
}

/// Sets the lock. The core says the chat changed, and the composer reads
/// it again. Not tied to the pane, which may close meanwhile.
fn set(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    (chat, lock): (ConversationId, Lock),
    s: &'static Strings,
) {
    let mut notice = state.notice;
    notice.set(None);
    spawn_forever(async move {
        if let Err(error) = pulse.set_lock(chat, lock).await
            && state.open_conversation() == Some(chat)
        {
            notice.set(Some(error_text(s, &error).headline.to_owned()));
        }
    });
}

/// The question before the lock opens, while it is asked.
#[component]
pub fn UnlockingDialog() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    if (state.unlocking)().is_none() {
        return rsx! {};
    }
    rsx! {
        ConfirmDialog {
            title: s.lock_question,
            text: s.lock_question_text,
            confirm: s.lock_question_confirm,
            onconfirm: move |()| open(env.pulse.clone(), state, s),
            oncancel: move |()| cancel(state),
        }
    }
}
