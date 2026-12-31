//! The folder an [`ImapSession`] has selected, and when it is selected
//! again.

use async_imap::types::Flag as ImapFlag;
use pulse_core::model::Flag;

use super::Stream;
use super::session::ImapSession;
use crate::EmailError;

/// The selected folder, as `SELECT` reported it.
#[derive(Clone)]
pub(super) struct Selected {
    pub(super) folder: String,
    pub(super) uidvalidity: u32,
    pub(super) uid_next: u32,
    pub(super) messages: u32,
    pub(super) highest_modseq: Option<u64>,
    /// The flags of `PERMANENTFLAGS`; empty if the server named none.
    pub(super) kept_flags: Vec<ImapFlag<'static>>,
}

const fn imap_flag(flag: Flag) -> ImapFlag<'static> {
    match flag {
        Flag::Seen => ImapFlag::Seen,
        Flag::Answered => ImapFlag::Answered,
        Flag::Flagged => ImapFlag::Flagged,
        Flag::Deleted => ImapFlag::Deleted,
        Flag::Draft => ImapFlag::Draft,
    }
}

impl Selected {
    /// `PERMANENTFLAGS` names flags, and `flag` is not one of them: the
    /// server would drop a change of it without a word (RFC 3501 §7.1).
    pub(super) fn loses(&self, flag: Flag) -> bool {
        !self.kept_flags.is_empty() && !self.kept_flags.contains(&imap_flag(flag))
    }
}

pub(super) fn folder_error(error: async_imap::error::Error) -> EmailError {
    EmailError::from_folder_refusal(&error)
}

/// `INBOX` is case-insensitive (RFC 3501 §5.1); every other name is kept.
pub(super) fn canonical(folder: &str) -> String {
    if folder.eq_ignore_ascii_case("INBOX") {
        "INBOX".to_owned()
    } else {
        folder.to_owned()
    }
}

/// async-imap ends `SELECT` and `STATUS` without an error when the
/// connection closes mid-answer: a missing UIDVALIDITY means exactly that,
/// since every server sends one.
pub(super) fn require_uidvalidity(mailbox: &async_imap::types::Mailbox) -> Result<u32, EmailError> {
    mailbox.uid_validity.ok_or(EmailError::ConnectionLost)
}

