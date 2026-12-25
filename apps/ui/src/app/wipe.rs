//! Deleting all local data (plan U34): the question, the wait while the
//! client deletes everything, what was left, then quitting.

use dioxus::prelude::*;

use super::env::{AppEnv, Platform};
use super::state::AppState;
use crate::components::{ConfirmDialog, InfoDialog};
use crate::context::use_strings;
use crate::i18n::Strings;

/// Where a wipe is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WipeStep {
    /// Nothing asked.
    #[default]
    Idle,
    /// The question is open.
    Asking,
    /// The client is deleting: the window waits, nothing else can be
    /// pressed.
    Running,
    /// Done, but this many keychain entries are left; the user reads
    /// that, then quits.
    KeychainLeft(u32),
    /// Some data files could not be deleted, and this many keychain
    /// entries are left; the user reads that, then quits.
    Failed(u32),
}

impl WipeStep {
    /// Whether the dialog covers the window (the rest is `inert`).
    #[must_use]
    pub const fn is_open(self) -> bool {
        !matches!(self, Self::Idle)
    }
}

/// *Delete all data on this Mac…*: opens the question.
pub fn ask(state: AppState) {
    let mut step = state.wipe;
    if *step.peek() == WipeStep::Idle {
        step.set(WipeStep::Asking);
    }
}

/// *Cancel*: closes the question (not while the wipe runs).
pub fn cancel(state: AppState) {
    let mut step = state.wipe;
    if *step.peek() == WipeStep::Asking {
        step.set(WipeStep::Idle);
    }
}

/// *Delete everything*: the client deletes, in a task of the caller's
/// scope; then the window closes, or first says what was left.
pub fn confirm(platform: &Platform, state: AppState) {
    let mut step = state.wipe;
    if *step.peek() != WipeStep::Asking {
        return;
    }
    step.set(WipeStep::Running);
    let wiping = (platform.wipe)();
    let quit = platform.quit.clone();
    let show_unread = platform.show_unread.clone();
    spawn(async move {
        let wiped = wiping.await;
        // The last words may stay on screen a while; the mail is gone.
        if wiped.is_ok() {
            show_unread(0);
        }
        match wiped {
            Ok(outcome) if outcome.files_left => step.set(WipeStep::Failed(outcome.keychain_left)),
            Ok(outcome) if outcome.keychain_left == 0 => quit(),
            Ok(outcome) => step.set(WipeStep::KeychainLeft(outcome.keychain_left)),
            Err(_) => step.set(WipeStep::Failed(0)),
        }
    });
}

/// What a wipe that could not delete every file says, with the keychain
/// entries left too when there are any.
#[must_use]
pub fn failed_text(s: &Strings, keychain_left: u32) -> String {
    if keychain_left == 0 {
        return s.wipe_failed_text.to_owned();
    }
    format!(
        "{} {}",
        (s.wipe_keychain_left)(keychain_left),
        s.wipe_failed_text
    )
}

/// The wipe's dialog over the whole window, while one is open. Rendered
/// by the root, outside the content it makes `inert`, so it stays while
/// the panes change.
#[component]
pub fn WipeDialog() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let quit = env.platform.quit.clone();
    match (state.wipe)() {
        WipeStep::Idle => rsx! {},
        step @ (WipeStep::Asking | WipeStep::Running) => rsx! {
            ConfirmDialog {
                title: s.wipe_title,
                text: s.wipe_text,
                warning: s.wipe_warning,
                confirm: s.wipe_confirm,
                danger: true,
                busy: step == WipeStep::Running,
                onconfirm: move |()| confirm(&env.platform, state),
                oncancel: move |()| cancel(state),
            }
        },
        WipeStep::KeychainLeft(left) => rsx! {
            InfoDialog {
                title: s.wipe_done_title,
                text: (s.wipe_keychain_left)(left),
                close: s.quit,
                onclose: move |()| quit(),
            }
        },
        WipeStep::Failed(left) => rsx! {
            InfoDialog {
                title: s.wipe_failed_title,
                text: failed_text(s, left),
                close: s.quit,
                onclose: move |()| quit(),
            }
        },
    }
}
