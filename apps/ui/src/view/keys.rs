//! Keyboard rules (plan decision 11): moving through the chat list and
//! the composer's Enter, and which keys are left to the menu bar.

use dioxus::prelude::Modifiers;

/// Whether a key was pressed without ⌘, ⌥ or ⌃: with them it is a command of
/// the menu bar, which gets only the keys the page leaves alone.
#[must_use]
pub fn is_plain(modifiers: Modifiers) -> bool {
    !modifiers.intersects(Modifiers::META | Modifiers::ALT | Modifiers::CONTROL)
}

/// A key that moves the focus in a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    /// ↑
    Up,
    /// ↓
    Down,
    /// Home
    Home,
    /// End
    End,
}

impl NavKey {
    /// The navigation key for a DOM `KeyboardEvent.key` value.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "ArrowUp" => Some(Self::Up),
            "ArrowDown" => Some(Self::Down),
            "Home" => Some(Self::Home),
            "End" => Some(Self::End),
            _ => None,
        }
    }
}

/// The row to focus after `key` from `current` in a list of `len` rows;
/// clamped at both ends, no wrapping. `None` for an empty list.
#[must_use]
pub fn list_move(current: Option<usize>, len: usize, key: NavKey) -> Option<usize> {
    let last = len.checked_sub(1)?;
    let current = current.map(|index| index.min(last));
    Some(match (key, current) {
        (NavKey::Home, _) | (NavKey::Down | NavKey::Up, None) => 0,
        (NavKey::End, _) => last,
        (NavKey::Up, Some(index)) => index.saturating_sub(1),
        (NavKey::Down, Some(index)) => (index + 1).min(last),
    })
}

/// The option to select after `key` in a radio group of `len` options
/// (WAI-ARIA radio group: the arrows move and wrap, Home and End jump,
/// the selection follows). `None` for any other key.
#[must_use]
pub fn radio_move(key: &str, current: usize, len: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    let current = current.min(last);
    match key {
        "ArrowRight" | "ArrowDown" => Some(if current == last { 0 } else { current + 1 }),
        "ArrowLeft" | "ArrowUp" => Some(if current == 0 { last } else { current - 1 }),
        "Home" => Some(0),
        "End" => Some(last),
        _ => None,
    }
}

/// What a key does in the composer's text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerKey {
    /// Enter: send.
    Send,
    /// Shift+Enter: the browser adds a line.
    Newline,
    /// Escape: drop the reply.
    ClearReply,
    /// A slash: the templates, while the text is empty.
    Slash,
    /// Anything else, or any key while an input method is composing.
    None,
}

/// The composer's rule for `key` (a `KeyboardEvent.key`).
#[must_use]
pub fn composer_action(key: &str, shift: bool, composing: bool) -> ComposerKey {
    if composing {
        return ComposerKey::None;
    }
    match (key, shift) {
        ("Enter", false) => ComposerKey::Send,
        ("Enter", true) => ComposerKey::Newline,
        ("Escape", _) => ComposerKey::ClearReply,
        ("/", _) => ComposerKey::Slash,
        _ => ComposerKey::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radio_moves_wrap() {
        assert_eq!(radio_move("ArrowRight", 0, 3), Some(1));
        assert_eq!(radio_move("ArrowDown", 2, 3), Some(0));
        assert_eq!(radio_move("ArrowLeft", 0, 3), Some(2));
        assert_eq!(radio_move("ArrowUp", 1, 3), Some(0));
        assert_eq!(radio_move("Home", 2, 3), Some(0));
        assert_eq!(radio_move("End", 0, 3), Some(2));
        assert_eq!(radio_move("a", 0, 3), None);
        assert_eq!(radio_move("ArrowRight", 0, 0), None);
    }

    #[test]
    fn list_moves_clamp() {
        assert_eq!(list_move(None, 0, NavKey::Down), None);
        assert_eq!(list_move(None, 3, NavKey::Down), Some(0));
        assert_eq!(list_move(None, 3, NavKey::Up), Some(0));
        assert_eq!(list_move(Some(0), 3, NavKey::Up), Some(0));
        assert_eq!(list_move(Some(0), 3, NavKey::Down), Some(1));
        assert_eq!(list_move(Some(2), 3, NavKey::Down), Some(2));
        assert_eq!(list_move(Some(1), 3, NavKey::Home), Some(0));
        assert_eq!(list_move(Some(0), 3, NavKey::End), Some(2));
        assert_eq!(list_move(Some(9), 3, NavKey::Up), Some(1), "a shrunk list");
        assert_eq!(NavKey::from_key("ArrowDown"), Some(NavKey::Down));
        assert_eq!(NavKey::from_key("a"), None);
    }

    #[test]
    fn enter_sends_shift_enter_adds_a_line_composing_does_neither() {
        assert_eq!(composer_action("Enter", false, false), ComposerKey::Send);
        assert_eq!(composer_action("Enter", true, false), ComposerKey::Newline);
        assert_eq!(composer_action("Enter", false, true), ComposerKey::None);
        assert_eq!(composer_action("a", false, false), ComposerKey::None);
    }

    #[test]
    fn escape_clears_the_reply() {
        assert_eq!(
            composer_action("Escape", false, false),
            ComposerKey::ClearReply
        );
        assert_eq!(composer_action("Escape", false, true), ComposerKey::None);
    }
}
