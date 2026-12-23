//! The chat menu's actions and *Delete from server* (plan U39, U40). The
//! lists refresh from the core's events; errors go to the notice line.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::ConversationDeletion;
use pulse_core::{ConversationId, CoreError, CoreResult, MessageId};

use super::chat_search;
use super::env::AppEnv;
use super::original;
use super::state::{AppState, Pane};
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::chat_menu::ChatAction;
use crate::view::composer::Composer;

/// What *Delete from server* deletes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteTarget {
    /// One message.
    Message(MessageId),
    /// A whole chat.
    Chat(ConversationId),
}

/// The question before deleting on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteQuestion {
    /// What is deleted.
    pub target: DeleteTarget,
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
    // Not tied to the pane: *Mark as unread* closes it, and leaving it must
    // not cut an action short.
    EventHandler::new(move |action| {
        spawn_forever(run(pulse.clone(), conversation, action, state, s));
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
        ChatAction::MarkRead => pulse.mark_read(conversation).await,
        ChatAction::MarkUnread => {
            let marked = pulse.mark_unread(conversation).await;
            if marked.is_ok() {
                leave_chat(state, conversation);
            }
            marked
        }
        ChatAction::Archive => pulse.archive(conversation).await,
        ChatAction::Unarchive => pulse.unarchive(conversation).await,
        ChatAction::MoveTo(category) => pulse.classify(conversation, Some(category)).await,
        ChatAction::SortAutomatically => pulse.classify(conversation, None).await,
        ChatAction::Delete => {
            ask_delete(state, DeleteTarget::Chat(conversation));
            Ok(())
        }
    };
    if let Err(error) = outcome {
        let mut notice = state.notice;
        notice.set(Some(error_text(s, &error).headline.to_owned()));
    }
}

/// *Delete from server…*: asks first.
pub fn ask_delete(state: AppState, target: DeleteTarget) {
    let mut question = state.delete_question;
    question.set(Some(DeleteQuestion {
        target,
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

/// *Delete* in the question: the message or the chat goes to the server's
/// Trash and leaves Pulse. Not tied to the pane, so leaving it cannot cut
/// the deletion short; the question stays (busy) until it ends.
pub fn confirm_delete(env: &AppEnv, state: AppState, s: &'static Strings) {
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
    let env = env.clone();
    spawn_forever(async move {
        let failure = match asked.target {
            DeleteTarget::Message(message) => delete_message(&env, message, s).await,
            DeleteTarget::Chat(chat) => delete_chat(&env, chat, state, s).await,
        };
        question.set(None);
        if let Some(text) = failure {
            let mut notice = state.notice;
            notice.set(Some(text));
        }
    });
}

/// Deletes the message; on failure, what the notice line says.
async fn delete_message(env: &AppEnv, message: MessageId, s: &Strings) -> Option<String> {
    let error = env.pulse.delete_on_provider(vec![message]).await.err()?;
    Some(error_text(s, &error).headline.to_owned())
}

/// Deletes the chat and closes it, unless new mail kept it; on failure,
/// what the notice line says.
async fn delete_chat(
    env: &AppEnv,
    chat: ConversationId,
    state: AppState,
    s: &Strings,
) -> Option<String> {
    match env.pulse.delete_conversation_on_provider(chat).await {
        Ok(ConversationDeletion::Deleted) => {
            env.drafts.forget(chat);
            close_chat(state, chat);
            None
        }
        Ok(ConversationDeletion::KeptNewMail) => None,
        Err(CoreError::Validation(_)) => Some(s.delete_chat_refused.to_owned()),
        Err(error) => {
            let reason = error_text(s, &error).headline;
            Some(format!("{} {reason}", s.delete_chat_failed))
        }
    }
}

/// Closes the pane of the deleted `chat` if it is still open, and empties
/// the composer, so leaving the pane does not save its draft again.
fn close_chat(state: AppState, chat: ConversationId) {
    let mut composer = state.composer;
    if composer.peek().is_for(chat) {
        composer.set(Composer::default());
    }
    leave_chat(state, chat);
}

/// Closes the pane of `chat` if it is open.
fn leave_chat(state: AppState, chat: ConversationId) {
    let (mut pane, mut notice) = (state.pane, state.notice);
    if state.open_conversation() == Some(chat) {
        notice.set(None);
        chat_search::close(state);
        original::close(state);
        pane.set(Pane::Empty);
    }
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
    let (title, text, warning) = match asked.target {
        DeleteTarget::Message(_) => (s.delete_message_title, s.delete_message_text, None),
        DeleteTarget::Chat(_) => (
            s.delete_chat_title,
            s.delete_chat_text,
            Some(s.delete_chat_warning.to_owned()),
        ),
    };
    rsx! {
        ConfirmDialog {
            title,
            text,
            warning,
            confirm: s.delete,
            danger: true,
            busy: asked.busy,
            onconfirm: move |()| confirm_delete(&env, state, s),
            oncancel: move |()| cancel_delete(state),
        }
    }
}
