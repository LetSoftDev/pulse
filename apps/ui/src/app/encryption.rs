//! End-to-end encryption over the facade (ADR 0025): the user's own key, made
//! or replaced after a question, and *Decrypt* on a message.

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

/// The question before a key is made. No `Debug`: it holds the address.
#[derive(Clone, PartialEq, Eq)]
pub struct MakingKey {
    /// The account.
    pub account: AccountId,
    /// Its address, for the text.
    pub address: String,
    /// Whether it takes the place of another key; else it switches
    /// encryption on.
    pub replaces: bool,
    /// Whether the key is being made: the dialog waits.
    pub busy: bool,
}

/// *Turn on…*, or *Replace key…* if it `replaces` one: opens the question.
pub fn ask(state: AppState, account: AccountId, address: String, replaces: bool) {
    let mut making = state.making_key;
    making.set(Some(MakingKey {
        account,
        address,
        replaces,
        busy: false,
    }));
}

/// Closes the question; a key being made is still made.
pub fn cancel(state: AppState) {
    let mut making = state.making_key;
    making.set(None);
}

/// The yes: makes the key. The settings then show it; a failure is said on
/// the notice line.
pub fn make(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    let (mut making, mut notice) = (state.making_key, state.notice);
    let (account, replaces) = match &mut *making.write() {
        Some(asked) if !asked.busy => {
            asked.busy = true;
            (asked.account, asked.replaces)
        }
        _ => return,
    };
    notice.set(None);
    // Not tied to the pane: a clicked notification may close it.
    spawn_forever(async move {
        let result = if replaces {
            pulse.replace_key(account).await
        } else {
            pulse.enable_encryption(account).await
        };
        // Opening a chat may have closed the question, or another account's
        // may be open by now.
        let asked = making.peek().as_ref().map(|asked| asked.account);
        if asked == Some(account) {
            making.set(None);
        }
        if let Err(error) = result {
            notice.set(Some(error_text(s, &error).headline.to_owned()));
        }
    });
}

/// *Save public key…*: the file for others, into Downloads.
pub fn save_public_key(
    env: &AppEnv,
    state: AppState,
    (account, address): (AccountId, &str),
    s: &'static Strings,
) {
    let (pulse, save) = (env.pulse.clone(), env.platform.save_download.clone());
    let name = format!("{address} public key.asc");
    let mut notice = state.notice;
    notice.set(None);
    spawn_forever(async move {
        let said = match pulse.public_key_file(account).await {
            Ok(file) => match save(name, file).await {
                Ok(name) => (s.saved_to)(&name),
                Err(_) => s.error_save.to_owned(),
            },
            Err(error) => error_text(s, &error).headline.to_owned(),
        };
        notice.set(Some(said));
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
                EncryptionView::Read { .. } | EncryptionView::Clear { .. } => return,
                EncryptionView::Locked { reason, .. } => reason,
            },
            Err(error) => error_text(s, &error).headline,
        };
        if state.open_conversation() == Some(chat) {
            notice.set(Some(problem.to_owned()));
        }
    });
}

/// The question before a key is made, while it is open.
#[component]
pub fn MakingKeyDialog() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let Some(asked) = (state.making_key)() else {
        return rsx! {};
    };
    let (title, text, detail, confirm) = if asked.replaces {
        let text = (s.replace_key_text)(&asked.address);
        (
            s.replace_key_question,
            text,
            s.replace_key_detail,
            s.replace_key_confirm,
        )
    } else {
        let text = (s.encryption_question_text)(&asked.address);
        let detail = s.encryption_question_detail;
        (s.encryption_question, text, detail, s.encryption_turn_on)
    };
    rsx! {
        ConfirmDialog {
            title,
            text,
            detail: detail.to_owned(),
            confirm,
            busy: asked.busy,
            onconfirm: move |()| make(env.pulse.clone(), state, s),
            oncancel: move |()| cancel(state),
        }
    }
}
