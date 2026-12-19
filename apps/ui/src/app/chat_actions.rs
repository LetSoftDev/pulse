//! The chat menu's actions and *Delete from server* (plan U39, U40). The
//! lists refresh from the core's events; errors go to the notice line.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::{ConversationId, CoreResult, MessageId};

use super::env::AppEnv;
use super::state::AppState;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::chat_menu::ChatAction;

/// The question before deleting a message on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteQuestion {
    /// The message.
    pub message: MessageId,
    /// The deletion runs (the dialog waits).
    pub busy: bool,
}

/// The chat menu's handler for `conversation`.
pub fn chat_handler(
    env: &AppEnv,
    state: AppState,
    conversation: ConversationId,
    s: &'static Strings,
) -> EventHandler<ChatAction> {
    let pulse = env.pulse.clone();
    EventHandler::new(move |action| {
        spawn(run(pulse.clone(), conversation, action, state, s));
    })
}

/// Runs a chat menu action.
pub async fn run(
    pulse: Arc<dyn Pulse>,
    conversation: ConversationId,
    action: ChatAction,
    state: AppState,
    s: &'static Strings,
) {
    let outcome: CoreResult<()> = match action {
        ChatAction::Archive => pulse.archive(conversation).await,
        ChatAction::Unarchive => pulse.unarchive(conversation).await,
        ChatAction::MoveTo(category) => pulse.classify(conversation, Some(category)).await,
        ChatAction::SortAutomatically => pulse.classify(conversation, None).await,
    };
    if let Err(error) = outcome {
        let mut notice = state.notice;
        notice.set(Some(error_text(s, &error).headline.to_owned()));
    }
}

/// *Delete from server…*: asks first.
pub fn ask_delete(state: AppState, message: MessageId) {
    let mut question = state.delete_question;
    question.set(Some(DeleteQuestion {
        message,
        busy: false,
    }));
}

/// *Cancel* in the question.
pub fn cancel_delete(state: AppState) {
    let mut question = state.delete_question;
    if question.peek().is_some_and(|asked| !asked.busy) {
        question.set(None);
    }
}

/// *Delete* in the question: the message goes to the server's Trash and
/// leaves Pulse. Not tied to the pane, so leaving it cannot cut the
/// deletion short; the question stays (busy) until it ends.
pub fn confirm_delete(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    let mut question = state.delete_question;
    let Some(asked) = *question.peek() else {
        return;
    };
    if asked.busy {
        return;
    }
    question.set(Some(DeleteQuestion {
        busy: true,
        ..asked
    }));
    spawn_forever(async move {
        let outcome = pulse.delete_on_provider(vec![asked.message]).await;
        question.set(None);
        if let Err(error) = outcome {
            let mut notice = state.notice;
            notice.set(Some(error_text(s, &error).headline.to_owned()));
        }
    });
}

/// The question, while one is open.
#[component]
pub fn DeleteQuestionDialog() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let Some(asked) = (state.delete_question)() else {
        return rsx! {};
    };
    rsx! {
        ConfirmDialog {
            title: s.delete_message_title,
            text: s.delete_message_text,
            confirm: s.delete,
            danger: true,
            busy: asked.busy,
            onconfirm: move |()| confirm_delete(env.pulse.clone(), state, s),
            oncancel: move |()| cancel_delete(state),
        }
    }
}
