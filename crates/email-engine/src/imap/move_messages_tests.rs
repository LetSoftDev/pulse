//! Moving messages against the scripted IMAP server: each capability
//! takes its own path, and nothing but the given UIDs is ever expunged.

use pulse_core::CoreError;
use pulse_core::ports::MailSession;

use crate::imap::session::tests::{BARE, SELECT_INBOX, scripted};
use crate::test_servers::ImapStep;

const MOVE: &str = "* CAPABILITY IMAP4rev1 MOVE UIDPLUS\r\n{tag} OK done\r\n";
const UIDPLUS: &str = "* CAPABILITY IMAP4rev1 UIDPLUS\r\n{tag} OK done\r\n";

/// A command after the move (on a folder that is not selected, so it is
/// a STATUS): the script fails if the session sends anything else first.
const STATUS: ImapStep = (
    "STATUS \"Trash\"",
    "* STATUS \"Trash\" (MESSAGES 1 UIDNEXT 12 UIDVALIDITY 7)\r\n{tag} OK done\r\n",
);

/// Moves UIDs 4 and 7 of INBOX (UIDVALIDITY 7) to Trash against a server
/// with `capabilities` answering `steps`, then asks for Trash's status;
/// returns the commands the server received after logging in.
async fn moved(capabilities: &'static str, steps: Vec<ImapStep>) -> Vec<String> {
    let mut script = vec![SELECT_INBOX];
    script.extend(steps);
    script.push(STATUS);
    let (mut session, server) = scripted(capabilities, script, None).await;
    session
        .move_messages("INBOX", 7, &[4, 7], "Trash")
        .await
        .unwrap();
    session.folder_status("Trash").await.unwrap();
    server.await.unwrap().split_off(3)
}

#[tokio::test]
async fn move_uses_uid_move_when_the_server_has_it() {
    let commands = moved(MOVE, vec![("UID MOVE 4,7 \"Trash\"", "{tag} OK done\r\n")]).await;
    assert_eq!(commands[1], "UID MOVE 4,7 \"Trash\"");
    assert_eq!(commands.len(), 3, "{commands:?}");
}

#[tokio::test]
async fn without_move_it_copies_flags_and_expunges_only_those_uids() {
    let commands = moved(
        UIDPLUS,
        vec![
            ("UID COPY 4,7 \"Trash\"", "{tag} OK done\r\n"),
            (
                "UID STORE 4,7 +FLAGS.SILENT (\\Deleted)",
                "{tag} OK done\r\n",
            ),
            (
                "UID EXPUNGE 4,7",
                "* 2 EXPUNGE\r\n* 2 EXPUNGE\r\n{tag} OK done\r\n",
            ),
        ],
    )
    .await;
    assert_eq!(
        commands[1..4],
        [
            "UID COPY 4,7 \"Trash\"",
            "UID STORE 4,7 +FLAGS.SILENT (\\Deleted)",
            "UID EXPUNGE 4,7",
        ]
    );
}

/// A plain EXPUNGE would also remove what another client flagged: without
/// UIDPLUS the originals stay flagged, and the next command is STATUS.
#[tokio::test]
async fn without_uidplus_the_originals_are_only_flagged() {
    let commands = moved(
        BARE,
        vec![
            ("UID COPY 4,7 \"Trash\"", "{tag} OK done\r\n"),
            (
                "UID STORE 4,7 +FLAGS.SILENT (\\Deleted)",
                "{tag} OK done\r\n",
            ),
        ],
    )
    .await;
    assert!(
        commands.iter().all(|command| !command.contains("EXPUNGE")),
        "{commands:?}"
    );
}

#[tokio::test]
async fn a_missing_target_is_not_found_and_the_session_stays_open() {
    let (mut session, server) = scripted(
        MOVE,
        vec![
            SELECT_INBOX,
            (
                "UID MOVE 4 \"Gone\"",
                "{tag} NO [TRYCREATE] no such mailbox\r\n",
            ),
            STATUS,
        ],
        None,
    )
    .await;
    let error = session
        .move_messages("INBOX", 7, &[4], "Gone")
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::NotFound(_)), "{error:?}");
    assert!(!format!("{error:?}").contains("Gone"), "{error:?}");
    session.folder_status("Trash").await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn a_refused_copy_is_not_found_without_touching_the_originals() {
    let (mut session, server) = scripted(
        UIDPLUS,
        vec![
            SELECT_INBOX,
            (
                "UID COPY 4 \"Gone\"",
                "{tag} NO [TRYCREATE] no such mailbox\r\n",
            ),
            STATUS,
        ],
        None,
    )
    .await;
    let error = session
        .move_messages("INBOX", 7, &[4], "Gone")
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::NotFound(_)), "{error:?}");
    session.folder_status("Trash").await.unwrap();
    server.await.unwrap();
}

/// A `NO` without a code says nothing about the folder (a quota, a
/// read-only source, a server policy): only `[TRYCREATE]` or
/// `[NONEXISTENT]` mean the target is missing.
#[tokio::test]
async fn a_codeless_refusal_of_move_is_a_refusal_not_a_missing_folder() {
    let (mut session, server) = scripted(
        MOVE,
        vec![
            SELECT_INBOX,
            ("UID MOVE 4 \"Trash\"", "{tag} NO move not allowed\r\n"),
            STATUS,
        ],
        None,
    )
    .await;
    let error = session
        .move_messages("INBOX", 7, &[4], "Trash")
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::Protocol(_)), "{error:?}");
    session.folder_status("Trash").await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn a_codeless_refusal_of_copy_is_a_refusal_and_touches_nothing() {
    let (mut session, server) = scripted(
        UIDPLUS,
        vec![
            SELECT_INBOX,
            ("UID COPY 4 \"Trash\"", "{tag} NO over quota\r\n"),
            STATUS,
        ],
        None,
    )
    .await;
    let error = session
        .move_messages("INBOX", 7, &[4], "Trash")
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::Protocol(_)), "{error:?}");
    session.folder_status("Trash").await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn a_nonexistent_target_is_not_found() {
    let (mut session, server) = scripted(
        MOVE,
        vec![
            SELECT_INBOX,
            (
                "UID MOVE 4 \"Gone\"",
                "{tag} NO [NONEXISTENT] no such mailbox\r\n",
            ),
            STATUS,
        ],
        None,
    )
    .await;
    let error = session
        .move_messages("INBOX", 7, &[4], "Gone")
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::NotFound(_)), "{error:?}");
    session.folder_status("Trash").await.unwrap();
    server.await.unwrap();
}
