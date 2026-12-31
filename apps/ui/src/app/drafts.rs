//! The composer's unsaved draft, kept where the client can reach it, so
//! quitting within the autosave pause loses nothing (plan U45).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::Draft;
use pulse_core::{ConversationId, CoreResult, Timestamp};
use tokio::sync::watch;

use super::state::AppState;

/// How long [`DraftKeeper::append`] waits for the lock. The page of a closed
/// window may stand still while it holds it, long after its work is done.
const LOCK_WAIT: Duration = Duration::from_secs(5);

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
    /// The conversations [`append`](Self::append) added text in since a
    /// composer last loaded their draft, and how often: what it holds must
    /// be neither edited nor saved nor sent.
    behind: watch::Sender<HashMap<ConversationId, u64>>,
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
        self.save_pending(pulse).await
    }

    /// [`flush`](Self::flush) for a caller that holds the lock.
    pub(super) async fn save_pending(&self, pulse: &dyn Pulse) -> CoreResult<()> {
        let Some((generation, draft)) = self.pending().clone() else {
            return Ok(());
        };
        let conversation = draft.conversation_id;
        if !self.is_behind(conversation) {
            pulse.save_draft(draft).await?;
        }
        self.saved(conversation, generation);
        Ok(())
    }

    /// Adds `text` to `conversation`'s draft, after what is already there,
    /// saved or not: a reply from a notification that did not go out
    /// (ADR 0032). A composer that shows the draft is
    /// [`behind`](Self::behind) until it has [`loaded`](Self::loaded) it
    /// again.
    ///
    /// # Errors
    ///
    /// The core's error when the draft cannot be read or saved; nothing
    /// changed then.
    pub async fn append(
        &self,
        pulse: &dyn Pulse,
        conversation: ConversationId,
        text: String,
        now: Timestamp,
    ) -> CoreResult<()> {
        // Without it after that. Whoever holds it that long has most likely
        // done its work; a message still on its way stays in the draft too.
        let _saving = tokio::time::timeout(LOCK_WAIT, self.lock.lock()).await;
        let added = Draft {
            conversation_id: conversation,
            account_id: pulse.chat(conversation).await?.account_id,
            body_text: text,
            reply_to: None,
            bcc: Vec::new(),
            attachments: Vec::new(),
            from: None,
            to: None,
            unsigned: false,
            updated_at: now,
        };
        let stored = pulse.draft(conversation).await?;
        let was_behind = self.is_behind(conversation);
        // First of all, so that no edit is made from here on.
        self.behind.send_if_modified(|behind| {
            *behind.entry(conversation).or_default() += 1;
            false
        });
        // An edit of a composer that was behind already lacks what is stored.
        let unsaved = self.pending().clone();
        let unsaved =
            unsaved.filter(|(_, draft)| draft.conversation_id == conversation && !was_behind);
        let generation = unsaved.as_ref().map(|(generation, _)| *generation);
        let typed = unsaved.map(|(_, draft)| draft).or(stored);
        let draft = match typed {
            Some(typed) => typed.merged_with(added),
            None => added,
        };
        if let Err(error) = pulse.save_draft(draft).await {
            if !was_behind {
                self.loaded(conversation, self.appended(conversation));
            }
            return Err(error);
        }
        if let Some(generation) = generation {
            self.saved(conversation, generation);
        }
        // Tells the composer. Counted again, as without the lock it may have
        // read the draft just before the save.
        self.behind.send_modify(|behind| {
            *behind.entry(conversation).or_default() += 1;
        });
        Ok(())
    }

    /// The conversations whose stored draft has text no composer has loaded.
    #[must_use]
    pub fn behind(&self) -> watch::Receiver<HashMap<ConversationId, u64>> {
        self.behind.subscribe()
    }

    /// Whether `conversation` is among those [`behind`](Self::behind).
    #[must_use]
    pub fn is_behind(&self, conversation: ConversationId) -> bool {
        self.appended(conversation) > 0
    }

    /// How often text was added to `conversation`'s draft since a composer
    /// last loaded it: to be read before the draft is, for
    /// [`loaded`](Self::loaded).
    #[must_use]
    pub fn appended(&self, conversation: ConversationId) -> u64 {
        let behind = self.behind.borrow();
        behind.get(&conversation).copied().unwrap_or_default()
    }

    /// The composer loaded `conversation`'s draft, read when text had been
    /// added `appended` times. If some came since, it is still behind.
    pub fn loaded(&self, conversation: ConversationId, appended: u64) {
        self.behind.send_if_modified(|behind| {
            if behind.get(&conversation) == Some(&appended) {
                behind.remove(&conversation);
            }
            false
        });
    }

    /// The pending slot. A panic while it was held cannot leave it half
    /// written (it is only ever replaced whole), so poisoning is ignored.
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Loads the draft again when text was added to it behind the composer's
/// back.
pub fn use_appended_text(drafts: &DraftKeeper, conversation: ConversationId, state: AppState) {
    let drafts = drafts.clone();
    use_hook(move || {
        let (mut behind, mut reload) = (drafts.behind(), state.draft);
        spawn(async move {
            while behind.changed().await.is_ok() {
                if behind.borrow_and_update().contains_key(&conversation) {
                    reload += 1;
                }
            }
        })
    });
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
            to: None,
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

    #[tokio::test]
    async fn an_appended_text_comes_after_what_was_typed() {
        let fake = FakeCore::new().await;
        let id = fake
            .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
            .await;
        let account = fake.world.account.id;
        let drafts = DraftKeeper::default();
        assert!(!drafts.is_behind(id));
        let now = Timestamp::from_millis(6_000);
        let append = async |text: &str| {
            let added = drafts.append(&*fake.core, id, text.into(), now).await;
            assert!(added.is_ok());
            let stored = fake.core.draft(id).await.ok().flatten();
            stored.map(|draft| draft.body_text).unwrap_or_default()
        };
        assert_eq!(append("One").await, "One");
        assert_eq!(append("Two").await, "One\n\nTwo");
        assert!(drafts.is_behind(id));
        // Not saved yet, in this chat and in another one.
        drafts.loaded(id, drafts.appended(id));
        drafts.remember(4, draft(id, account, "Typed"));
        assert_eq!(append("Three").await, "Typed\n\nThree");
        assert_eq!(texts(&drafts), None);
        drafts.remember(5, draft(ConversationId::new(), account, "Elsewhere"));
        append("Four").await;
        assert_eq!(texts(&drafts).as_deref(), Some("Elsewhere"));
        // An edit made just before the composer was behind, then quitting.
        drafts.remember(6, draft(id, account, "Typed!"));
        assert_eq!(append("Five").await, "Typed\n\nThree\n\nFour\n\nFive");
        assert!(drafts.flush(&*fake.core).await.is_ok());
        assert_eq!(append("Six").await, "Typed\n\nThree\n\nFour\n\nFive\n\nSix");
        // Read before the last text came: still behind.
        drafts.loaded(id, drafts.appended(id) - 1);
        assert!(drafts.is_behind(id));
        drafts.loaded(id, drafts.appended(id));
        assert!(!drafts.is_behind(id));
    }

    /// A closed window may hold the lock until it opens again.
    #[tokio::test(start_paused = true)]
    async fn text_is_appended_though_the_lock_is_never_released() {
        let fake = FakeCore::new().await;
        let id = fake
            .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
            .await;
        let drafts = DraftKeeper::default();
        let _held = drafts.lock().lock_owned().await;
        let now = Timestamp::from_millis(6_000);
        let added = drafts.append(&*fake.core, id, "Reply".into(), now).await;
        assert!(added.is_ok());
        let stored = fake.core.draft(id).await.ok().flatten();
        assert_eq!(
            stored.map(|draft| draft.body_text).as_deref(),
            Some("Reply")
        );
    }

    #[tokio::test]
    async fn a_text_that_cannot_be_added_leaves_the_composer_as_it_is() {
        let fake = FakeCore::new().await;
        let gone = ConversationId::new();
        let drafts = DraftKeeper::default();
        let now = Timestamp::from_millis(6_000);
        let added = drafts.append(&*fake.core, gone, "Reply".into(), now).await;
        assert!(added.is_err());
        assert!(!drafts.is_behind(gone));
    }
}
