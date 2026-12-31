//! The app lock over the facade (ADR 0041): the lock screen instead of the
//! mail, and the question of the system before it opens or changes.
//!
//! Once it was opened, the app stays behind the lock screen, out of sight and
//! out of reach: what is typed there, a sign-in in the browser or an export
//! goes on. Before that nothing of the mail is even read.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::events::CoreEvent;
use pulse_core::facade::Pulse;
use pulse_core::model::{AutoLock, OwnerAnswer};
use pulse_core::{CoreError, CoreResult};

use super::env::AppEnv;
use super::state::AppState;
use super::wipe;
use crate::components::InfoDialog;
use crate::context::{WindowFocus, use_strings, use_window_focus};
use crate::i18n::Strings;
use crate::screens::LockedScreen;
use crate::view::app_lock::OwnerQuestion;

/// Knows from the first moment whether Pulse is locked.
pub(super) fn use_app_lock(env: &AppEnv, state: AppState) {
    use_hook(|| {
        let mut lock = state.app_lock;
        lock.set(env.pulse.app_lock());
    });
}

/// Keeps up with the core.
pub(super) fn follow(event: CoreEvent, pulse: &dyn Pulse, state: AppState) {
    if !matches!(event, CoreEvent::AppLockChanged | CoreEvent::Resynced) {
        return;
    }
    let now = pulse.app_lock();
    let mut lock = state.app_lock;
    if *lock.peek() != now {
        lock.set(now);
        forget_failure(state);
    }
    if now.locked {
        // Its dialog is not behind the lock screen, but over it.
        wipe::cancel(state);
    }
}

/// What went wrong in Settings is no news on the lock screen, nor the other way
/// round, nor when Settings opens again.
pub(super) fn forget_failure(state: AppState) {
    let mut question = state.owner_question;
    let is_over = matches!(
        *question.peek(),
        OwnerQuestion::Failed(_) | OwnerQuestion::NoPassword
    );
    if is_over {
        question.set(OwnerQuestion::Idle);
    }
}

/// Whether the app is there at all: from the first time it is open on.
pub(super) fn use_was_open(state: AppState) -> bool {
    let mut was_open = use_hook(|| CopyValue::new(false));
    if !state.app_lock.read().locked {
        was_open.set(true);
    }
    was_open()
}

/// For everything below: the window has no focus while Pulse is locked, so
/// that no message counts as read behind the lock screen.
pub(super) fn use_focus_unless_locked(state: AppState) {
    let window = use_window_focus();
    let is_seen = move |locked: bool| !locked && window.is_none_or(|focused| focused());
    let mut seen = use_signal(|| is_seen(state.app_lock.peek().locked));
    use_context_provider(|| WindowFocus(seen));
    use_effect(move || {
        let now = is_seen(state.app_lock.read().locked);
        if *seen.peek() != now {
            seen.set(now);
        }
    });
}

/// *Unlock*.
fn unlock(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    ask(state, s, OwnerQuestion::Unprotected, async move {
        pulse.unlock_app(s.app_unlock_reason.to_owned()).await
    });
}

/// The user chose in Settings when Pulse locks.
pub(super) fn choose(pulse: Arc<dyn Pulse>, state: AppState, auto: AutoLock, s: &'static Strings) {
    if state.app_lock.peek().auto == auto {
        return;
    }
    // Turned off, it needs no password.
    let without_password = match auto {
        AutoLock::Off => OwnerQuestion::Idle,
        _ => OwnerQuestion::NoPassword,
    };
    ask(state, s, without_password, async move {
        let reason = s.app_lock_change_reason.to_owned();
        pulse.set_auto_lock(auto, reason).await
    });
}

/// Waits for the answer to `question`, one at a time; `without_password` is
/// how it ends on a Mac that has none.
fn ask(
    state: AppState,
    s: &'static Strings,
    without_password: OwnerQuestion,
    question: impl Future<Output = CoreResult<OwnerAnswer>> + 'static,
) {
    let mut asked = state.owner_question;
    if asked.replace(OwnerQuestion::Asking) == OwnerQuestion::Asking {
        return;
    }
    // Not tied to the screen that asked: the answer takes it away.
    spawn_forever(async move {
        asked.set(match question.await {
            Ok(OwnerAnswer::Confirmed | OwnerAnswer::Refused) => OwnerQuestion::Idle,
            Ok(OwnerAnswer::Unavailable) => without_password,
            Err(CoreError::Storage(_)) => OwnerQuestion::Failed(s.error_storage),
            Err(_) => OwnerQuestion::Failed(s.app_lock_failed),
        });
    });
}

/// The lock screen, while Pulse is locked.
#[component]
pub(super) fn LockedContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    if !(state.app_lock)().locked {
        return rsx! {};
    }
    let question = (state.owner_question)();
    let failed = match question {
        OwnerQuestion::Failed(why) => Some(why),
        _ => None,
    };
    rsx! {
        LockedScreen {
            asking: question == OwnerQuestion::Asking,
            failed,
            onunlock: move |()| unlock(env.pulse.clone(), state, s),
        }
    }
}

/// Says that the lock opened without a check.
#[component]
pub(super) fn UnprotectedDialog() -> Element {
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut question = state.owner_question;
    if question() != OwnerQuestion::Unprotected {
        return rsx! {};
    }
    rsx! {
        InfoDialog {
            title: s.app_lock_unprotected_title,
            text: s.app_lock_unprotected_text,
            close: s.done,
            escapes: true,
            onclose: move |()| question.set(OwnerQuestion::Idle),
        }
    }
}

#[cfg(test)]
#[path = "app_lock_tests.rs"]
mod tests;
