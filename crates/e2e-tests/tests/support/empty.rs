//! For tests of keys: a key stays with a person once it was seen, so mail
//! other tests left on the server must not bring one. Included with
//! `#[path]`, like `pulse.rs`.

/// The folders of a GreenMail account with nothing in them; the tests run
/// one at a time.
pub const EMPTY_FOLDERS: [&str; 8] = [
    "CREATE Sent",
    "CREATE Trash",
    "SELECT INBOX",
    r"STORE 1:* +FLAGS.SILENT (\Deleted)",
    "EXPUNGE",
    "SELECT Sent",
    r"STORE 1:* +FLAGS.SILENT (\Deleted)",
    "EXPUNGE",
];
