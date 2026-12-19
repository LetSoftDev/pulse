//! Deleting all local data (plan U34): the question, the wait while the
//! client deletes everything, what was left, then quitting.

use dioxus::prelude::*;

use super::env::{AppEnv, Platform};
use super::state::AppState;
use crate::components::{ConfirmDialog, InfoDialog};
use crate::context::use_strings;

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
    /// Not everything could be deleted; the user reads that, then quits.
    Failed,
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
    spawn(async move {
        match wiping.await {
            Ok(outcome) if outcome.keychain_left == 0 => quit(),
            Ok(outcome) => step.set(WipeStep::KeychainLeft(outcome.keychain_left)),
            Err(_) => step.set(WipeStep::Failed),
        }
    });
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
        WipeStep::Failed => rsx! {
            InfoDialog {
                title: s.wipe_failed_title,
                text: s.wipe_failed_text,
                close: s.quit,
                onclose: move |()| quit(),
            }
        },
    }
}
