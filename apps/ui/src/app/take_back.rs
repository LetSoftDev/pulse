//! *Edit* and *Cancel sending*: a message that did not go out returns to
//! the composer.
//!
//! The core merges the message into the stored draft, so nothing may save
//! the composer over that draft meanwhile: the composer is read-only and
//! the draft lock held until it is loaded again. The work itself runs as a
//! tokio task and ends properly even if the user leaves the conversation.

use dioxus::prelude::*;
use pulse_core::{CoreError, EncryptionError, OutboxJobId};

use super::composer::Owner;
use super::env::AppEnv;
use super::state::AppState;
use crate::i18n::{Strings, error_text};

/// Takes the message of `job` back into the composer of `owner`'s
/// conversation, after what is already typed there.
pub async fn take_back(
    env: AppEnv,
    (conversation, account): Owner,
    job: OutboxJobId,
    state: AppState,
    s: &'static Strings,
) {
    let (mut composer, mut reload, mut notice) = (state.composer, state.draft, state.notice);
    let guard = env.drafts.lock().lock_owned().await;
    let typed = {
        let mut current = composer.write();
        let may_save = current.may_save(conversation) && !env.drafts.is_behind(conversation);
        let typed = may_save.then(|| {
            let draft = current.to_draft(conversation, account, env.clock.now());
            (current.generation, draft)
        });
        current.sending |= typed.is_some();
        typed
    };
    let saved_at = typed.as_ref().map(|(_, draft)| draft.updated_at);
    let (pulse, drafts) = (env.pulse.clone(), env.drafts.clone());
    let work = tokio::spawn(async move {
        if let Some((generation, draft)) = typed {
            if let Err(error) = pulse.save_draft(draft).await {
                return (guard, None, Err(error));
            }
            drafts.saved(conversation, generation);
        }
        let result = pulse.cancel_outbox(job).await;
        (guard, saved_at, result)
    });
    // The lock is held until this function ends.
    let (_guard, saved_at, result) = match work.await {
        Ok((guard, saved_at, result)) => (Some(guard), saved_at, result),
        Err(_) => (None, None, Err(CoreError::Storage("interrupted".into()))),
    };
    let Err(error) = result else {
        // Loading the draft anew makes the composer editable again.
        reload += 1;
        return;
    };
    notice.set(Some(match error {
        CoreError::Validation(_) if EncryptionError::of(&error).is_none() => {
            s.too_late_to_cancel.to_owned()
        }
        error => error_text(s, &error).headline.to_owned(),
    }));
    let mut current = composer.write();
    if current.is_for(conversation) {
        current.sending = false;
        if let Some(at) = saved_at {
            current.saved(at);
        }
    }
}
