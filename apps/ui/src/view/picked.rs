//! What a file chosen with macOS's dialog needs: two faults of
//! `dioxus-desktop` 0.7.10 (ADR 0012). Look at them again when it moves.

/// `accept` of an input that takes any file. Without `accept` the dialog
/// asks macOS for files with the extension `*`, and nothing can be chosen.
/// What follows the dot is handed to macOS as it is, so it may be the name
/// of a type: `public.data` is every file, but no folder and no app.
pub const ANY_FILE: &str = ".public.data";

/// The files of an input's `change` event in the order the dialog gave
/// them: the event has the last one first.
#[must_use]
pub fn in_order<T>(mut files: Vec<T>) -> Vec<T> {
    files.reverse();
    files
}

#[cfg(test)]
mod tests {
    use super::in_order;

    #[test]
    fn the_first_file_picked_comes_first() {
        // dioxus-desktop's `respond_to_file_dialog` puts each file before
        // the one it added last.
        let mut event = Vec::new();
        for file in ["1.jpg", "2.jpg", "3.jpg"] {
            event.insert(0, file);
        }
        assert_eq!(in_order(event), ["1.jpg", "2.jpg", "3.jpg"]);
    }
}
