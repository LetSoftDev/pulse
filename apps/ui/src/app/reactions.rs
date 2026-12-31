//! Putting an emoji on a message, and taking it off before it goes.
//!
//! A reaction never touches the composer, so unlike a message it is simply
//! cancelled ([`take_back`](super::take_back) is for those).

use std::sync::Arc;

use pulse_core::facade::Pulse;
use pulse_core::{CoreError, EncryptionError, MessageId, OutboxJobId};

use dioxus::prelude::*;

use super::lock;
use super::state::AppState;
use crate::i18n::{Strings, error_text};

/// Puts `emoji` on `message`; the core's events show it.
pub async fn react(
    pulse: Arc<dyn Pulse>,
    (message, emoji): (MessageId, String),
    state: AppState,
    s: &'static Strings,
) {
    if let Err(error) = pulse.react(message, emoji).await {
        lock::read_again_after(state, &error);
        say(state, error_text(s, &error).headline);
    }
}

/// *Undo* and *Remove*: the reaction of `job` does not go out.
pub async fn cancel(pulse: Arc<dyn Pulse>, job: OutboxJobId, state: AppState, s: &'static Strings) {
    if let Err(error) = pulse.cancel_outbox(job).await {
        say(
            state,
            match error {
                CoreError::Validation(_) if EncryptionError::of(&error).is_none() => {
                    s.too_late_to_cancel
                }
                error => error_text(s, &error).headline,
            },
        );
    }
}

fn say(state: AppState, text: &str) {
    let mut notice = state.notice;
    notice.set(Some(text.to_owned()));
}
