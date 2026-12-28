//! What the mail server reports, and what a send needs: the data the
//! [`MailSession`](crate::ports::MailSession) and
//! [`MailTransport`](crate::ports::MailTransport) ports exchange (spec §4–5).

use std::fmt;

use crate::{CoreError, CoreResult, EmailAddress, Timestamp};

/// The SMTP envelope: who the server delivers to, independent of the
/// headers (spec §5). Built from the sending account and the local message's
/// recipients, so a retry after a restart sends to the same people.
///
/// `Debug` shows only the number of recipients.
#[derive(Clone, PartialEq, Eq)]
pub struct Envelope {
    from: EmailAddress,
    recipients: Vec<EmailAddress>,
}

impl Envelope {
    /// An envelope with each recipient once, in the given order.
    /// `Validation` if there is no recipient.
    pub fn new(
        from: EmailAddress,
        recipients: impl IntoIterator<Item = EmailAddress>,
    ) -> CoreResult<Self> {
        let mut unique: Vec<EmailAddress> = Vec::new();
        for recipient in recipients {
            if !unique.contains(&recipient) {
                unique.push(recipient);
            }
        }
        if unique.is_empty() {
            return Err(CoreError::Validation("a message needs a recipient".into()));
        }
        Ok(Self {
            from,
            recipients: unique,
        })
    }

    /// `MAIL FROM`: the sending account's address.
    #[must_use]
    pub fn from(&self) -> &EmailAddress {
        &self.from
    }

    /// `RCPT TO`, each address once.
    #[must_use]
    pub fn recipients(&self) -> &[EmailAddress] {
        &self.recipients
    }
}

impl fmt::Debug for Envelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Envelope")
            .field("recipients", &self.recipients.len())
            .finish_non_exhaustive()
    }
}

/// A folder's state on the server, from `STATUS` or `SELECT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderStatus {
    /// UIDVALIDITY: when it changes, every UID the client knows is void.
    pub uidvalidity: u32,
    /// The UID the next message will get.
    pub uid_next: u32,
    /// CONDSTORE `HIGHESTMODSEQ`; `None` when the server lacks CONDSTORE.
    pub highest_modseq: Option<u64>,
    /// Messages in the folder.
    pub messages: u32,
}

/// The system flags Pulse reads and sets (RFC 3501 §2.3.2). Keywords are
/// ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageFlags {
    /// `\Seen`.
    pub seen: bool,
    /// `\Answered`.
    pub answered: bool,
    /// `\Flagged`.
    pub flagged: bool,
    /// `\Deleted`.
    pub deleted: bool,
    /// `\Draft`.
    pub draft: bool,
}

/// One system flag, for [`FlagChange`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flag {
    /// `\Seen`.
    Seen,
    /// `\Answered`.
    Answered,
    /// `\Flagged`.
    Flagged,
    /// `\Deleted`.
    Deleted,
    /// `\Draft`.
    Draft,
}

/// Adds or removes one flag on messages (`UID STORE +FLAGS` / `-FLAGS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagChange {
    /// Set the flag.
    Add(Flag),
    /// Clear the flag.
    Remove(Flag),
}

/// The bytes of a fetched message.
#[derive(Clone, PartialEq, Eq)]
pub enum FetchedContent {
    /// The whole message (`BODY.PEEK[]`).
    Full(Vec<u8>),
    /// Only the header (`BODY.PEEK[HEADER]`) and the MIME structure
    /// (`BODYSTRUCTURE`): the message is larger than the fetch's size
    /// limit. The sync engine stores what the header gives, lists the
    /// parts, and fetches each one on demand with
    /// [`MailSession::fetch_part`](crate::ports::MailSession::fetch_part).
    HeaderOnly {
        /// The header, up to and including the blank line.
        header: Vec<u8>,
        /// The leaf parts, in order.
        parts: Vec<RemotePart>,
    },
}

