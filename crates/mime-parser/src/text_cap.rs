//! A cap on the text Pulse keeps for one message.
//!
//! The text body and the quote are stored, indexed for search and shown
//! in a bubble. A hostile or broken message can carry megabytes of text
//! (or HTML that converts to it); past [`MAX_BODY_TEXT_BYTES`] the rest is
//! cut off and [`BODY_CUT_MARKER`] appended. The original stays on the
//! server, and the UI can offer it.

/// The most text kept for a message's body or quote: 1 MiB, far more than
/// anyone writes, and small enough for the search index and a bubble.
pub const MAX_BODY_TEXT_BYTES: usize = 1024 * 1024;

/// Appended to a body or quote that was cut. The UI checks for it
/// (`ends_with`) and shows, in the user's language, that the message
/// continues in the original, with "Save original (.eml)". Not a word, so
/// it reads the same in every language if shown as is.
pub const BODY_CUT_MARKER: &str = "\n[…]";

/// Cuts `text` to at most `max_bytes`, at a character boundary. Returns
/// whether anything was cut.
pub(crate) fn cut_to(text: &mut String, max_bytes: usize) -> bool {
    if text.len() <= max_bytes {
        return false;
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_kept() {
        let mut text = String::from("Привет");
        assert!(!cut_to(&mut text, 12));
        assert_eq!(text, "Привет");
    }

    #[test]
    fn long_text_is_cut_at_a_character_boundary() {
        // Each letter is two bytes: 5 bytes keep two letters, not two and
        // a half.
        let mut text = String::from("Привет");
        assert!(cut_to(&mut text, 5));
        assert_eq!(text, "Пр");
    }
}
