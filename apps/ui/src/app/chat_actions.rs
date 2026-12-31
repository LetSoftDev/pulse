//! The chat menu's actions and *Delete from server* (plan U39, U40). The
//! lists refresh from the core's events; an error goes to the notice line
//! of the open chat, or above the list if its chat is not the open one.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::ConversationDeletion;
use pulse_core::views::ChatListItem;
use pulse_core::{ConversationId, CoreError, CoreResult, EmailAddress, MessageId};

use super::chat_search;
use super::env::AppEnv;
use super::original;
use super::state::{AppState, Pane};
use super::{blocked, join, remind, unsubscribe};
use crate::components::{Banner, BannerTone, ConfirmDialog, TextButton};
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

/// The question before deleting on the server. No `Debug`: it holds a
/// chat's title and addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct DeleteQuestion {
    /// What is deleted.
    pub target: DeleteTarget,
    /// The chat's title, when the question must say which chat it means.
    pub title: Option<String>,
    /// Every address of the person the chat is with, if they have several.
    pub addresses: Vec<EmailAddress>,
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
        ChatAction::Pin => pulse.set_pinned(conversation, true).await,
        ChatAction::Unpin => pulse.set_pinned(conversation, false).await,
        ChatAction::Mute => pulse.set_muted(conversation, true).await,
        ChatAction::Unmute => pulse.set_muted(conversation, false).await,
        ChatAction::Archive => pulse.archive(conversation).await,
        // Out of the archive, or listed by its mail again: a reminder is over.
        ChatAction::Unarchive | ChatAction::ClearReminder => pulse.unarchive(conversation).await,
        ChatAction::Remind | ChatAction::RemindAgain => {
            remind::ask(pulse, conversation, state, s).await
        }
        ChatAction::MoveTo(category) => pulse.classify(conversation, Some(category)).await,
        ChatAction::SortAutomatically => pulse.classify(conversation, None).await,
        ChatAction::Unsubscribe => {
            unsubscribe::ask(pulse, conversation, state, s).await;
            Ok(())
        }
        ChatAction::Block | ChatAction::Unblock => {
            let chat = pulse.chat(conversation).await;
            chat.map(|chat| match chat.peer {
                Some(peer) if action == ChatAction::Block => {
                    let asked = blocked::Blocking {
                        chat: conversation,
                        sender: peer,
                        joined: chat.joined,
                        in_thread: false,
                    };
                    blocked::ask(state, asked);
                }
                Some(peer) => blocked::unblock(pulse, state, conversation, peer, s),
                // A thread's menu offers neither.
                None => {}
            })
        }
        ChatAction::Join => join::ask_in_chat(pulse, conversation, state, s).await,
        ChatAction::Delete => {
            let chat = pulse.chat(conversation).await;
            // The question does not name the chat, so it must be the open one.
            let is_open = state.open_conversation() == Some(conversation);
            chat.map(|chat| {
                if is_open {
                    ask_delete_chat(state, &chat, None);
                }
            })
        }
    };
    if let Err(error) = outcome {
        report(
            state,
            conversation,
            error_text(s, &error).headline.to_owned(),
        );
    }
}

/// Says that an action on `chat` failed where the user looks: the notice
/// line of the open chat, or above the list for another one.
pub(super) fn report(state: AppState, chat: ConversationId, text: String) {
    let mut line = if state.open_conversation() == Some(chat) {
        state.notice
    } else {
        state.list_notice
    };
    line.set(Some(text));
}

/// *Delete from server…*: asks first.
pub fn ask_delete(state: AppState, target: DeleteTarget) {
    ask(state, target, None, Vec::new());
}

/// *Delete chat from server…*. In the list the question says which chat, by
/// its `title` if it has one.
pub fn ask_delete_chat(state: AppState, chat: &ChatListItem, title: Option<String>) {
    let addresses = chat.peer.iter().chain(&chat.joined).cloned().collect();
    let target = DeleteTarget::Chat(chat.conversation_id);
    ask(state, target, title, addresses);
}

fn ask(state: AppState, target: DeleteTarget, title: Option<String>, addresses: Vec<EmailAddress>) {
    let mut question = state.delete_question;
    question.set(Some(DeleteQuestion {
        target,
        title,
        addresses,
        busy: false,
    }));
}

/// *Cancel* in the question.
pub fn cancel_delete(state: AppState) {
    let mut question = state.delete_question;
    let waiting = question.peek().as_ref().is_some_and(|asked| !asked.busy);
    if waiting {
        question.set(None);
    }
}

/// *Delete* in the question: the message or the chat goes to the server's
/// Trash and leaves Pulse. Not tied to the pane, so leaving it cannot cut
/// the deletion short; the question stays (busy) until it ends.
pub fn confirm_delete(env: &AppEnv, state: AppState, s: &'static Strings) {
    let mut question = state.delete_question;
    let Some(asked) = question.peek().clone() else {
        return;
    };
    if asked.busy {
        return;
    }
    let target = asked.target;
    question.set(Some(DeleteQuestion {
        busy: true,
        ..asked
    }));
    let env = env.clone();
    spawn_forever(async move {
        let failure = match target {
            DeleteTarget::Message(message) => delete_message(&env, message, s).await,
            DeleteTarget::Chat(chat) => delete_chat(&env, chat, state, s).await,
        };
        question.set(None);
        match (failure, target) {
            (None, _) => {}
            (Some(text), DeleteTarget::Chat(chat)) => report(state, chat, text),
            (Some(text), DeleteTarget::Message(_)) => {
                let mut notice = state.notice;
                notice.set(Some(text));
            }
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

/// Above the chat list: why an action on a chat that is not open failed.
#[component]
pub fn ListNoticeBanner() -> Element {
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut notice = state.list_notice;
    let Some(text) = notice() else {
        return rsx! {};
    };
    rsx! {
        Banner { text, tone: BannerTone::Danger,
            TextButton { label: s.dismiss, onclick: move |()| notice.set(None) }
        }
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
        DeleteTarget::Message(_) => (
            s.delete_message_title.to_owned(),
            s.delete_message_text,
            None,
        ),
        DeleteTarget::Chat(_) => (
            asked.title.map_or_else(
                || s.delete_chat_title.to_owned(),
                |t| (s.delete_chat_named)(&t),
            ),
            s.delete_chat_text,
            Some(s.delete_chat_warning.to_owned()),
        ),
    };
    rsx! {
        ConfirmDialog {
            title,
            text,
            detail: blocked::every_address(&asked.addresses, s),
            warning,
            confirm: s.delete,
            danger: true,
            busy: asked.busy,
            onconfirm: move |()| confirm_delete(&env, state, s),
            oncancel: move |()| cancel_delete(state),
        }
    }
}
