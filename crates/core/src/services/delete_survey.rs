//! Where the messages of a conversation are on the server right now, for
//! deleting it: what Pulse stored may be out of date.

use std::collections::{BTreeSet, HashMap};

use super::Located;
use crate::model::{Account, Folder, FolderRole, MessageLocation};
use crate::ports::{MailSessions, on_session};
use crate::rules::{is_fallback_message_id, sync_plan, with_fallback_roles};
use crate::{CoreError, CoreResult, MessageId};

/// How many messages one session task looks up: one search each in one or
/// two folders, well within the time a task may take also on a slow server.
const LOOKUPS: usize = 50;

/// The server's folders as they are now.
pub(super) struct Survey {
    /// The Trash folder.
    pub(super) trash: String,
    /// The folders Pulse syncs: where a copy it does not know may be.
    synced: Vec<String>,
    /// The Sent folder, if it is synced (Gmail's is not: All Mail has it).
    sent: Option<String>,
    /// UIDVALIDITY of the synced folders and of those asked for.
    uidvalidity: HashMap<String, u32>,
}

impl Survey {
    /// Asks the server about its folders and the state of those `located`
    /// names. `Validation` without a Trash.
    pub(super) async fn take(
        sessions: &dyn MailSessions,
        account: &Account,
        located: &[Located],
    ) -> CoreResult<Self> {
        let provider = account.provider;
        let known: BTreeSet<String> = located
            .iter()
            .flat_map(|message| &message.locations)
            .map(|location| location.folder.clone())
            .collect();
        on_session(sessions, account.id, move |session| {
            Box::pin(async move {
                let folders = with_fallback_roles(session.list_folders().await?);
                let trash = trash_of(&folders)?;
                let sent = folders
                    .iter()
                    .find(|folder| folder.role == Some(FolderRole::Sent))
                    .map(|folder| folder.name.clone());
                let plan = sync_plan(provider, &folders)
                    .ok_or_else(|| CoreError::Protocol("the server lists no INBOX".into()))?;
                let mut uidvalidity = HashMap::new();
                for folder in folders.into_iter().map(|folder| folder.name) {
                    if known.contains(&folder) || plan.folders.contains(&folder) {
                        let status = session.folder_status(&folder).await?;
                        uidvalidity.insert(folder, status.uidvalidity);
                    }
                }
                Ok(Self {
                    trash,
                    sent: sent.filter(|sent| plan.folders.contains(sent)),
                    synced: plan.folders,
                    uidvalidity,
                })
            })
        })
        .await
    }

    /// Drops the locations the server no longer has: their folder is gone,
    /// or was numbered anew. They can never be moved.
    pub(super) fn drop_stale(&self, message: &mut Located) {
        message.locations.retain(|location| {
            self.uidvalidity.get(&location.folder) == Some(&location.uidvalidity)
        });
    }

    /// Whether the user's own message has no known copy in Sent: sync may
    /// not have seen it there yet, also when it knows the copy in INBOX
    /// (mail to oneself).
    pub(super) fn lacks_sent_copy(&self, message: &Located) -> bool {
        self.sent
            .as_ref()
            .is_some_and(|sent| message.locations.iter().all(|l| l.folder != *sent))
    }

    /// Looks up messages by Message-ID in the synced folders: a message
    /// just sent is in Sent before sync has seen it there, and a folder
    /// numbered anew holds messages Pulse knows by their old numbers. Mail
    /// without a usable Message-ID cannot be found.
    pub(super) async fn find(
        &self,
        sessions: &dyn MailSessions,
        account: &Account,
        wanted: &[(MessageId, String)],
    ) -> CoreResult<Vec<(MessageId, MessageLocation)>> {
        let mut found = Vec::new();
        for wanted in wanted.chunks(LOOKUPS) {
            let wanted: Vec<(MessageId, String)> = wanted
                .iter()
                .filter(|(_, header)| is_searchable(header))
                .cloned()
                .collect();
            let folders: Vec<(String, u32)> = self
                .synced
                .iter()
                .filter_map(|name| Some((name.clone(), *self.uidvalidity.get(name)?)))
                .collect();
            let batch = on_session(sessions, account.id, move |session| {
                Box::pin(async move {
                    let mut found = Vec::new();
                    for (folder, uidvalidity) in folders {
                        for (id, header) in &wanted {
                            for uid in session.find_by_message_id(&folder, header).await? {
                                let folder = folder.clone();
                                let location = MessageLocation {
                                    folder,
                                    uidvalidity,
                                    uid,
                                };
                                found.push((*id, location));
                            }
                        }
                    }
                    Ok(found)
                })
            })
            .await?;
            found.extend(batch);
        }
        Ok(found)
    }
}

/// Whether a server can find `message_id`: Pulse did not make it up, and
/// it fits in a search.
fn is_searchable(message_id: &str) -> bool {
    !is_fallback_message_id(message_id) && message_id.chars().all(|c| c.is_ascii_graphic())
}

/// The Trash among `folders`, by SPECIAL-USE or the fallback names;
/// `Validation` without one (U6: never a permanent delete).
pub(super) fn trash_of(folders: &[Folder]) -> CoreResult<String> {
    folders
        .iter()
        .find(|folder| folder.role == Some(FolderRole::Trash))
        .map(|folder| folder.name.clone())
        .ok_or_else(|| {
            CoreError::Validation("this account has no Trash folder on the server".into())
        })
}
