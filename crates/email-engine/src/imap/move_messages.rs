//! Moving messages to another folder (`MailSession::move_messages`).

use async_imap::Session;
use async_imap::types::Uid;
use futures_util::TryStreamExt;
use pulse_core::model::{Flag, FlagChange};

use super::fetch;
use super::session::imap;
use super::uids::uid_list;
use super::{Stream, Watched};
use crate::EmailError;

/// What the server offers for a move, read from its capabilities.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct MoveSupport {
    /// `MOVE` (RFC 6851): one atomic command.
    pub(super) atomic: bool,
    /// `UIDPLUS` (RFC 4315): `UID EXPUNGE` removes exactly the given UIDs.
    pub(super) uidplus: bool,
}

/// Moves `uids` of the selected folder to `target`. Without MOVE: copy,
/// flag `\Deleted`, and with UIDPLUS expunge exactly those UIDs; a plain
/// `EXPUNGE` would also remove messages another client flagged, so
/// without UIDPLUS the originals stay flagged. A missing target
/// (`[TRYCREATE]`, `[NONEXISTENT]`) is `NoSuchFolder`, any other refusal
/// `Refused`, and nothing is flagged.
pub(super) async fn move_to<S: Stream>(
    session: &mut Session<Watched<S>>,
    uids: &[u32],
    target: &str,
    support: MoveSupport,
) -> Result<(), EmailError> {
    let set = uid_list(uids)?;
    if support.atomic {
        return session
            .uid_mv(&set, target)
            .await
            .map_err(|error| EmailError::from_move_refusal(&error));
    }
    session
        .uid_copy(&set, target)
        .await
        .map_err(|error| EmailError::from_move_refusal(&error))?;
    fetch::store(session, uids, FlagChange::Add(Flag::Deleted)).await?;
    if support.uidplus {
        session.get_mut().take_reply();
        let _: Vec<Uid> = session
            .uid_expunge(&set)
            .await
            .map_err(imap)?
            .try_collect()
            .await
            .map_err(imap)?;
        EmailError::check_reply(session.get_mut().take_reply())?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "move_messages_tests.rs"]
mod tests;
