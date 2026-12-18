//! Paging through a conversation (plan U21): the newest page first,
//! older pages on demand, refreshes that keep what was loaded.

use pulse_core::views::MessageView;

/// Messages per page.
pub const PAGE_SIZE: u32 = 50;

/// `older` (an earlier page) before `loaded`, without duplicates.
#[must_use]
pub fn merge_older(loaded: &[MessageView], older: Vec<MessageView>) -> Vec<MessageView> {
    let mut merged: Vec<_> = older
        .into_iter()
        .filter(|old| !loaded.iter().any(|view| view.message.id == old.message.id))
        .collect();
    merged.extend_from_slice(loaded);
    merged
}

/// `newest` (a fresh newest page) replacing the newest part of `loaded`;
/// loaded messages before it are kept. When `newest` shares no message
/// with `loaded` (more new messages than a page), it replaces everything:
/// keeping the old ones would leave a gap *Show earlier* never fills. The
/// caller then pages back from the new page.
#[must_use]
pub fn refresh_newest(loaded: &[MessageView], newest: Vec<MessageView>) -> Vec<MessageView> {
    let Some(first) = newest.first() else {
        return newest;
    };
    let overlaps = newest
        .iter()
        .any(|new| loaded.iter().any(|view| view.message.id == new.message.id));
    if !overlaps {
        return newest;
    }
    let keep = loaded
        .iter()
        .position(|view| view.message.id == first.message.id)
        .unwrap_or_else(|| {
            loaded
                .iter()
                .take_while(|view| view.message.date < first.message.date)
                .count()
        });
    let mut merged: Vec<_> = loaded[..keep]
        .iter()
        .filter(|old| !newest.iter().any(|view| view.message.id == old.message.id))
        .cloned()
        .collect();
    merged.extend(newest);
    merged
}

/// Whether there may be older messages: the last page was full.
#[must_use]
pub fn has_more(page_len: usize, limit: u32) -> bool {
    u32::try_from(page_len).is_ok_and(|len| len >= limit)
}

#[cfg(test)]
mod tests {
    use pulse_core::Timestamp;

    use super::*;
    use crate::view::test_support::message;

    fn view(millis: i64) -> MessageView {
        message(
            &format!("{millis}@pulse.example"),
            Timestamp::from_millis(millis),
            false,
        )
    }

    fn dates(views: &[MessageView]) -> Vec<i64> {
        views.iter().map(|v| v.message.date.as_millis()).collect()
    }

    #[test]
    fn older_pages_prepend_without_duplicates() {
        let (a, b, c) = (view(1), view(2), view(3));
        let merged = merge_older(&[b.clone(), c], vec![a, b]);
        assert_eq!(dates(&merged), [1, 2, 3]);
    }

    #[test]
    fn a_refresh_keeps_older_pages() {
        let loaded = [view(1), view(2), view(3)];
        let mut changed = loaded[2].clone();
        changed.message.seen = !changed.message.seen;
        let newest = vec![loaded[1].clone(), changed.clone(), view(4)];
        let merged = refresh_newest(&loaded, newest);
        assert_eq!(dates(&merged), [1, 2, 3, 4]);
        assert_eq!(merged[2], changed, "the newer copy wins");

        // More new messages than a page: the loaded ones are dropped, not
        // left behind a gap that *Show earlier* could never fill.
        let far_ahead = refresh_newest(&loaded, vec![view(10), view(11)]);
        assert_eq!(dates(&far_ahead), [10, 11]);
        assert!(refresh_newest(&loaded, Vec::new()).is_empty());
    }

    #[test]
    fn full_pages_may_have_more() {
        assert!(has_more(50, PAGE_SIZE));
        assert!(!has_more(49, PAGE_SIZE));
    }
}
