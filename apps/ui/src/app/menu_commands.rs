//! What the menu bar's commands and their keys do.

use dioxus::prelude::*;
use tokio::sync::broadcast::error::RecvError;

use super::env::{AppEnv, MenuCommand};
use super::state::{AppState, Pane};
use super::{chat_search, new_chat, original, row_menu};

/// Runs the commands for as long as the chat list is there.
pub(super) fn use_menu_commands(env: &AppEnv, state: AppState) {
    use_hook(|| {
        let mut commands = env.platform.menu_commands.subscribe();
        spawn(async move {
            loop {
                match commands.recv().await {
                    Ok(command) => run(state, command),
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
            }
        });
    });
}

fn run(state: AppState, command: MenuCommand) {
    if asks_something(state) {
        return;
    }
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
    }
}

/// Whether a dialog waits for an answer: nothing behind it may change.
pub(super) fn asks_something(state: AppState) -> bool {
    state.wipe.peek().is_open()
        || state.delete_question.peek().is_some()
        || state.removal_question.peek().is_some()
        || state.making_key.peek().is_some()
        || state.checking_key.peek().is_some()
        || state.unlocking.peek().is_some()
        || state.reminding.peek().is_some()
        || state.sending_later.peek().is_some()
        || state.unsubscribing.peek().is_some()
}
