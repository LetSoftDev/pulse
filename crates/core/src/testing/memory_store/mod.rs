//! An in-memory [`Store`](crate::ports::Store), which is also the
//! [`SearchIndex`](crate::ports::SearchIndex) over its messages. It must
//! behave exactly like `pulse-storage` and `pulse-search`; the contract
//! suites check both. One file per port, like
//! `pulse-storage`'s `store/`; `state.rs` holds the data they share.

mod accounts;
mod archive;
mod blob_refs;
mod blocked_senders;
mod confirmed_senders;
mod contacts;
mod conversations;
mod deletion;
mod drafts;
mod files;
mod image_senders;
mod joined_addresses;
mod keys;
mod latin_fold;
mod messages;
mod outbox;
mod read_marks;
mod refile;
mod search;
mod settings;
mod state;
mod sync_state;
mod templates;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use state::State;

/// Every store port, in memory. For tests only.
#[derive(Default)]
pub struct InMemoryStore {
    state: Mutex<State>,
    /// See [`InMemoryStore::yield_after_settings_reads`].
    yield_settings_reads: AtomicBool,
}

impl InMemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every stored message, ordered by `Message-ID`: lets sync tests
    /// check "stored once" without knowing the conversations.
    #[must_use]
    pub fn all_messages(&self) -> Vec<crate::model::Message> {
        let mut all = self.lock().messages.clone();
        all.sort_by(|a, b| a.message_id_header.cmp(&b.message_id_header));
        all
    }

    /// From now on, reading message `id` fails with `Storage`, as a
    /// damaged row would: lets tests check that one bad row holds up
    /// nothing else.
    pub fn fail_message_reads(&self, id: crate::MessageId) {
        self.lock().unreadable_rows.push(id);
    }

    /// From now on, reading account `id` (`AccountRepo::account`) fails
    /// with `NotFound` while the lists still name it: as when its removal
    /// finishes between a list and a read.
    pub fn lose_account_reads(&self, id: crate::AccountId) {
        self.lock().lost_accounts.push(id);
    }

    /// After `batches` more successful steps, every
    /// `delete_account_batch` fails with `Storage`, as a full disk would;
    /// `None` ends the fault.
    pub fn fail_deletion_batches_after(&self, batches: Option<u32>) {
        self.lock().deletion_batches_left = batches;
    }

    /// While `on`, `OutboxRepo::save_job` fails with `Storage`, as a full
    /// disk would.
    pub fn fail_job_saves(&self, on: bool) {
        self.lock().job_saves_fail = on;
    }

    /// Just before the next `OutboxRepo::save_job`, someone else saves
    /// `job`: as when an attempt begins between a read and a write.
    pub fn overtake_next_job_save(&self, job: crate::model::OutboxJob) {
        self.lock().overtaking_job = Some(job);
    }

    /// While `on`, `KeyRepo::replace_own_key` fails with `Storage`.
    pub fn fail_own_key_saves(&self, on: bool) {
        self.lock().own_key_saves_fail = on;
    }

    /// While `on`, every call of `ImageSenderRepo` fails with `Storage`.
    pub fn fail_image_senders(&self, on: bool) {
        self.lock().image_senders_fail = on;
    }

    /// While `on`, every `SettingsRepo::settings` call reads the settings
    /// and then yields to the executor before answering, as a database
    /// read would: lets tests interleave two read–edit–write sequences of
    /// the settings (each reads before either writes).
    pub fn yield_after_settings_reads(&self, on: bool) {
        self.yield_settings_reads.store(on, Ordering::Relaxed);
    }

    fn yields_settings_reads(&self) -> bool {
        self.yield_settings_reads.load(Ordering::Relaxed)
    }

    /// How many single-message reads (`MessageRepo::message`) were made:
    /// lets tests check that a batch is read at once.
    #[must_use]
    pub fn message_reads(&self) -> u32 {
        self.lock().message_reads
    }

    /// How many single-job reads (`OutboxRepo::job_for_message`) were
    /// made.
    #[must_use]
    pub fn job_reads(&self) -> u32 {
        self.lock().job_reads
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::store_contract_tests!(std::sync::Arc::new(InMemoryStore::new()));

    mod archive {
        use super::*;

        crate::archive_contract_tests!(std::sync::Arc::new(InMemoryStore::new()));
    }

    mod search {
        use super::*;

        crate::search_contract_tests!({
            let store = std::sync::Arc::new(InMemoryStore::new());
            (store.clone(), store)
        });
    }
}
