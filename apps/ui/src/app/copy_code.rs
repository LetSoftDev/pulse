//! Copying the sign-in code of a message.

use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::MessageId;

use super::env::CopyText;
use super::state::AppState;
use crate::i18n::Strings;

/// How long the button says *Copied*.
const COPIED_FOR: Duration = Duration::from_secs(2);

/// The message whose code was copied last.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Copied {
    /// `None` once the button has said so.
    pub message: Option<MessageId>,
    /// Which copy it was: each has its own moment.
    count: u32,
}

/// Puts the code of a message on the clipboard; then `copied` has the
/// message for a moment.
pub fn copy_code(
    copy: &CopyText,
    state: AppState,
    (message, code): (MessageId, String),
    mut copied: Signal<Copied>,
    s: &'static Strings,
) {
    let copying = copy(code);
    let mut notice = state.notice;
    spawn(async move {
        if copying.await.is_err() {
            notice.set(Some(s.copy_failed.to_owned()));
            return;
        }
        // A failure before is made good.
        if notice.peek().as_deref() == Some(s.copy_failed) {
            notice.set(None);
        }
        let now = Copied {
            message: Some(message),
            count: copied.peek().count.wrapping_add(1),
        };
        copied.set(now);
        tokio::time::sleep(COPIED_FOR).await;
        // Another one may have been copied meanwhile.
        if *copied.peek() == now {
            copied.write().message = None;
        }
    });
}
