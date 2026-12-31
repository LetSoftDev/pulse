//! What the emoji picker shows and how the keys move through it, and where
//! the row over a message stands.

use pulse_core::model::SkinTone;

use super::emoji::{EmojiGroup, frequent, search};
use crate::i18n::Strings;

/// Emoji in a row of the picker.
const COLUMNS: usize = 8;

/// The height of the row over a message, with the gap below it.
const BAR: f64 = 62.0;

/// What the header of a conversation covers.
const HEADER: f64 = 80.0;

/// A message this high can have the row below it and still be seen whole.
const SHORT: f64 = 200.0;

/// Emoji under a heading.
#[derive(Clone, PartialEq)]
pub struct Section {
    /// The heading.
    pub title: &'static str,
    /// The emoji, in the skin tone chosen.
    pub emoji: Vec<String>,
}

/// The tab `group` (`None` for *Recent*), or what `query` finds.
#[must_use]
pub fn sections(
    query: &str,
    group: Option<EmojiGroup>,
    used: &[String],
    tone: SkinTone,
    s: &Strings,
) -> Vec<Section> {
    if !query.trim().is_empty() {
        let found = search(query).into_iter().map(|emoji| emoji.toned(tone));
        return vec![Section {
            title: s.emoji_found,
            emoji: found.collect(),
        }];
    }
    let recent = Section {
        title: s.emoji_frequent,
        emoji: frequent(used, tone),
    };
    let Some(group) = group else {
        return vec![recent];
    };
    let whole = Section {
        title: group.label(s),
        emoji: group.emoji().map(|emoji| emoji.toned(tone)).collect(),
    };
    match group {
        EmojiGroup::Smileys => vec![recent, whole],
        _ => vec![whole],
    }
}

/// Where the row of emoji goes, from the top of a bubble that begins `top`
/// pixels down the window and is `height` high: above it if there is room, or
/// below, or, over a long message, where its text is seen.
#[must_use]
pub fn bar_top(top: f64, height: f64) -> f64 {
    if top - BAR >= HEADER {
        -BAR
    } else if height <= SHORT {
        height + 8.0
    } else {
        HEADER - top
    }
}

/// The emoji after `key` (a `KeyboardEvent.key`) from the one at `current`,
/// counted through all sections, which have `sizes` emoji and begin a new row
/// each. `None` for any other key.
#[must_use]
pub fn grid_move(key: &str, current: usize, sizes: &[usize]) -> Option<usize> {
    let count: usize = sizes.iter().sum();
    let last = count.checked_sub(1)?;
    let current = current.min(last);
    // The first emoji of each row.
    let mut starts = Vec::new();
    let mut section = 0;
    for size in sizes {
        starts.extend((section..section + size).step_by(COLUMNS));
        section += size;
    }
    let row = starts.iter().rposition(|start| *start <= current)?;
    let column = current - starts[row];
    let in_row = |row: usize| {
        let start = starts.get(row)?;
        let end = starts.get(row + 1).unwrap_or(&count);
        Some((start + column).min(end - 1))
    };
    match key {
        "ArrowLeft" => Some(current.saturating_sub(1)),
        "ArrowRight" => Some((current + 1).min(last)),
        "ArrowUp" => Some(row.checked_sub(1).and_then(in_row).unwrap_or(current)),
        "ArrowDown" => Some(in_row(row + 1).unwrap_or(current)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_stays_where_it_is_seen() {
        assert_eq!(bar_top(300.0, 40.0), -BAR);
        assert_eq!(bar_top(100.0, 40.0), 48.0, "below a short one");
        assert_eq!(bar_top(100.0, 900.0), -20.0, "over a long one");
        assert_eq!(bar_top(-500.0, 900.0), 580.0);
    }

    #[test]
    fn the_arrows_go_through_the_sections() {
        // Rows of 8, 2, 8 and 1.
        let go = |key, from| grid_move(key, from, &[10, 9]);
        assert_eq!(go("ArrowRight", 9), Some(10));
        assert_eq!(go("ArrowRight", 18), Some(18));
        assert_eq!(go("ArrowLeft", 0), Some(0));
        assert_eq!(go("ArrowDown", 1), Some(9));
        assert_eq!(go("ArrowDown", 5), Some(9), "a short row");
        assert_eq!(go("ArrowDown", 9), Some(11));
        assert_eq!(go("ArrowDown", 18), Some(18));
        assert_eq!(go("ArrowUp", 18), Some(10));
        assert_eq!(go("ArrowUp", 10), Some(8));
        assert_eq!(go("ArrowUp", 3), Some(3));
        assert_eq!(go("a", 3), None);
        assert_eq!(grid_move("ArrowDown", 0, &[0]), None);
    }
}
