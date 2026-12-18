//! Which folders sync reads (spec §4): roles for servers without
//! SPECIAL-USE, and the per-account plan.

use crate::model::{Folder, FolderRole, ProviderKind, RemotePart};

/// Names that hold a role on servers without SPECIAL-USE (RFC 6154), such
/// as GreenMail and older Dovecot or Courier setups, compared without
/// case. The first listed folder that matches gets the role, and only if
/// no folder has it already.
const FALLBACK_NAMES: &[(FolderRole, &[&str])] = &[
    (
        FolderRole::Sent,
        &[
            "Sent",
            "Sent Items",
            "Sent Messages",
            "Sent Mail",
            "INBOX.Sent",
            "INBOX/Sent",
        ],
    ),
    (
        FolderRole::Drafts,
        &["Drafts", "INBOX.Drafts", "INBOX/Drafts"],
    ),
    (
        FolderRole::Trash,
        &[
            "Trash",
            "Deleted Items",
            "Deleted Messages",
            "INBOX.Trash",
            "INBOX/Trash",
        ],
    ),
    (
        FolderRole::Junk,
        &["Junk", "Spam", "Junk E-mail", "INBOX.Junk", "INBOX.Spam"],
    ),
    (
        FolderRole::Archive,
        &["Archive", "INBOX.Archive", "INBOX/Archive"],
    ),
];

/// `folders` with the roles the server did not announce filled in by
/// name, and `INBOX` given the inbox role. The result still passes
/// [`Folder::check_list`] when the input does.
#[must_use]
pub fn with_fallback_roles(mut folders: Vec<Folder>) -> Vec<Folder> {
    let has = |folders: &[Folder], role| folders.iter().any(|f| f.role == Some(role));
    if !has(&folders, FolderRole::Inbox)
        && let Some(inbox) = folders
            .iter_mut()
            .find(|f| f.name == "INBOX" && f.role.is_none())
    {
        inbox.role = Some(FolderRole::Inbox);
    }
    for (role, names) in FALLBACK_NAMES {
        if has(&folders, *role) {
            continue;
        }
        if let Some(folder) = folders.iter_mut().find(|folder| {
            folder.role.is_none()
                && names
                    .iter()
                    .any(|name| folder.name.eq_ignore_ascii_case(name))
        }) {
            folder.role = Some(*role);
        }
    }
    folders
}

/// What the sync worker of one account reads. Its `Debug` counts the
/// folders: their names are the user's.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncPlan {
    /// The folder to wait in with IDLE.
    pub watch: String,
    /// Every folder to sync, `watch` last: fetching and then idling in
    /// one folder keeps it selected, so mail that arrives between the
    /// fetch and IDLE is reported at once (`pulse-email` drains the
    /// server's EXISTS). The others are polled on each wake-up.
    pub folders: Vec<String>,
}

impl std::fmt::Debug for SyncPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncPlan")
            .field("folders", &self.folders.len())
            .finish_non_exhaustive()
    }
}

/// The plan for an account (spec §4): INBOX and Sent; for Gmail, All Mail
/// instead of both (it holds both, and each message once), when the
/// server lists it. `None` if there is no INBOX, which RFC 3501 requires:
/// the server is broken.
#[must_use]
pub fn sync_plan(provider: ProviderKind, folders: &[Folder]) -> Option<SyncPlan> {
    let with_role = |role| {
        folders
            .iter()
            .find(|folder| folder.role == Some(role))
            .map(|folder| folder.name.clone())
    };
    if provider == ProviderKind::Gmail
        && let Some(all) = with_role(FolderRole::All)
    {
        return Some(SyncPlan {
            watch: all.clone(),
            folders: vec![all],
        });
    }
    let inbox = with_role(FolderRole::Inbox)?;
    let mut folders: Vec<String> = with_role(FolderRole::Sent).into_iter().collect();
    folders.push(inbox.clone());
    Some(SyncPlan {
        watch: inbox,
        folders,
    })
}