/// One leaf MIME part of a message fetched as [`FetchedContent::HeaderOnly`],
/// as the server's `BODYSTRUCTURE` describes it. A `message/rfc822` part
/// is one leaf (the attached message as a whole).
///
/// `Debug` shows the path and size only: the type, name and charset are the
/// sender's text.
#[derive(Clone, PartialEq, Eq)]
pub struct RemotePart {
    /// The IMAP part number (`1`, `2.1`), for `fetch_part`.
    pub path: String,
    /// `type/subtype`, lower case.
    pub mime_type: String,
    /// The size of the still-encoded part in bytes.
    pub size: u32,
    /// `attachment` or `inline`, lower case; `None` without a
    /// `Content-Disposition`.
    pub disposition: Option<String>,
    /// The disposition's `filename` or the type's `name`, as sent: it may
    /// still be RFC 2047 or RFC 2231 encoded. Decode before display.
    pub file_name: Option<String>,
    /// The `Content-Transfer-Encoding`, lower case (`base64`, `7bit`).
    pub encoding: String,
    /// The `charset` parameter, if any.
    pub charset: Option<String>,
}

impl fmt::Debug for RemotePart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemotePart")
            .field("path", &self.path)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// A message the server sent as [`FetchedContent::HeaderOnly`], ready for
/// [`MimeCodec::parse_partial`](crate::ports::MimeCodec::parse_partial).
///
/// `Debug` shows sizes only.
#[derive(Clone, PartialEq, Eq)]
pub struct PartialMessage {
    /// The header, up to and including the blank line.
    pub header: Vec<u8>,
    /// The leaf parts, as the server listed them.
    pub parts: Vec<RemotePart>,
    /// The text part the sync engine fetched with `fetch_part`: its path
    /// in `parts` and its raw, still transfer-encoded body.
    pub text: Option<(String, Vec<u8>)>,
    /// The server's arrival time, used when the `Date` header is missing or
    /// in the future.
    pub fallback_date: Timestamp,
}

impl fmt::Debug for PartialMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PartialMessage")
            .field("header", &self.header.len())
            .field("parts", &self.parts)
            .field(
                "text",
                &self.text.as_ref().map(|(path, body)| (path, body.len())),
            )
            .finish_non_exhaustive()
    }
}

/// One message from [`MailSession::fetch_messages`](crate::ports::MailSession::fetch_messages).
///
/// `Debug` omits the content.
#[derive(Clone, PartialEq, Eq)]
pub struct FetchedMessage {
    /// The message's UID in the folder.
    pub uid: u32,
    /// Its flags.
    pub flags: MessageFlags,
    /// `INTERNALDATE`: when the server received it. The parser's fallback
    /// when the `Date` header is missing.
    pub internal_date: Option<Timestamp>,
    /// `RFC822.SIZE` in bytes; `u32::MAX` if the server did not send it
    /// (the message then comes as its header only).
    pub size: u32,
    /// The message or its header.
    pub content: FetchedContent,
}

/// Shows the kind and the length only: the bytes are mail.
impl fmt::Debug for FetchedContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full(bytes) => write!(f, "Full({} bytes)", bytes.len()),
            Self::HeaderOnly { header, parts } => write!(
                f,
                "HeaderOnly({} bytes, {} parts)",
                header.len(),
                parts.len()
            ),
        }
    }
}

impl fmt::Debug for FetchedMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchedMessage")
            .field("uid", &self.uid)
            .field("flags", &self.flags)
            .field("size", &self.size)
            .field("content", &self.content)
            .finish_non_exhaustive()
    }
}

/// The messages of one fetch, with the UIDVALIDITY they belong to: the
/// caller compares it with its cursor before storing anything (spec §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedBatch {
    /// The folder's UIDVALIDITY when the messages were fetched.
    pub uidvalidity: u32,
    /// The messages, lowest UID first. A UID of the range that is in
    /// neither `messages` nor `unavailable` is not in the folder.
    pub messages: Vec<FetchedMessage>,
    /// UIDs the server listed but whose body (or header) it did not send:
    /// expunged meanwhile, or omitted by a server in trouble. The caller
    /// records them to fetch again later, never skips them silently.
    pub unavailable: Vec<u32>,
    /// The highest UID of the range the batch covers: the range's end, or
    /// lower when [`FetchLimits::batch_bytes`] was used up. The caller
    /// continues from `through + 1`.
    pub through: u32,
}

/// How much one [`MailSession::fetch_messages`](crate::ports::MailSession::fetch_messages)
/// downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchLimits {
    /// A message larger than this comes as its header and part list
    /// ([`FetchedContent::HeaderOnly`]).
    pub message_bytes: u32,
    /// The whole bodies of one batch add up to at most this, by
    /// `RFC822.SIZE`, except that the first message always comes: the
    /// batch then ends early (see [`FetchedBatch::through`]).
    pub batch_bytes: u64,
}

