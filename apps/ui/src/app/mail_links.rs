//! A `mailto:` link opens *New chat*, filled in (ADR 0033).

use dioxus::prelude::*;
use pulse_core::CoreResult;
use pulse_core::rules::MailtoLink;
use pulse_core::views::AccountView;

use super::env::AppEnv;
use super::menu_commands::asks_something;
use super::new_chat::NewChat;
use super::row_menu;
use super::state::{AppState, Pane};

/// Starts the task that takes links in for as long as the app lives. One that
/// started Pulse is waiting in the channel.
pub fn use_mail_links(env: &AppEnv, state: AppState) {
    let mut links = env.platform.mail_links.clone();
    use_hook(move || {
        spawn(async move {
            let (mut nth, mut waiting) = (0, state.mail_link);
            while links.changed().await.is_ok() {
                if let Some(link) = links.borrow_and_update().clone() {
                    nth += 1;
                    waiting.set(Some(opened_by(link, nth)));
                }
            }
        })
    });
}

fn opened_by(link: MailtoLink, nth: u64) -> NewChat {
    let address = link.address.map(|address| address.to_string());
    NewChat {
        address: address.unwrap_or_default(),
        whole_person: false,
        text: link.text,
        others_left_out: link.others_left_out,
        link: nth,
    }
}

/// Follows the link that waits as soon as there is an account to write from:
/// until then the user is adding one. Nothing is stored before they start the
/// chat: a stray click leaves nothing behind, and who the link writes to is
/// seen first. While Pulse is locked the link waits, too.
pub(super) fn use_waiting_link(state: AppState, accounts: Resource<CoreResult<Vec<AccountView>>>) {
    use_effect(move || {
        let ready = matches!(&*accounts.read(), Some(Ok(accounts)) if !accounts.is_empty());
        let mut waiting = state.mail_link;
        if !ready || state.app_lock.read().locked || waiting.read().is_none() {
            return;
        }
        // The window shows the dialog that waits for an answer instead.
        let link = waiting.take().filter(|_| !asks_something(state));
        if let Some(link) = link {
            row_menu::close(state);
            let (mut pane, mut notice) = (state.pane, state.notice);
            notice.set(None);
            pane.set(Pane::NewChat(link));
        }
    });
}
