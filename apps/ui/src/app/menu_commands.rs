//! What the menu bar's commands and their keys do.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use tokio::sync::broadcast::error::RecvError;

use super::env::{AppEnv, MenuCommand};
use super::neighbours::Neighbours;
use super::state::{AppState, Pane};
use super::{chat_actions, chat_search, chats, new_chat, original, print, row_menu};
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::Tab;
use crate::view::chat_menu::ChatAction;

/// Runs the commands for as long as the chat list is there; `neighbours` is
/// the way through it.
pub(super) fn use_menu_commands(env: &AppEnv, state: AppState, neighbours: Neighbours) {
    // The language may change while a command is awaited.
    let s = use_strings();
    let mut strings = use_hook(|| CopyValue::new(s));
    strings.set(s);
    use_hook(|| {
        let menu = Commands {
            pulse: env.pulse.clone(),
            state,
            neighbours,
            acting: Rc::default(),
        };
        let mut commands = env.platform.menu_commands.subscribe();
        spawn(async move {
            loop {
                match commands.recv().await {
                    Ok(command) => menu.run(command, *strings.peek()),
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
            }
        });
    });
}

struct Commands {
    pulse: Arc<dyn Pulse>,
    state: AppState,
    neighbours: Neighbours,
    /// Whether an action on a chat is under way.
    acting: Rc<Cell<bool>>,
}

impl Commands {
    fn run(&self, command: MenuCommand, s: &'static Strings) {
        let state = self.state;
        if asks_something(state) {
            return;
        }
        let menu_open = state.row_menu.peek().is_some();
        row_menu::close(state);
        let in_chat = matches!(*state.pane.peek(), Pane::Conversation(_));
        match command {
            MenuCommand::NewChat => new_chat::open(state, String::new()),
            MenuCommand::Search if in_chat => {
                // The field is on the chat, which an original covers.
                original::close(state);
                chat_search::open(state);
            }
            MenuCommand::Search | MenuCommand::SearchAll => {
                let mut focus = state.search_focus;
                focus += 1;
            }
            // It would throw away what is typed there, from inside its fields.
            MenuCommand::OpenNeighbour(_) | MenuCommand::Settings if fills_in_a_form(state) => {}
            MenuCommand::OpenNeighbour(step) => self.neighbours.open(state, step),
            MenuCommand::Reply if in_chat => {
                // What is written there answers the newest message.
                original::close(state);
                let mut focus = state.composer_focus;
                focus += 1;
            }
            MenuCommand::InsertTemplate if in_chat => {
                original::close(state);
                let mut insert = state.insert_template;
                insert += 1;
            }
            MenuCommand::Print if in_chat => print::print_shown(state, s),
            MenuCommand::Reply | MenuCommand::InsertTemplate | MenuCommand::Print => {}
            // The menu may be that of another chat.
            MenuCommand::Archive | MenuCommand::MarkRead if menu_open => {}
            MenuCommand::Archive => {
                self.act_on_open_chat([ChatAction::Archive, ChatAction::Unarchive], s);
            }
            MenuCommand::MarkRead => {
                self.act_on_open_chat([ChatAction::MarkRead, ChatAction::MarkUnread], s);
            }
            MenuCommand::Settings => chats::switch_tab(state, Tab::Settings),
        }
    }

    /// Does the one of `either` that the menu of the open chat offers now.
    /// Only one at a time: which one it offers depends on the last.
    fn act_on_open_chat(&self, either: [ChatAction; 2], s: &'static Strings) {
        let state = self.state;
        let Some(chat) = state.open_conversation() else {
            return;
        };
        if self.acting.replace(true) {
            return;
        }
        let (pulse, acting) = (self.pulse.clone(), self.acting.clone());
        // Not tied to the list: it finishes even if that goes away.
        spawn_forever(async move {
            let offered = row_menu::load(pulse.clone(), chat).await;
            let actions = offered.map(|(_, actions)| actions).unwrap_or_default();
            if let Some(action) = actions.into_iter().find(|action| either.contains(action)) {
                chat_actions::run(pulse, chat, action, state, s).await;
            }
            acting.set(false);
        });
    }
}

fn fills_in_a_form(state: AppState) -> bool {
    matches!(
        *state.pane.peek(),
        Pane::NewChat(_) | Pane::Forward(_) | Pane::AddAccount | Pane::EditAccount(_)
    )
}

/// Whether a dialog waits for an answer, or Pulse is locked: nothing behind it
/// may change.
pub(super) fn asks_something(state: AppState) -> bool {
    state.app_lock.peek().locked
        || state.wipe.peek().is_open()
        || state.delete_question.peek().is_some()
        || state.removal_question.peek().is_some()
        || *state.picking_accent.peek()
        || state.picking_template.peek().is_some()
        || state.editing_template.peek().is_some()
        || state.picking_emoji.peek().is_some()
        || state.making_key.peek().is_some()
        || state.checking_key.peek().is_some()
        || state.unlocking.peek().is_some()
        || state.blocking.peek().is_some()
        || state.joining.peek().is_some()
        || state.reminding.peek().is_some()
        || state.sending_later.peek().is_some()
        || state.unsubscribing.peek().is_some()
}