impl FetchLimits {
    /// Only a per-message limit; the batch is never cut short.
    #[must_use]
    pub const fn per_message(message_bytes: u32) -> Self {
        Self {
            message_bytes,
            batch_bytes: u64::MAX,
        }
    }
}

/// UIDs and flags from [`MailSession::fetch_flags`](crate::ports::MailSession::fetch_flags).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlagBatch {
    /// The folder's UIDVALIDITY.
    pub uidvalidity: u32,
    /// `HIGHESTMODSEQ` after the fetch, to store in the cursor; `None`
    /// without CONDSTORE.
    pub highest_modseq: Option<u64>,
    /// `(uid, flags)`, lowest UID first.
    pub flags: Vec<(u32, MessageFlags)>,
}

/// UIDs from a search, with the UIDVALIDITY they belong to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UidSearch {
    /// The folder's UIDVALIDITY.
    pub uidvalidity: u32,
    /// The matching UIDs, lowest first.
    pub uids: Vec<u32>,
}

/// What the caller of [`MailSession::idle`](crate::ports::MailSession::idle)
/// has synced: the folder's UIDVALIDITY and UIDNEXT from the
/// `folder_status` its last sync pass used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleBaseline {
    /// UIDVALIDITY the caller synced.
    pub uidvalidity: u32,
    /// UIDNEXT the caller synced up to (exclusive).
    pub uid_next: u32,
}

/// Why [`MailSession::idle`](crate::ports::MailSession::idle) returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleOutcome {
    /// The server reported a change in the folder (new or expunged mail,
    /// flags): sync it.
    Changed,
    /// The wait ran out with no change; idle again (servers drop IDLE after
    /// about 30 minutes).
    TimedOut,
    /// The caller's `wake` was notified (sync now, shutdown).
    Woken,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::addr;

    #[test]
    fn envelope_needs_a_recipient_and_lists_each_once() {
        let from = addr("anna@pulse.example");
        assert!(matches!(
            Envelope::new(from.clone(), []),
            Err(CoreError::Validation(_))
        ));
        let envelope = Envelope::new(
            from,
            [
                addr("ben@pulse.example"),
                addr("cleo@pulse.example"),
                addr("ben@pulse.example"),
            ],
        )
        .unwrap();
        assert_eq!(
            envelope.recipients(),
            &[addr("ben@pulse.example"), addr("cleo@pulse.example")]
        );
    }

    #[test]
    fn debug_hides_addresses_and_content() {
        let envelope =
            Envelope::new(addr("anna@pulse.example"), [addr("ben@pulse.example")]).unwrap();
        let debug = format!("{envelope:?}");
        assert!(!debug.contains("pulse.example"), "{debug}");
        let message = FetchedMessage {
            uid: 7,
            flags: MessageFlags::default(),
            internal_date: None,
            size: 30,
            content: FetchedContent::Full(b"Subject: secret plans".to_vec()),
        };
        let debug = format!("{message:?}");
        assert!(
            !debug.contains("secret") && !debug.contains("83, 117"),
            "{debug}"
        );
        assert!(debug.contains("uid: 7"), "{debug}");
    }

    #[test]
    fn debug_hides_part_names_and_types() {
        let part = RemotePart {
            path: "2".into(),
            mime_type: "application/x-secret-plans".into(),
            size: 120,
            disposition: Some("attachment".into()),
            file_name: Some("secret plans.pdf".into()),
            encoding: "base64".into(),
            charset: Some("x-secret".into()),
        };
        let content = FetchedContent::HeaderOnly {
            header: b"Subject: secret".to_vec(),
            parts: vec![part.clone()],
        };
        for debug in [format!("{part:?}"), format!("{content:?}")] {
            assert!(!debug.contains("secret"), "{debug}");
        }
        assert!(format!("{part:?}").contains("size: 120"));
    }

    #[test]
    fn partial_message_debug_shows_sizes_only() {
        let partial = PartialMessage {
            header: b"Subject: secret plans".to_vec(),
            parts: Vec::new(),
            text: Some(("1".into(), b"secret body".to_vec())),
            fallback_date: Timestamp::from_millis(0),
        };
        let debug = format!("{partial:?}");
        assert!(!debug.contains("secret"), "{debug}");
        assert!(debug.contains("header: 21"), "{debug}");
    }
}
