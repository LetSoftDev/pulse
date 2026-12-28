//! `APPEND`, with its refusals classified.

use async_imap::Session;
use async_imap::types::Name;
use futures_util::TryStreamExt;

use super::selected::canonical;
use super::session::imap;
use super::uids::quote;
use super::{Stream, Watched};
use crate::EmailError;

/// Appends `mime` to `folder` with `\Seen`. A missing folder is
/// `NoSuchFolder`, as the port says.
pub(super) async fn append<S: Stream>(
    session: &mut Session<Watched<S>>,
    folder: &str,
    mime: &[u8],
) -> Result<(), EmailError> {
    match session.append(folder, Some("(\\Seen)"), None, mime).await {
        Ok(()) => Ok(()),
        // The server refused before taking the message, and async-imap
        // drops that reply: ask whether the folder exists instead.
        Err(async_imap::error::Error::Append) => Err(if exists(session, folder).await? {
            EmailError::Refused
        } else {
            EmailError::NoSuchFolder
        }),
        Err(error) => Err(EmailError::from_append_refusal(&error)),
    }
}

/// Whether `LIST` names exactly `folder` (its name may hold wildcards, so
/// the pattern can match others too).
async fn exists<S: Stream>(
    session: &mut Session<Watched<S>>,
    folder: &str,
) -> Result<bool, EmailError> {
    session.get_mut().take_reply();
    let names: Vec<Name> = session
        .list(Some(""), Some(&quote(folder)?))
        .await
        .map_err(imap)?
        .try_collect()
        .await
        .map_err(imap)?;
    EmailError::check_reply(session.get_mut().take_reply())?;
    Ok(names.iter().any(|name| canonical(name.name()) == folder))
}

#[cfg(test)]
mod tests {
    use pulse_core::CoreError;
    use pulse_core::ports::MailSession;

    use crate::imap::session::tests::{FULL, scripted};

    /// Appends `mime` to "Sent" against a server answering `steps`.
    async fn append(steps: Vec<(&'static str, &'static str)>) -> Result<(), CoreError> {
        let (mut session, server) = scripted(FULL, steps, None).await;
        let result = session.append("Sent", b"Subject: x").await;
        server.abort();
        result
    }

    const APPEND: &str = "APPEND \"Sent\" (\\Seen) {10}";

    /// The port says `NotFound` for a missing folder, as the fake does:
    /// RFC 3501 has the server answer `[TRYCREATE]`, RFC 5530 servers
    /// `[NONEXISTENT]`, and some no code at all.
    #[tokio::test]
    async fn append_to_a_missing_folder_is_not_found() {
        for reply in [
            "{tag} NO [TRYCREATE] No such mailbox\r\n",
            "{tag} NO [NONEXISTENT] No such mailbox\r\n",
            "{tag} NO No such mailbox\r\n",
        ] {
            let error = append(vec![(APPEND, reply)]).await.unwrap_err();
            assert!(
                matches!(error, CoreError::NotFound(_)),
                "{reply}: {error:?}"
            );
        }
    }

    /// A refusal before the message is sent loses its text in async-imap,
    /// so the folder's existence is asked with `LIST`.
    #[tokio::test]
    async fn a_refusal_before_the_message_is_told_apart_by_list() {
        let missing = append(vec![
            (APPEND, "{now}{tag} NO [TRYCREATE] No such mailbox\r\n"),
            ("LIST \"\" \"Sent\"", "{tag} OK done\r\n"),
        ])
        .await
        .unwrap_err();
        assert!(matches!(missing, CoreError::NotFound(_)), "{missing:?}");
        let refused = append(vec![
            (APPEND, "{now}{tag} NO [OVERQUOTA] Full\r\n"),
            (
                "LIST \"\" \"Sent\"",
                "* LIST () \"/\" \"Sent\"\r\n{tag} OK done\r\n",
            ),
        ])
        .await
        .unwrap_err();
        assert!(matches!(refused, CoreError::Protocol(_)), "{refused:?}");
    }

    #[tokio::test]
    async fn other_refusals_are_refused_or_busy() {
        let full = append(vec![(APPEND, "{tag} NO [OVERQUOTA] Full\r\n")])
            .await
            .unwrap_err();
        assert!(matches!(full, CoreError::Protocol(_)), "{full:?}");
        let busy = append(vec![(APPEND, "{tag} NO [INUSE] Later\r\n")])
            .await
            .unwrap_err();
        assert!(matches!(busy, CoreError::Network(_)), "{busy:?}");
    }
}
