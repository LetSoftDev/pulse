//! End-to-end encryption over the facade (ADR 0025): switching it on for an
//! account, after a question, and *Decrypt* on a message.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::{AccountId, ConversationId, MessageId};

use super::env::AppEnv;
use super::state::AppState;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::encryption::{EncryptionView, encryption_view};

/// The question before switching encryption on. No `Debug`: it holds the
/// address.
#[derive(Clone, PartialEq, Eq)]
pub struct Enabling {
    /// The account.
    pub account: AccountId,
    /// Its address, for the title.
    pub address: String,
    /// Whether the key is being made: the dialog waits.
    pub busy: bool,
}

/// *Turn on…*: opens the question.
pub fn ask(state: AppState, account: AccountId, address: String) {
    let mut enabling = state.enabling;
    enabling.set(Some(Enabling {
        account,
        address,
        busy: false,
    }));
}

/// Closes the question; a key being made is still made.
pub fn cancel(state: AppState) {
    let mut enabling = state.enabling;
    enabling.set(None);
}

/// *Turn on*: makes the key. The settings then show it; a failure is said
/// on the notice line.
pub fn enable(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    let (mut enabling, mut notice) = (state.enabling, state.notice);
    let account = match &mut *enabling.write() {
        Some(asked) if !asked.busy => {
            asked.busy = true;
            asked.account
        }
        _ => return,
    };
    notice.set(None);
    // Not tied to the pane: a clicked notification may close it.
    spawn_forever(async move {
        let result = pulse.enable_encryption(account).await;
        // Opening a chat may have closed the question, or another account's
        // may be open by now.
        let asked = enabling.peek().as_ref().map(|asked| asked.account);
        if asked == Some(account) {
            enabling.set(None);
        }
        if let Err(error) = result {
            notice.set(Some(error_text(s, &error).headline.to_owned()));
        }
    });
}

/// *Decrypt* on a message of `chat`: a message read shows by itself (the
/// core says the chat changed), one still locked says why.
pub fn decrypt(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    (chat, message): (ConversationId, MessageId),
    s: &'static Strings,
) {
    let (mut decrypting, mut notice) = (state.decrypting, state.notice);
    if !decrypting.write().insert(message) {
        return;
    }
    notice.set(None);
    // Not tied to the chat: it may take a download, and the user may look
    // at another one meanwhile.
    spawn_forever(async move {
        let result = pulse.decrypt_message(message).await;
        decrypting.write().remove(&message);
        let problem = match result {
            Ok(None) => return,
            Ok(Some(encryption)) => match encryption_view(encryption, false, s) {
                EncryptionView::Read { .. } => return,
                EncryptionView::Locked { reason, .. } => reason,
            },
            Err(error) => error_text(s, &error).headline,
        };
        if state.open_conversation() == Some(chat) {
            notice.set(Some(problem.to_owned()));
        }
    });
}

/// The question before switching encryption on, while it is open.
#[component]
pub fn EnablingDialog() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let Some(asked) = (state.enabling)() else {
        return rsx! {};
    };
    rsx! {
        ConfirmDialog {
            title: s.encryption_question,
            text: (s.encryption_question_text)(&asked.address),
            detail: s.encryption_question_detail.to_owned(),
            confirm: s.encryption_turn_on,
            busy: asked.busy,
            onconfirm: move |()| enable(env.pulse.clone(), state, s),
            oncancel: move |()| cancel(state),
        }
    }
}
