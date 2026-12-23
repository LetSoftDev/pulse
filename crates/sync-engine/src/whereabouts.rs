//! Where on the server a message is that left its folder (ADR 0019).

use std::collections::HashMap;

use pulse_core::model::{Folder, FolderRole, MessageLocation, ProviderKind};
use pulse_core::rules::is_searchable_message_id;
use pulse_core::{CoreError, CoreResult};

use crate::connection::Connection;

/// Where a message is.
pub(crate) enum Place {
    /// Deleted: only in Trash or Junk, or nowhere.
    Gone,
    /// In a folder that keeps mail.
    At(MessageLocation),
    /// The server did not tell.
    Unsure,
}

/// The answers of a set of folders.
pub(crate) struct Whereabouts {
    /// By Message-ID: one place where the message is.
    places: HashMap<String, MessageLocation>,
    /// Every folder answered.
    complete: bool,
}

impl Whereabouts {
    /// Looks for the messages with Message-IDs `headers` in every folder;
    /// the answers are in that order. `known` is a message that is on the
    /// server, and its folder.
    ///
    /// A copy outside Trash and Junk always wins. Without one, the message
    /// counts as deleted if it is in Trash or Junk, or if it is nowhere and
    /// that can be trusted: every folder answered, and the same search
    /// finds the `known` message.
    pub(crate) async fn ask(
        conn: &mut Connection,
        folders: &[Folder],
        headers: &[&str],
        known: Option<(String, String)>,
    ) -> CoreResult<Vec<Place>> {
        if headers.is_empty() {
            return Ok(Vec::new());
        }
        let gmail = conn.account().provider == ProviderKind::Gmail;
        let all = folders.iter().find(|f| f.role == Some(FolderRole::All));
        let (discarding, keeping): (Vec<&Folder>, Vec<&Folder>) = folders
            .iter()
            .partition(|f| matches!(f.role, Some(FolderRole::Trash | FolderRole::Junk)));
        // Gmail's other folders are labels on what All Mail holds.
        let keeping = all.filter(|_| gmail).map_or(keeping, |all| vec![all]);

        let kept = Self::search(conn, &keeping, headers).await?;
        let lost: Vec<&str> = headers
            .iter()
            .filter(|header| !kept.places.contains_key(**header))
            .copied()
            .collect();
        let discarded = Self::search(conn, &discarding, &lost).await?;
        // Gmail can hide older mail from IMAP ("Limit IMAP folders"), so
        // there nowhere proves nothing.
        let nowhere_is_gone =
            !gmail && kept.complete && !lost.is_empty() && finds(conn, folders, known).await?;
        Ok(headers
            .iter()
            .map(|header| match kept.places.get(*header) {
                Some(place) => Place::At(place.clone()),
                None if nowhere_is_gone || discarded.places.contains_key(*header) => Place::Gone,
                None => Place::Unsure,
            })
            .collect())
    }

    /// Asks each folder for each message not found yet, a folder at a time:
    /// the server opens it once.
    async fn search(
        conn: &mut Connection,
        folders: &[&Folder],
        headers: &[&str],
    ) -> CoreResult<Self> {
        let mut found = Self {
            places: HashMap::new(),
            complete: true,
        };
        for folder in folders {
            for header in headers {
                if found.places.contains_key(*header) {
                    continue;
                }
                let Some(uid) = answer(conn, folder, header).await? else {
                    found.complete = false;
                    break;
                };
                let Some(uid) = uid else { continue };
                let result = conn.session().await?.folder_status(&folder.name).await;
                let place = MessageLocation {
                    folder: folder.name.clone(),
                    uidvalidity: conn.after(result)?.uidvalidity,
                    uid,
                };
                found.places.insert((*header).to_owned(), place);
            }
        }
        Ok(found)
    }
}

/// The newest UID of the message in `folder`; outer `None` if the folder
/// does not answer. An error that ended the session is passed on.
async fn answer(
    conn: &mut Connection,
    folder: &Folder,
    header: &str,
) -> CoreResult<Option<Option<u32>>> {
    let session = conn.session().await?;
    let result = session.find_by_message_id(&folder.name, header).await;
    match conn.after(result) {
        Ok(uids) => Ok(Some(uids.into_iter().max())),
        Err(CoreError::NotFound(_) | CoreError::Protocol(_)) if conn.is_open() => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether the server's search finds the message that is known to be there.
async fn finds(
    conn: &mut Connection,
    folders: &[Folder],
    known: Option<(String, String)>,
) -> CoreResult<bool> {
    let Some((name, header)) = known else {
        return Ok(false);
    };
    let Some(folder) = folders.iter().find(|folder| folder.name == name) else {
        return Ok(false);
    };
    if !is_searchable_message_id(&header) {
        return Ok(false);
    }
    Ok(answer(conn, folder, &header).await?.flatten().is_some())
}
