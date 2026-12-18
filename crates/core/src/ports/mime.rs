//! Reading and writing MIME (RFC 5322, 2045–2049). Implemented by
//! `pulse-mime`.
//!
//! A port although it does no I/O: the sync engine and the outbox are
//! adapters too, and adapters never depend on each other (ENGINEERING §1).

use crate::model::{IncomingMessage, OutgoingMessage};
use crate::{CoreResult, Timestamp};

/// Parses received mail and builds outgoing mail.
///
/// Every method is CPU work on untrusted input that can take a long time
/// for a large message, so async callers always run it in
/// `tokio::task::spawn_blocking`, never on the async runtime's threads.
pub trait MimeCodec: Send + Sync {
    /// Parses a raw message. `fallback_date` is used when the `Date` header
    /// is missing or unreadable (the sync engine passes the server's
    /// arrival time). The result has `seen = false` and no location: the
    /// sync engine knows those, the message does not.
    ///
    /// `Protocol` if the bytes are not a message with a sender, or if they
    /// are larger than the codec's size limit (`pulse_mime::MAX_MESSAGE_BYTES`,
    /// 32 MiB). Both are permanent: parsing the same bytes again fails the
    /// same way. Deep nesting or many parts is not an error: what lies past
    /// the codec's structure limits stays one opaque part, and the rest of
    /// the message reads.
    fn parse(&self, raw: &[u8], fallback_date: Timestamp) -> CoreResult<IncomingMessage>;

    /// The decoded content of the attachment at `part_path` (an
    /// [`AttachmentMeta::part_path`](crate::model::AttachmentMeta), IMAP
    /// numbering) in a raw message. `NotFound` if there is no such part;
    /// `Protocol` if the bytes are not a message or are over the size limit,
    /// as in [`Self::parse`].
    fn attachment_content(&self, raw: &[u8], part_path: &str) -> CoreResult<Vec<u8>>;

    /// Builds the MIME bytes to send. The local copy is these bytes parsed
    /// back with [`Self::parse`], so the chat shows what recipients get.
    /// Line ends are CRLF only: the same bytes are sent and appended to
    /// Sent. `Validation` if the message cannot be sent as is (no
    /// recipients).
    fn build(&self, message: &OutgoingMessage) -> CoreResult<Vec<u8>>;
}
