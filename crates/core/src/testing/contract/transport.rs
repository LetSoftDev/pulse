//! [`MailTransport`] and [`MailSession`] contract.
//!
//! Cases share the accounts' mailboxes, also with each other when run in
//! parallel against one server: each works only with messages carrying its
//! own random Message-ID, and never assumes a folder is empty.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;

use crate::model::{
    Account, Credentials, Envelope, FetchLimits, FetchedContent, Flag, FlagChange, FolderRole,
    FolderStatus, IdleBaseline, IdleOutcome, RemotePart, SendOutcome,
};
use crate::ports::{MailSession, MailTransport, SendAttempt};
use crate::{CoreError, Timestamp};

/// What the cases need: a transport and two accounts on its server, each
/// with working credentials. The sender also has a folder named
/// [`TRASH`], which the move cases use as their target.
pub struct TransportFixture {
    /// The implementation under test.
    pub transport: Arc<dyn MailTransport>,
    /// The account that sends.
    pub sender: Account,
    /// Its credentials.
    pub sender_credentials: Credentials,
    /// The account that receives (its login is its address).
    pub recipient: Account,
    /// Its credentials.
    pub recipient_credentials: Credentials,
    /// Credentials the server refuses for `sender`.
    pub wrong_credentials: Credentials,
}

impl TransportFixture {
    async fn session(&self) -> Box<dyn MailSession> {
        self.transport
            .connect(&self.sender, &self.sender_credentials)
            .await
            .unwrap()
    }
}

/// A synthetic message (CRLF line ends, as on the wire) with a fresh
/// Message-ID, returned without brackets, and `padding` extra body bytes.
#[must_use]
pub fn test_message(padding: usize) -> (String, Vec<u8>) {
    let id = format!("{}@pulse.example", uuid::Uuid::new_v4());
    let mime = format!(
        "From: Anna <anna@pulse.example>\r\nTo: ben@pulse.example\r\nSubject: Contract\r\n\
         Date: Thu, 17 Dec 2026 10:00:00 +0000\r\nMessage-ID: <{id}>\r\n\
         MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello\r\n{}\r\n",
        "x".repeat(padding)
    );
    (id, mime.into_bytes())
}

/// A synthetic `multipart/mixed` message with a fresh Message-ID: a text
/// part and a PDF attachment of `padding` base64 bytes. Returns the
/// Message-ID and the bytes.
#[must_use]
pub fn test_multipart(padding: usize) -> (String, Vec<u8>) {
    let id = format!("{}@pulse.example", uuid::Uuid::new_v4());
    let mime = format!(
        "From: Anna <anna@pulse.example>\r\nTo: ben@pulse.example\r\nSubject: Parts\r\n\
         Date: Thu, 17 Dec 2026 10:00:00 +0000\r\nMessage-ID: <{id}>\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"pulse-b\"\r\n\r\n\
         --pulse-b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello\r\n\
         --pulse-b\r\nContent-Type: application/pdf; name=\"report.pdf\"\r\n\
         Content-Disposition: attachment; filename=\"report.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\nJVBERi0x{}\r\n\
         --pulse-b--\r\n",
        "A".repeat(padding)
    );
    (id, mime.into_bytes())
}

/// Appends a fresh message to INBOX and returns its Message-ID, UID and
/// the folder's UIDVALIDITY.
async fn appended(session: &mut dyn MailSession, padding: usize) -> (String, Vec<u8>, u32, u32) {
    let (id, mime) = test_message(padding);
    append_mime(session, id, mime).await
}

async fn append_mime(
    session: &mut dyn MailSession,
    id: String,
    mime: Vec<u8>,
) -> (String, Vec<u8>, u32, u32) {
    session.append("INBOX", &mime).await.unwrap();
    let uids = session.find_by_message_id("INBOX", &id).await.unwrap();
    assert_eq!(uids.len(), 1, "the appended message is found once");
    let status = session.folder_status("INBOX").await.unwrap();
    (id, mime, uids[0], status.uidvalidity)
}

/// Login works and the folder list has INBOX with its role.
pub async fn connect_and_list_folders(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let folders = session.list_folders().await.unwrap();
    let inbox = folders
        .iter()
        .find(|folder| folder.name == "INBOX")
        .expect("INBOX is listed");
    assert_eq!(inbox.role, Some(FolderRole::Inbox));
    crate::model::Folder::check_list(&folders).unwrap();
    session.logout().await.unwrap();
}

