//! Mail folders and what they are for (spec §4: folder discovery).

use std::fmt;

use crate::redact::FolderName;
use crate::{CoreError, CoreResult};

// [plan:impl]
string_enum! {
    /// What a folder is for, from IMAP SPECIAL-USE (RFC 6154) or a
    /// provider preset. Sync uses it to find INBOX, Sent and Gmail's All
    /// Mail; the outbox uses Sent to reconcile uncertain sends (spec §5).
    pub enum FolderRole {
        /// Incoming mail (`INBOX`).
        Inbox => "inbox",
        /// Sent mail (`\Sent`).
        Sent => "sent",
        /// Every message of the account (`\All`, Gmail's All Mail).
        All => "all",
        /// Drafts (`\Drafts`).
        Drafts => "drafts",
        /// Archived mail (`\Archive`).
        Archive => "archive",
        /// Deleted mail (`\Trash`).
        Trash => "trash",
        /// Spam (`\Junk`).
        Junk => "junk",
    }
}

/// A folder of an account, as last discovered on the server.
///
/// `Debug` hides the name (except `INBOX`): users name folders after
/// people and projects.
#[derive(Clone, PartialEq, Eq)]
pub struct Folder {
    /// The full IMAP name, e.g. `[Gmail]/Sent Mail`.
    pub name: String,
    /// What the folder is for, when known.
    pub role: Option<FolderRole>,
}

impl Folder {
    /// Checks a discovered folder list before it is stored: names are
    /// unique and each role is held by at most one folder, so "the Sent
    /// folder" is never ambiguous. Discovery picks one folder per role.
    pub fn check_list(folders: &[Self]) -> CoreResult<()> {
        for (index, folder) in folders.iter().enumerate() {
            let later = &folders[index + 1..];
            if later.iter().any(|other| other.name == folder.name) {
                return Err(CoreError::Validation("a folder is listed twice".into()));
            }
            if folder.role.is_some() && later.iter().any(|other| other.role == folder.role) {
                return Err(CoreError::Validation(
                    "two folders have the same role".into(),
                ));
            }
        }
        Ok(())
    }
}

impl fmt::Debug for Folder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Folder")
            .field("name", &FolderName(&self.name))
            .field("role", &self.role)
            .finish()
    }
}
// [/plan:impl]

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, role: Option<FolderRole>) -> Folder {
        Folder {
            name: name.into(),
            role,
        }
    }

    #[test]
    fn debug_hides_the_name_but_shows_inbox_and_role() {
        let private = format!(
            "{:?}",
            folder("Clients/Anna Novak", Some(FolderRole::Archive))
        );
        assert!(!private.contains("Anna"), "{private}");
        assert!(private.contains("Archive"), "{private}");
        let inbox = format!("{:?}", folder("INBOX", Some(FolderRole::Inbox)));
        assert!(inbox.contains("INBOX"), "{inbox}");
    }

    #[test]
    fn a_list_needs_unique_names_and_roles() {
        let sent = folder("Sent", Some(FolderRole::Sent));
        let plain = folder("Projects", None);
        let other_plain = folder("Clients", None);
        assert!(Folder::check_list(&[sent.clone(), plain.clone(), other_plain]).is_ok());
        assert!(matches!(
            Folder::check_list(&[plain.clone(), plain]),
            Err(CoreError::Validation(_))
        ));
        let second_sent = folder("Sent Items", Some(FolderRole::Sent));
        assert!(matches!(
            Folder::check_list(&[sent, second_sent]),
            Err(CoreError::Validation(_))
        ));
    }
}
