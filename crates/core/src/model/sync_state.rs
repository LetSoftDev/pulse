//! Per-folder sync progress (spec §4).

use std::fmt;
use std::ops::RangeInclusive;

use crate::AccountId;
use crate::redact::FolderName;

/// How far a folder has been synced.
///
/// Incremental sync fetches UIDs above `high_uid`. The initial history is
/// *backfilled* downward from `high_uid` in batches; `low_uid` remembers where
/// an interrupted backfill resumes.
///
/// `Debug` hides the folder name (except `INBOX`), like [`MessageLocation`](crate::model::MessageLocation).
#[derive(Clone, PartialEq, Eq)]
pub struct FolderCursor {
    /// Account.
    pub account_id: AccountId,
    /// Folder name.
    pub folder: String,
    /// UIDVALIDITY the UIDs below belong to.
    pub uidvalidity: u32,
    /// Newest UID synced.
    pub high_uid: u32,
    /// Oldest UID synced by backfill; `None` before the first backfill batch.
    pub low_uid: Option<u32>,
    /// Backfill reached the start of the history window.
    pub backfill_done: bool,
    /// CONDSTORE `HIGHESTMODSEQ`, when the server supports it.
    pub highest_modseq: Option<u64>,
}

impl FolderCursor {
    /// A cursor for a folder seen for the first time: everything below
    /// `uid_next` is history to backfill.
    #[must_use]
    pub fn new(
        account_id: AccountId,
        folder: impl Into<String>,
        uidvalidity: u32,
        uid_next: u32,
    ) -> Self {
        Self {
            account_id,
            folder: folder.into(),
            uidvalidity,
            high_uid: uid_next.saturating_sub(1),
            low_uid: None,
            backfill_done: uid_next <= 1,
            highest_modseq: None,
        }
    }

    /// The next UID range to backfill (newest first), at most `batch` UIDs,
    /// or `None` when backfill is complete.
    ///
    /// The first backfill starts at `high_uid`. If incremental sync advanced
    /// `high_uid` first, a few UIDs may be fetched twice; that is harmless
    /// because ingest deduplicates by Message-ID and location.
    #[must_use]
    pub fn next_backfill_range(&self, batch: u32) -> Option<RangeInclusive<u32>> {
        if self.backfill_done || batch == 0 {
            return None;
        }
        let top = match self.low_uid {
            Some(low) => low.checked_sub(1)?,
            None => self.high_uid,
        };
        if top == 0 {
            return None;
        }
        let bottom = top.saturating_sub(batch - 1).max(1);
        Some(bottom..=top)
    }

    /// Records a finished backfill batch whose lowest UID was `lowest`.
    /// `reached_window_start` is true when older mail is outside the history
    /// window.
    pub fn record_backfill(&mut self, lowest: u32, reached_window_start: bool) {
        self.low_uid = Some(self.low_uid.map_or(lowest, |low| low.min(lowest)));
        self.backfill_done = reached_window_start || lowest <= 1;
    }

    /// The history window grew: goes on below the oldest UID synced.
    /// Nothing below it (an empty folder, a complete history) stays done.
    pub fn reopen_backfill(&mut self) {
        self.backfill_done = self
            .low_uid
            .map_or(self.high_uid, |low| low.saturating_sub(1))
            == 0;
    }

    /// Records that incremental sync has seen UIDs up to `uid`.
    pub fn advance_high(&mut self, uid: u32) {
        self.high_uid = self.high_uid.max(uid);
    }
}

impl fmt::Debug for FolderCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FolderCursor")
            .field("account_id", &self.account_id)
            .field("folder", &FolderName(&self.folder))
            .field("uidvalidity", &self.uidvalidity)
            .field("high_uid", &self.high_uid)
            .field("low_uid", &self.low_uid)
            .field("backfill_done", &self.backfill_done)
            .field("highest_modseq", &self.highest_modseq)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor(uid_next: u32) -> FolderCursor {
        FolderCursor::new(AccountId::new(), "INBOX", 7, uid_next)
    }

    #[test]
    fn cursor_debug_hides_the_folder_name() {
        let private = FolderCursor::new(AccountId::new(), "Clients/Anna Novak", 7, 251);
        let debug = format!("{private:?}");
        assert!(!debug.contains("Anna"), "{debug}");
        assert!(!debug.contains("Clients"), "{debug}");
        assert!(debug.contains("250"), "{debug}");
        assert!(debug.contains(&private.account_id.to_string()), "{debug}");
        let inbox = format!("{:?}", cursor(251));
        assert!(inbox.contains("INBOX"), "{inbox}");
    }

    #[test]
    fn backfill_walks_down_in_batches_and_resumes() {
        let mut cursor = cursor(251);
        assert_eq!(cursor.next_backfill_range(100), Some(151..=250));
        cursor.record_backfill(151, false);
        assert_eq!(cursor.next_backfill_range(100), Some(51..=150));
        cursor.record_backfill(51, false);
        assert_eq!(cursor.next_backfill_range(100), Some(1..=50));
        cursor.record_backfill(1, false);
        assert!(cursor.backfill_done);
        assert_eq!(cursor.next_backfill_range(100), None);
    }

    #[test]
    fn backfill_stops_at_the_history_window() {
        let mut cursor = cursor(1_000);
        cursor.record_backfill(900, true);
        assert_eq!(cursor.next_backfill_range(100), None);
    }

    #[test]
    fn a_grown_window_goes_on_where_the_backfill_ended() {
        let mut stopped = cursor(1_000);
        stopped.record_backfill(900, true);
        stopped.reopen_backfill();
        assert_eq!(stopped.next_backfill_range(100), Some(800..=899));

        // Open with nothing to fetch, it would never be done.
        let (mut empty, mut complete) = (cursor(1), cursor(251));
        complete.record_backfill(1, true);
        for done in [&mut empty, &mut complete] {
            done.reopen_backfill();
            assert!(done.backfill_done);
        }
    }

    #[test]
    fn empty_folder_has_nothing_to_backfill() {
        assert_eq!(cursor(1).next_backfill_range(100), None);
    }

    #[test]
    fn advance_high_never_moves_back() {
        let mut cursor = cursor(11);
        cursor.advance_high(20);
        cursor.advance_high(15);
        assert_eq!(cursor.high_uid, 20);
    }

    #[test]
    fn empty_cursor_is_already_done() {
        assert!(cursor(1).backfill_done);
        assert!(cursor(0).backfill_done);
        assert_eq!(cursor(0).next_backfill_range(100), None);
        assert!(!cursor(2).backfill_done);
    }

    #[test]
    fn record_backfill_never_moves_up() {
        let mut cursor = cursor(251);
        cursor.record_backfill(51, false);
        cursor.record_backfill(151, false);
        assert_eq!(cursor.low_uid, Some(51));
    }

    #[test]
    fn backfill_batch_edge_cases() {
        assert_eq!(cursor(251).next_backfill_range(1), Some(250..=250));
        assert_eq!(cursor(5).next_backfill_range(100), Some(1..=4));
        assert_eq!(cursor(251).next_backfill_range(0), None);
        let mut resumed = cursor(251);
        resumed.low_uid = Some(51);
        assert_eq!(resumed.next_backfill_range(100), Some(1..=50));
        resumed.low_uid = Some(1);
        assert_eq!(resumed.next_backfill_range(100), None);
    }
}