/// Refused credentials are `Auth`, for IMAP and for SMTP: an error, not a
/// send outcome.
pub async fn wrong_credentials_are_refused(fixture: &TransportFixture) {
    let result = fixture
        .transport
        .connect(&fixture.sender, &fixture.wrong_credentials)
        .await;
    assert!(
        matches!(result, Err(CoreError::Auth(_))),
        "{:?}",
        result.err()
    );
    let envelope = Envelope::new(
        fixture.sender.address.clone(),
        [fixture.recipient.address.clone()],
    )
    .unwrap();
    let (_, mime) = test_message(0);
    let outcome = fixture
        .transport
        .send(
            &fixture.sender,
            &fixture.wrong_credentials,
            &envelope,
            &mime,
            &attempt_at(&mime),
        )
        .await;
    assert!(matches!(outcome, Err(CoreError::Auth(_))), "{outcome:?}");
}

/// `check_sending` gets exactly as far as `send` before its message: it
/// signs in, and fails as `send` does.
pub async fn sending_is_checked_without_a_message(fixture: &TransportFixture) {
    let transport = &fixture.transport;
    let right = &fixture.sender_credentials;
    transport
        .check_sending(&fixture.sender, right)
        .await
        .unwrap();

    let refused = transport
        .check_sending(&fixture.sender, &fixture.wrong_credentials)
        .await;
    assert!(matches!(refused, Err(CoreError::Auth(_))), "{refused:?}");

    let mut unreachable = fixture.sender.clone();
    unreachable.smtp.host = "mail.pulse.invalid".into();
    let lost = transport.check_sending(&unreachable, right).await;
    assert!(matches!(lost, Err(CoreError::Network(_))), "{lost:?}");
}

/// A server that cannot be reached is `Network` (transient), for IMAP and
/// for SMTP. `.invalid` never resolves (RFC 2606).
pub async fn unreachable_server_is_a_network_error(fixture: &TransportFixture) {
    let mut account = fixture.sender.clone();
    account.imap.host = "mail.pulse.invalid".into();
    account.smtp.host = "mail.pulse.invalid".into();
    let result = fixture
        .transport
        .connect(&account, &fixture.sender_credentials)
        .await;
    assert!(
        result.as_ref().is_err_and(CoreError::is_transient),
        "{:?}",
        result.err()
    );
    let envelope = Envelope::new(
        fixture.sender.address.clone(),
        [fixture.recipient.address.clone()],
    )
    .unwrap();
    let (_, mime) = test_message(0);
    let outcome = fixture
        .transport
        .send(
            &account,
            &fixture.sender_credentials,
            &envelope,
            &mime,
            &attempt_at(&mime),
        )
        .await;
    assert!(outcome.is_err_and(|error| error.is_transient()));
}

