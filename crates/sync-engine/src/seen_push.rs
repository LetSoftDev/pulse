//! Pushing the read marks made in Pulse to the server (`\Seen`). The
//! marks wait in the store (`SyncStateRepo::seen_to_push`), so one made
//! offline or just before a quit is pushed by a later pass.

use pulse_core::model::{Flag, FlagChange, MessageLocation};
use pulse_core::{AccountId, CoreError, CoreResult};

use crate::SyncContext;
use crate::connection::Connection;

/// UIDs per `UID STORE`, so a large backlog never builds one huge command.
const PUSH_CHUNK: usize = 500;

/// Pushes the queued read marks of `account`, grouped by folder and
/// UIDVALIDITY, at most [`PUSH_CHUNK`] UIDs per command. A group that is
/// gone (`NotFound`: the folder or its UIDVALIDITY changed) or refused
/// (`Protocol`: a read-only folder) is cleared too, so it is never
/// retried forever; `Network`, `Auth` and storage errors end the pass
/// like any sync error, and the marks stay queued.
pub(crate) async fn push_seen(
    conn: &mut Connection,
    ctx: &SyncContext,
    account: AccountId,
) -> CoreResult<()> {
    let queued = ctx.store.seen_to_push(account).await?;
    for group in groups(&queued) {
        let uids: Vec<u32> = group.iter().map(|location| location.uid).collect();
        let (folder, uidvalidity) = (&group[0].folder, group[0].uidvalidity);
        let result = match conn.session().await {
            Ok(session) => {
                session
                    .store_flags(folder, uidvalidity, &uids, FlagChange::Add(Flag::Seen))
                    .await
            }
            Err(error) => Err(error),
        };
        match conn.after(result) {
            Ok(()) => {}
            Err(error @ (CoreError::NotFound(_) | CoreError::Protocol(_))) => {
                tracing::debug!(?account, ?error, "read marks dropped");
            }
            Err(error) => return Err(error),
        }
        ctx.store.seen_pushed(account, group).await?;
    }
    Ok(())
}

/// `queued` (sorted by folder, UIDVALIDITY, UID) cut into runs of one
/// folder and UIDVALIDITY, each at most [`PUSH_CHUNK`] long.
fn groups(queued: &[MessageLocation]) -> Vec<&[MessageLocation]> {
    let mut groups = Vec::new();
    let mut rest = queued;
    while let Some(first) = rest.first() {
        let same = rest
            .iter()
            .take(PUSH_CHUNK)
            .take_while(|l| l.folder == first.folder && l.uidvalidity == first.uidvalidity)
            .count();
        let (group, tail) = rest.split_at(same);
        groups.push(group);
        rest = tail;
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(folder: &str, uidvalidity: u32, uid: u32) -> MessageLocation {
        MessageLocation {
            folder: folder.into(),
            uidvalidity,
            uid,
        }
    }

    #[test]
    fn groups_split_by_folder_uidvalidity_and_size() {
        let mut queued = vec![at("Archive", 1, 1), at("INBOX", 1, 1), at("INBOX", 2, 1)];
        queued.extend((1..=u32::try_from(PUSH_CHUNK).unwrap() + 1).map(|uid| at("Sent", 1, uid)));

        let sizes: Vec<usize> = groups(&queued).iter().map(|group| group.len()).collect();

        assert_eq!(sizes, vec![1, 1, 1, PUSH_CHUNK, 1]);
    }
}