impl<S: Stream + 'static> ImapSession<S> {
    /// Selects `folder` unless it is selected already (or `fresh` asks for
    /// a new `SELECT`, for an up-to-date `HIGHESTMODSEQ`). A failed
    /// `SELECT` leaves no folder selected (RFC 3501 §6.3.1).
    pub(super) async fn select(
        &mut self,
        folder: &str,
        fresh: bool,
    ) -> Result<Selected, EmailError> {
        let folder = canonical(folder);
        if let Some(selected) = &self.selected
            && selected.folder == folder
            && !fresh
        {
            return Ok(selected.clone());
        }
        self.selected = None;
        let condstore = self.features.condstore;
        let name = folder.clone();
        let mailbox = self
            .call(async move |session| {
                let result = if condstore {
                    session.select_condstore(&name).await
                } else {
                    session.select(&name).await
                };
                let mailbox = result.map_err(folder_error)?;
                require_uidvalidity(&mailbox)?;
                Ok(mailbox)
            })
            .await?;
        let selected = Selected {
            folder,
            uidvalidity: require_uidvalidity(&mailbox)?,
            uid_next: mailbox.uid_next.unwrap_or(1),
            messages: mailbox.exists,
            highest_modseq: mailbox.highest_modseq,
            kept_flags: mailbox.permanent_flags,
        };
        self.selected = Some(selected.clone());
        Ok(selected)
    }

    /// Selects `folder` for a command about the message `uid`: again if
    /// the message is newer than the selection. A server need not know
    /// such a message in this session yet, and answers `OK` having done
    /// nothing: a download would find no message, a move would move none.
    pub(super) async fn select_for(
        &mut self,
        folder: &str,
        uid: u32,
    ) -> Result<Selected, EmailError> {
        let selected = self.select(folder, false).await?;
        if uid < selected.uid_next {
            return Ok(selected);
        }
        self.select(folder, true).await
    }

    /// [`Self::select_for`] the newest of `uids`, checking the folder's
    /// UIDVALIDITY.
    pub(super) async fn select_checked(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uids: &[u32],
    ) -> Result<(), EmailError> {
        let newest = uids.iter().copied().max().unwrap_or(0);
        if self.select_for(folder, newest).await?.uidvalidity == uidvalidity {
            Ok(())
        } else {
            Err(EmailError::UidValidityChanged)
        }
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::model::{FetchLimits, Flag, FlagChange};
    use pulse_core::ports::MailSession;

    use crate::imap::session::tests::{BARE, FULL, SELECT_INBOX, scripted};
    use crate::test_servers::ImapStep;

    /// `INBOX` with one message more than in `SELECT_INBOX`: UID 12.
    const SELECT_AGAIN: ImapStep = (
        "SELECT \"INBOX\"",
        "* 4 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n* OK [UIDNEXT 13] ok\r\n{tag} OK [READ-WRITE] done\r\n",
    );
    const FIVE: ImapStep = (
        "UID FETCH 5 (UID BODY.PEEK[1])",
        "* 1 FETCH (UID 5 BODY[1] {2}\r\nhi)\r\n{tag} OK done\r\n",
    );

    /// A server answers a command about mail that came after `SELECT` as if
    /// it did not exist, and calls that a success: the folder is selected
    /// again, once.
    #[tokio::test]
    async fn mail_newer_than_the_selection_is_found() {
        let (mut session, server) = scripted(
            BARE,
            vec![
                SELECT_INBOX,
                FIVE,
                SELECT_AGAIN,
                (
                    "UID FETCH 12:12 (UID FLAGS INTERNALDATE RFC822.SIZE)",
                    "* 4 FETCH (UID 12 FLAGS () RFC822.SIZE 2)\r\n{tag} OK done\r\n",
                ),
                (
                    "UID FETCH 12 (UID BODY.PEEK[])",
                    "* 4 FETCH (UID 12 BODY[] {2}\r\nhi)\r\n{tag} OK done\r\n",
                ),
                (
                    "UID FETCH 12 (UID BODY.PEEK[1])",
                    "* 4 FETCH (UID 12 BODY[1] {2}\r\nhi)\r\n{tag} OK done\r\n",
                ),
            ],
            None,
        )
        .await;
        session.fetch_part("INBOX", 7, 5, "1").await.unwrap();
        let limits = FetchLimits::per_message(1000);
        let batch = session.fetch_messages("INBOX", 12..=12, limits).await;
        assert_eq!(batch.unwrap().messages.len(), 1);
        session.fetch_part("INBOX", 7, 12, "1").await.unwrap();
        server.await.unwrap();
    }

    /// Moving or marking such a message would change nothing and succeed.
    #[tokio::test]
    async fn mail_newer_than_the_selection_is_moved_and_marked() {
        const MOVES: &str = "* CAPABILITY IMAP4rev1 MOVE\r\n{tag} OK done\r\n";
        for moving in [true, false] {
            let command = if moving {
                ("UID MOVE 5,12 \"Trash\"", "{tag} OK done\r\n")
            } else {
                ("UID STORE 5,12 +FLAGS.SILENT (\\Seen)", "{tag} OK done\r\n")
            };
            let steps = vec![SELECT_INBOX, FIVE, SELECT_AGAIN, command];
            let (mut session, server) = scripted(MOVES, steps, None).await;
            session.fetch_part("INBOX", 7, 5, "1").await.unwrap();
            let uids = [5, 12];
            if moving {
                session.move_messages("INBOX", 7, &uids, "Trash").await
            } else {
                let seen = FlagChange::Add(Flag::Seen);
                session.store_flags("INBOX", 7, &uids, seen).await
            }
            .unwrap();
            server.await.unwrap();
        }
    }

    /// Whether a message is there is asked of the folder as it is now.
    #[tokio::test]
    async fn a_message_is_looked_up_in_the_folder_as_it_is_now() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                FIVE,
                SELECT_AGAIN,
                (
                    "UID SEARCH HEADER Message-ID \"<a@pulse.example>\"",
                    "* SEARCH 12\r\n{tag} OK done\r\n",
                ),
            ],
            None,
        )
        .await;
        session.fetch_part("INBOX", 7, 5, "1").await.unwrap();
        let found = session.find_by_message_id("INBOX", "a@pulse.example").await;
        assert_eq!(found.unwrap(), vec![12]);
        server.await.unwrap();
    }
}