/// An attempt stopped before the message is complete delivers nothing.
/// (One that is sent afterwards arrives alone, so the check need not wait
/// for a delivery that must not happen.)
pub async fn a_stopped_send_delivers_nothing(fixture: &TransportFixture) {
    let envelope = Envelope::new(
        fixture.sender.address.clone(),
        [fixture.recipient.address.clone()],
    )
    .unwrap();
    let (stopped_id, stopped) = test_message(0);
    let (sent_id, sent) = test_message(0);
    let stopped_attempt = attempt_at(&stopped);
    assert!(stopped_attempt.stop());
    for (mime, attempt, expected) in [
        (&stopped, stopped_attempt, SendOutcome::Stopped),
        (&sent, attempt_at(&sent), SendOutcome::Accepted),
    ] {
        let outcome = fixture
            .transport
            .send(
                &fixture.sender,
                &fixture.sender_credentials,
                &envelope,
                mime,
                &attempt,
            )
            .await
            .unwrap();
        assert_eq!(outcome, expected);
    }
    let mut inbox = fixture
        .transport
        .connect(&fixture.recipient, &fixture.recipient_credentials)
        .await
        .unwrap();
    // SMTP may accept a message a moment before IMAP shows it.
    let mut found = Vec::new();
    for _ in 0..50 {
        found = inbox.find_by_message_id("INBOX", &sent_id).await.unwrap();
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(found.len(), 1);
    let stopped = inbox.find_by_message_id("INBOX", &stopped_id).await;
    assert!(stopped.unwrap().is_empty());
}

/// An attempt at sending `mime`.
fn attempt_at(mime: &[u8]) -> SendAttempt {
    SendAttempt::new(mime.len() as u64)
}

/// An appended message comes back whole and `\Seen`, with its size.
/// Servers may re-serialize a message (GreenMail does), so the case checks
/// what survives that: the Message-ID, the body, and a size equal to the
/// bytes returned.
pub async fn appended_message_is_fetched_whole(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (id, _, uid, uidvalidity) = appended(&mut *session, 0).await;
    let batch = session
        .fetch_messages("INBOX", uid..=uid, FetchLimits::per_message(1024 * 1024))
        .await
        .unwrap();
    assert_eq!(batch.uidvalidity, uidvalidity);
    assert_eq!(batch.messages.len(), 1);
    let message = &batch.messages[0];
    assert_eq!(message.uid, uid);
    assert!(message.flags.seen);
    let FetchedContent::Full(bytes) = &message.content else {
        panic!("expected the whole message");
    };
    assert_eq!(message.size as usize, bytes.len());
    let text = String::from_utf8_lossy(bytes);
    assert!(text.contains(&id), "{text}");
    assert!(text.contains("\r\n\r\nHello\r\n"), "{text}");
}

/// A message over the size limit comes as its header only.
pub async fn large_message_comes_as_header_only(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (id, _, uid, _) = appended(&mut *session, 4096).await;
    let batch = session
        .fetch_messages("INBOX", uid..=uid, FetchLimits::per_message(1024))
        .await
        .unwrap();
    let FetchedContent::HeaderOnly { header, parts } = &batch.messages[0].content else {
        panic!("expected the header only");
    };
    let header = String::from_utf8_lossy(header);
    assert!(header.contains(&id), "{header}");
    assert!(header.ends_with("\r\n\r\n"), "{header}");
    assert!(!header.contains("Hello"), "{header}");
    assert_eq!(parts.len(), 1, "{parts:?}");
    assert_eq!(parts[0].path, "1");
    assert_eq!(parts[0].mime_type, "text/plain");
}

/// A large multipart message lists its parts, and each can be fetched on
/// its own.
pub async fn large_message_lists_its_parts(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (id, mime) = test_multipart(4096);
    let (_, _, uid, uidvalidity) = append_mime(&mut *session, id, mime).await;
    let batch = session
        .fetch_messages("INBOX", uid..=uid, FetchLimits::per_message(1024))
        .await
        .unwrap();
    let FetchedContent::HeaderOnly { parts, .. } = &batch.messages[0].content else {
        panic!("expected the header only");
    };
    let [text, pdf]: &[RemotePart; 2] = parts.as_slice().try_into().expect("two parts");
    assert_eq!(
        (text.path.as_str(), text.mime_type.as_str()),
        ("1", "text/plain")
    );
    assert_eq!(text.charset.as_deref(), Some("utf-8"));
    assert_eq!(
        (pdf.path.as_str(), pdf.mime_type.as_str()),
        ("2", "application/pdf")
    );
    assert_eq!(pdf.disposition.as_deref(), Some("attachment"));
    assert_eq!(pdf.file_name.as_deref(), Some("report.pdf"));
    assert_eq!(pdf.encoding, "base64");
    assert!(pdf.size > 4096, "{pdf:?}");
    let body = session
        .fetch_part("INBOX", uidvalidity, uid, "2")
        .await
        .unwrap();
    assert!(body.starts_with(b"JVBERi0x"), "{} bytes", body.len());
}

/// Flags are set and cleared, and `fetch_flags` reports them.
pub async fn flags_are_set_and_cleared(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (_, _, uid, uidvalidity) = appended(&mut *session, 0).await;
    session
        .store_flags("INBOX", uidvalidity, &[uid], FlagChange::Remove(Flag::Seen))
        .await
        .unwrap();
    session
        .store_flags("INBOX", uidvalidity, &[uid], FlagChange::Add(Flag::Flagged))
        .await
        .unwrap();
    let batch = session.fetch_flags("INBOX", uid..=uid, None).await.unwrap();
    assert_eq!(batch.flags.len(), 1);
    let (found, flags) = batch.flags[0];
    assert_eq!(found, uid);
    assert!(!flags.seen && flags.flagged, "{flags:?}");
    let empty = session
        .store_flags("INBOX", uidvalidity, &[], FlagChange::Add(Flag::Seen))
        .await;
    assert!(matches!(empty, Err(CoreError::Validation(_))));
}

/// The folder the sender has besides INBOX, for the move cases.
pub const TRASH: &str = "Trash";

/// Moved messages leave the folder and arrive in the target.
pub async fn moving_messages_takes_them_to_the_target(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (moved_id, _, moved, uidvalidity) = appended(&mut *session, 0).await;
    let (kept_id, _, kept, _) = appended(&mut *session, 0).await;
    session
        .move_messages("INBOX", uidvalidity, &[moved], TRASH)
        .await
        .unwrap();
    assert!(
        session
            .find_by_message_id("INBOX", &moved_id)
            .await
            .unwrap()
            .is_empty(),
        "the moved message left INBOX"
    );
    assert_eq!(
        session.find_by_message_id("INBOX", &kept_id).await.unwrap(),
        vec![kept]
    );
    assert_eq!(
        session
            .find_by_message_id(TRASH, &moved_id)
            .await
            .unwrap()
            .len(),
        1,
        "the moved message is in the target"
    );
    session.logout().await.unwrap();
}

/// A move checks its arguments and folders and moves nothing when one is
/// wrong.
pub async fn moving_checks_uidvalidity_and_the_target(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (id, _, uid, uidvalidity) = appended(&mut *session, 0).await;
    let stale = session
        .move_messages("INBOX", uidvalidity.wrapping_add(1), &[uid], TRASH)
        .await;
    assert!(matches!(stale, Err(CoreError::NotFound(_))), "{stale:?}");
    let missing = session
        .move_messages("INBOX", uidvalidity, &[uid], "No such folder")
        .await;
    assert!(
        matches!(missing, Err(CoreError::NotFound(_))),
        "{missing:?}"
    );
    let empty = session
        .move_messages("INBOX", uidvalidity, &[], TRASH)
        .await;
    assert!(matches!(empty, Err(CoreError::Validation(_))), "{empty:?}");
    let itself = session
        .move_messages("INBOX", uidvalidity, &[uid], "INBOX")
        .await;
    assert!(
        matches!(itself, Err(CoreError::Validation(_))),
        "{itself:?}"
    );
    assert_eq!(
        session.find_by_message_id("INBOX", &id).await.unwrap(),
        vec![uid],
        "nothing was moved"
    );
    session.logout().await.unwrap();
}

/// A stale UIDVALIDITY never touches a message: `NotFound`.
pub async fn stale_uidvalidity_is_not_found(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (_, _, uid, uidvalidity) = appended(&mut *session, 0).await;
    let stale = uidvalidity.wrapping_add(1);
    let result = session
        .store_flags("INBOX", stale, &[uid], FlagChange::Add(Flag::Flagged))
        .await;
    assert!(matches!(result, Err(CoreError::NotFound(_))), "{result:?}");
    let result = session.fetch_part("INBOX", stale, uid, "1").await;
    assert!(matches!(result, Err(CoreError::NotFound(_))), "{result:?}");
}

/// New mail moves UIDNEXT on; UIDVALIDITY stays.
pub async fn status_follows_new_mail(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let before = session.folder_status("INBOX").await.unwrap();
    appended(&mut *session, 0).await;
    let after = session.folder_status("INBOX").await.unwrap();
    assert_eq!(after.uidvalidity, before.uidvalidity);
    assert!(after.uid_next > before.uid_next);
    assert!(after.messages >= 1);
}

/// A range that starts past the newest UID is empty (IMAP answers `n:*`
/// with the newest message; the adapter must filter it out).
pub async fn range_past_the_newest_uid_is_empty(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    appended(&mut *session, 0).await;
    let status = session.folder_status("INBOX").await.unwrap();
    let start = status.uid_next.saturating_add(1_000_000);
    let batch = session
        .fetch_messages("INBOX", start..=u32::MAX, FetchLimits::per_message(1024))
        .await
        .unwrap();
    assert!(batch.messages.is_empty(), "{:?}", batch.messages);
    let flags = session
        .fetch_flags("INBOX", start..=u32::MAX, None)
        .await
        .unwrap();
    assert!(flags.flags.is_empty());
}

/// A range whose start is past its end is empty, not an error or a panic.
pub async fn reversed_range_is_empty(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (_, _, uid, _) = appended(&mut *session, 0).await;
    let (start, end) = (uid + 1, uid);
    let batch = session
        .fetch_messages("INBOX", start..=end, FetchLimits::per_message(1024))
        .await
        .unwrap();
    assert!(batch.messages.is_empty(), "{:?}", batch.messages);
    let flags = session
        .fetch_flags("INBOX", start..=end, None)
        .await
        .unwrap();
    assert!(flags.flags.is_empty());
}

/// An unknown Message-ID finds nothing; one with a line break is refused.
pub async fn message_id_search_misses_and_refuses(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (missing, _) = test_message(0);
    assert!(
        session
            .find_by_message_id("INBOX", &missing)
            .await
            .unwrap()
            .is_empty()
    );
    let injected = session
        .find_by_message_id("INBOX", "a@b\r\nA1 LOGOUT")
        .await;
    assert!(
        matches!(injected, Err(CoreError::Validation(_))),
        "{injected:?}"
    );
}

/// Messages received today are inside a window that starts in the past.
pub async fn uids_since_includes_new_mail(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let (_, _, uid, uidvalidity) = appended(&mut *session, 0).await;
    let found = session
        .uids_since("INBOX", Timestamp::from_millis(0))
        .await
        .unwrap();
    assert_eq!(found.uidvalidity, uidvalidity);
    assert!(found.uids.contains(&uid));
}

/// A missing folder is `NotFound`; the refusal leaves the session open
/// and usable.
pub async fn missing_folder_is_not_found(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let result = session
        .folder_status("Pulse contract: no such folder")
        .await;
    assert!(matches!(result, Err(CoreError::NotFound(_))), "{result:?}");
    assert!(!session.is_closed());
    session.folder_status("INBOX").await.unwrap();
}

/// Appending to a missing folder is `NotFound`, and nothing is created.
pub async fn append_to_missing_folder_is_not_found(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let folder = "Pulse contract: no such folder";
    let (_, mime) = test_message(0);
    let result = session.append(folder, &mime).await;
    assert!(matches!(result, Err(CoreError::NotFound(_))), "{result:?}");
    let status = session.folder_status(folder).await;
    assert!(matches!(status, Err(CoreError::NotFound(_))), "{status:?}");
}

/// A wake-up stored before the call ends IDLE at once, and the session
/// still works afterwards.
pub async fn idle_returns_when_woken(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let wake = Notify::new();
    wake.notify_one();
    let status = session.folder_status("INBOX").await.unwrap();
    let outcome = session
        .idle("INBOX", baseline(&status), Duration::from_secs(60), &wake)
        .await
        .unwrap();
    // Other cases append to the same INBOX in parallel; mail that arrived
    // since `folder_status` is reported first, also at once.
    assert!(
        matches!(outcome, IdleOutcome::Woken | IdleOutcome::Changed),
        "{outcome:?}"
    );
    session.folder_status("INBOX").await.unwrap();
}

/// Mail that arrived between the caller's `folder_status` and IDLE is
/// reported at once, not after `max_wait` (the sync engine would
/// otherwise leave it waiting for up to 29 minutes).
pub async fn idle_reports_mail_that_arrived_before_it(fixture: &TransportFixture) {
    let mut session = fixture.session().await;
    let status = session.folder_status("INBOX").await.unwrap();
    let mut other = fixture.session().await;
    appended(&mut *other, 0).await;
    let outcome = session
        .idle(
            "INBOX",
            baseline(&status),
            Duration::from_secs(20),
            &Notify::new(),
        )
        .await
        .unwrap();
    assert_eq!(outcome, IdleOutcome::Changed);
}

fn baseline(status: &FolderStatus) -> IdleBaseline {
    IdleBaseline {
        uidvalidity: status.uidvalidity,
        uid_next: status.uid_next,
    }
}

/// Sent mail is accepted and lands in the recipient's INBOX.
pub async fn sent_mail_is_delivered(fixture: &TransportFixture) {
    let (id, mime) = test_message(0);
    let envelope = Envelope::new(
        fixture.sender.address.clone(),
        [fixture.recipient.address.clone()],
    )
    .unwrap();
    let outcome = fixture
        .transport
        .send(
            &fixture.sender,
            &fixture.sender_credentials,
            &envelope,
            &mime,
            &attempt_at(&mime),
        )
        .await;
    assert_eq!(outcome.unwrap(), SendOutcome::Accepted);
    let mut inbox = fixture
        .transport
        .connect(&fixture.recipient, &fixture.recipient_credentials)
        .await
        .unwrap();
    let uids = inbox.find_by_message_id("INBOX", &id).await.unwrap();
    assert_eq!(uids.len(), 1, "delivered once");
}
