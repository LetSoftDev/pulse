//! The composer's unsaved draft, kept where the client can reach it, so
//! quitting within the autosave pause loses nothing (plan U45).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pulse_core::facade::Pulse;
use pulse_core::model::Draft;
use pulse_core::{ConversationId, CoreResult};

/// An edit not saved yet: the composer's generation and its draft.
type Pending = Option<(u64, Draft)>;

/// The composer's unsaved draft and the lock every draft save and send
/// takes, shared with the client so it can save the draft when
/// Pulse quits.
#[derive(Clone, Default)]
pub struct DraftKeeper {
    /// Held while a draft is saved or sent, so a save never lands between
    /// a send reading the draft's revision and the core deleting that
    /// draft.
    lock: Arc<tokio::sync::Mutex<()>>,
    /// The last edit not known to be saved.
    pending: Arc<Mutex<Pending>>,
}

impl DraftKeeper {
    /// The lock every draft save and send takes.
    #[must_use]
    pub fn lock(&self) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(&self.lock)
    }

    /// Records the composer's draft after the edit that made it
    /// `generation`.
    pub fn remember(&self, generation: u64, draft: Draft) {
        *self.pending() = Some((generation, draft));
    }

    /// The draft of the last edit not saved yet, if any.
    #[must_use]
    pub fn pending_draft(&self) -> Option<Draft> {
        self.pending().as_ref().map(|(_, draft)| draft.clone())
    }

    /// Records that `conversation`'s draft was saved as of `generation`:
    /// the pending draft is dropped if it is that one (a later edit
    /// stays pending).
    pub fn saved(&self, conversation: ConversationId, generation: u64) {
        let mut pending = self.pending();
        let same = pending.as_ref().is_some_and(|(pending, draft)| {
            *pending == generation && draft.conversation_id == conversation
        });
        if same {
            *pending = None;
        }
    }

    /// Drops `conversation`'s pending draft: it is being sent, or the
    /// composer is reloaded from the core.
    pub fn forget(&self, conversation: ConversationId) {
        let mut pending = self.pending();
        if pending
            .as_ref()
            .is_some_and(|(_, draft)| draft.conversation_id == conversation)
        {
            *pending = None;
        }
    }

    /// Saves the pending draft, under the lock; nothing when there is
    /// none.
    ///
    /// # Errors
    ///
    /// The core's error when the draft cannot be saved; it then stays
    /// pending.
    pub async fn flush(&self, pulse: &dyn Pulse) -> CoreResult<()> {
        let _saving = self.lock.lock().await;
        let Some((generation, draft)) = self.pending().clone() else {
            return Ok(());
        };
        let conversation = draft.conversation_id;
        pulse.save_draft(draft).await?;
        self.saved(conversation, generation);
        Ok(())
    }

    /// The pending slot. A panic while it was held cannot leave it half
    /// written (it is only ever replaced whole), so poisoning is ignored.
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::AccountId;
    use pulse_core::Timestamp;
    use pulse_core::testing::FakeCore;

    use super::*;

    fn draft(conversation: ConversationId, account: AccountId, text: &str) -> Draft {
        Draft {
            conversation_id: conversation,
            account_id: account,
            body_text: text.into(),
            reply_to: None,
            bcc: Vec::new(),
            attachments: Vec::new(),
            updated_at: Timestamp::from_millis(5_000),
            from: None,
            unsigned: false,
        }
    }

    fn texts(drafts: &DraftKeeper) -> Option<String> {
        drafts.pending_draft().map(|draft| draft.body_text)
    }

    #[test]
    fn only_the_saved_generation_of_that_conversation_is_dropped() {
        let (id, other, account) = (
            ConversationId::new(),
            ConversationId::new(),
            AccountId::new(),
        );
        let drafts = DraftKeeper::default();
        drafts.remember(3, draft(id, account, "three"));
        drafts.saved(id, 2);
        drafts.saved(other, 3);
        assert_eq!(texts(&drafts).as_deref(), Some("three"));
        drafts.saved(id, 3);
        assert_eq!(texts(&drafts), None);
    }

    #[test]
    fn forgetting_another_conversation_keeps_the_pending_draft() {
        let (id, other, account) = (
            ConversationId::new(),
            ConversationId::new(),
            AccountId::new(),
        );
        let drafts = DraftKeeper::default();
        drafts.remember(1, draft(id, account, "kept"));
        drafts.forget(other);
        assert_eq!(texts(&drafts).as_deref(), Some("kept"));
        drafts.forget(id);
        assert_eq!(texts(&drafts), None);
    }

    #[tokio::test]
    async fn a_flush_saves_the_pending_draft_once() {
        let fake = FakeCore::new().await;
        let id = fake
            .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
            .await;
        let account = fake.core.chat(id).await.map(|chat| chat.account_id);
        let account = account.unwrap_or_else(|error| panic!("{error:?}"));
        let drafts = DraftKeeper::default();
        assert!(drafts.flush(&*fake.core).await.is_ok(), "nothing to save");
        drafts.remember(1, draft(id, account, "Before closing"));
        assert!(drafts.flush(&*fake.core).await.is_ok());
        let stored = fake.core.draft(id).await.ok().flatten();
        assert_eq!(
            stored.map(|draft| draft.body_text).as_deref(),
            Some("Before closing")
        );
        assert_eq!(texts(&drafts), None);
    }
}
