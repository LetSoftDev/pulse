//! Removing an account from Settings (plan U35, I15): ask first, with
//! the *Uncertain* warning, then remove in a task that outlives the pane
//! while the row shows the core's progress.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::AccountId;
use pulse_core::facade::Pulse;

use super::state::AppState;
use crate::i18n::{Strings, error_text};
use crate::view::refresh::Refresh;
use crate::view::removal::{Removal, RemovalQuestion, removal_failure};

/// Reads what of the account's outgoing mail would be lost, then opens
/// the question (or says why it cannot). `has_key`: the account has an
/// encryption key, which would be lost too.
pub fn ask(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    account: AccountId,
    (address, has_key): (String, bool),
    s: &'static Strings,
) {
    let (mut question, mut notice) = (state.removal_question, state.notice);
    spawn(async move {
        match pulse.unfinished_sends(account).await {
            Ok(unfinished) => question.set(Some(RemovalQuestion {
                account,
                address,
                unfinished,
                has_key,
            })),
            Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
        }
    });
}

/// Removes the account the open question names. Its progress row is in
/// place before the removal starts, so no `AccountDeletion` event is
/// missed; it goes when the removal ends, whatever the outcome.
pub fn confirm(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    let (mut question, mut removals) = (state.removal_question, state.removals);
    let Some(asked) = question.take() else {
        return;
    };
    let account = asked.account;
    removals.write().push(Removal::new(account, asked.address));
    // Not tied to the pane: the user may leave Settings meanwhile.
    spawn_forever(async move {
        let failure = tokio::spawn(remove(pulse, account, s)).await;
        removals
            .write()
            .retain(|removal| removal.account != account);
        let failure = failure.unwrap_or_else(|_| Some(s.error_storage.to_owned()));
        if let Some(text) = failure {
            let mut notice = state.notice;
            notice.set(Some(text));
        }
        state.refresh(Refresh::ALL);
    });
}

/// Runs the removal; on failure, what the notice line says.
async fn remove(pulse: Arc<dyn Pulse>, account: AccountId, s: &'static Strings) -> Option<String> {
    let error = pulse.remove_account(account).await.err()?;
    let hidden = pulse
        .accounts()
        .await
        .is_ok_and(|accounts| accounts.iter().all(|view| view.account.id != account));
    Some(removal_failure(&error, hidden, s))
}
