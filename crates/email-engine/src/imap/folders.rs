//! The folder list from `LIST "" "*"` (spec §4: folder discovery).

use async_imap::types::{Name, NameAttribute};
use pulse_core::model::{Folder, FolderRole};

/// Selectable folders with their SPECIAL-USE roles (RFC 6154). `INBOX`
/// in any case is named `INBOX` with the `Inbox` role. A role goes to the
/// first folder listed with it, so the list passes `Folder::check_list`.
/// Names stay as the server sends them (modified UTF-7): they are what
/// `SELECT` needs. Decoding for display is the UI's (M2.3).
pub(crate) fn to_folders(names: &[Name]) -> Vec<Folder> {
    let mut folders: Vec<Folder> = Vec::new();
    for name in names {
        let attributes = name.attributes();
        // RFC 5258's `\NonExistent` implies `\NoSelect`, which servers
        // send with it.
        let selectable = !attributes
            .iter()
            .any(|attribute| matches!(attribute, NameAttribute::NoSelect));
        if !selectable {
            continue;
        }
        let (folder_name, role) = if name.name().eq_ignore_ascii_case("INBOX") {
            ("INBOX".to_owned(), Some(FolderRole::Inbox))
        } else {
            (name.name().to_owned(), attributes.iter().find_map(role_of))
        };
        if folders.iter().any(|folder| folder.name == folder_name) {
            continue;
        }
        let role = role.filter(|role| folders.iter().all(|folder| folder.role != Some(*role)));
        folders.push(Folder {
            name: folder_name,
            role,
        });
    }
    folders
}

fn role_of(attribute: &NameAttribute<'_>) -> Option<FolderRole> {
    match attribute {
        NameAttribute::Sent => Some(FolderRole::Sent),
        NameAttribute::All => Some(FolderRole::All),
        NameAttribute::Drafts => Some(FolderRole::Drafts),
        NameAttribute::Archive => Some(FolderRole::Archive),
        NameAttribute::Trash => Some(FolderRole::Trash),
        NameAttribute::Junk => Some(FolderRole::Junk),
        _ => None,
    }
}