/// The part of a header-only message whose text to fetch for the bubble:
/// the first inline `text/plain` part of at most `limit` bytes, else the
/// first such `text/html` part. `None` when every text part is larger.
#[must_use]
pub fn text_part_to_fetch(parts: &[RemotePart], limit: u32) -> Option<&RemotePart> {
    let inline_text = |mime: &'static str| {
        parts.iter().find(move |part| {
            part.mime_type == mime
                && part.disposition.as_deref() != Some("attachment")
                && part.size <= limit
        })
    };
    inline_text("text/plain").or_else(|| inline_text("text/html"))
}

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
    fn debug_hides_folder_names() {
        let plan = SyncPlan {
            watch: "Secret project".into(),
            folders: vec!["Secret project".into(), "INBOX".into()],
        };
        let debug = format!("{plan:?}");
        assert!(!debug.contains("Secret"), "{debug}");
        assert!(debug.contains('2'), "{debug}");
    }

    #[test]
    fn roles_are_filled_in_by_name_only_where_missing() {
        let folders = with_fallback_roles(vec![
            folder("INBOX", None),
            folder("Sent Items", None),
            folder("Sent", None),
            folder("Trash", Some(FolderRole::Archive)),
            folder("Bin", Some(FolderRole::Trash)),
            folder("spam", None),
        ]);
        let role_of = |name: &str| folders.iter().find(|f| f.name == name).unwrap().role;
        assert_eq!(role_of("INBOX"), Some(FolderRole::Inbox));
        assert_eq!(
            role_of("Sent Items"),
            Some(FolderRole::Sent),
            "the first match"
        );
        assert_eq!(role_of("Sent"), None);
        assert_eq!(
            role_of("Trash"),
            Some(FolderRole::Archive),
            "announced roles stay"
        );
        assert_eq!(role_of("spam"), Some(FolderRole::Junk));
        assert!(Folder::check_list(&folders).is_ok());
    }

    #[test]
    fn gmail_syncs_all_mail_and_others_inbox_and_sent() {
        let folders = vec![
            folder("INBOX", Some(FolderRole::Inbox)),
            folder("[Gmail]/All Mail", Some(FolderRole::All)),
            folder("[Gmail]/Sent Mail", Some(FolderRole::Sent)),
        ];
        let gmail = sync_plan(ProviderKind::Gmail, &folders).unwrap();
        assert_eq!(gmail.watch, "[Gmail]/All Mail");
        assert_eq!(gmail.folders, vec!["[Gmail]/All Mail"]);
        let generic = sync_plan(ProviderKind::Generic, &folders).unwrap();
        assert_eq!(generic.watch, "INBOX");
        assert_eq!(generic.folders, vec!["[Gmail]/Sent Mail", "INBOX"]);
        let hidden_all = sync_plan(ProviderKind::Gmail, &folders[..1]).unwrap();
        assert_eq!(hidden_all.folders, vec!["INBOX"]);
        assert_eq!(sync_plan(ProviderKind::Generic, &[]), None);
    }

    #[test]
    fn the_text_part_is_small_inline_plain_text_first() {
        let part = |path: &str, mime: &str, size: u32, disposition: Option<&str>| RemotePart {
            path: path.into(),
            mime_type: mime.into(),
            size,
            disposition: disposition.map(str::to_owned),
            file_name: None,
            encoding: "7bit".into(),
            charset: None,
        };
        let parts = vec![
            part("1", "text/plain", 10, Some("attachment")),
            part("2.1", "text/plain", 900, None),
            part("2.2", "text/html", 90, None),
        ];
        assert_eq!(text_part_to_fetch(&parts, 1_000).unwrap().path, "2.1");
        assert_eq!(text_part_to_fetch(&parts, 100).unwrap().path, "2.2");
        assert_eq!(text_part_to_fetch(&parts, 50), None);
    }
}
