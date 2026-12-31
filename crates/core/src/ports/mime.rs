//! Reading and writing MIME (RFC 5322, 2045–2049). Implemented by
//! `pulse-mime`.
//!
//! A port although it does no I/O: the sync engine and the outbox are
//! adapters too, and adapters never depend on each other (ENGINEERING §1).

use async_trait::async_trait;

use crate::model::{
    CleanHtml, DecryptedContent, EmbeddedImages, IncomingMessage, Invitation, OutgoingMessage,
    PartialMessage, PhotoPreview, RemoteImages, UnsubscribeHeaders,
};
use crate::{CoreResult, Timestamp};

/// Parses received mail and builds outgoing mail.
///
/// Every method is CPU work on untrusted input that can take a long time
/// for a large message. The methods are `async` so that the adapter, not
/// each caller, moves that work off the async threads
/// (`tokio::task::spawn_blocking` in `pulse-mime`); this is also why the
/// arguments are owned. A panic inside the adapter is reported as
/// `Protocol`: the same bytes would panic again.
#[async_trait]
pub trait MimeCodec: Send + Sync {
    /// Parses a raw message. `fallback_date` is used when the `Date` header
    /// is missing or unreadable (the sync engine passes the server's
    /// arrival time). The result has `seen = false` and no location: the
    /// sync engine knows those, the message does not.
    ///
    /// `Protocol` if the bytes are not a message with a sender, or if they
    /// are larger than the codec's size limit (`pulse_mime::MAX_MESSAGE_BYTES`,
    /// 32 MiB). Both are permanent: parsing the same bytes again fails the
    /// same way.
    async fn parse(&self, raw: Vec<u8>, fallback_date: Timestamp) -> CoreResult<IncomingMessage>;

    /// Parses a message the server sent as its header and part list only
    /// (too large to fetch whole), plus the raw body of its text part when
    /// the sync engine fetched one. The result has `partial = true`; its
    /// attachments are the other parts, with the server's part numbers and
    /// sizes. Errors as in [`Self::parse`].
    async fn parse_partial(&self, partial: PartialMessage) -> CoreResult<IncomingMessage>;

    /// The encrypted content of a raw message that is encrypted with OpenPGP
    /// (PGP/MIME, RFC 3156), for
    /// [`OpenPgp::decrypt`](super::OpenPgp::decrypt). `None` if it is not
    /// encrypted; `Protocol` if it says it is and holds nothing, or as in
    /// [`Self::parse`].
    async fn encrypted_content(&self, raw: Vec<u8>) -> CoreResult<Option<Vec<u8>>>;

    /// Reads `content`, what was decrypted: a MIME part of its own, never
    /// joined with the message it came in, whose text nobody protected
    /// (ADR 0025). The methods that take a raw message for its files and
    /// pictures take `content` as well. The result has no digest;
    /// `Protocol` as in [`Self::parse`].
    async fn parse_content(&self, content: Vec<u8>) -> CoreResult<DecryptedContent>;

    /// The decoded content of the attachment at `part_path` (an
    /// [`AttachmentMeta::part_path`](crate::model::AttachmentMeta), IMAP
    /// numbering) in a raw message. `NotFound` if there is no such part;
    /// `Protocol` as in [`Self::parse`].
    async fn attachment_content(&self, raw: Vec<u8>, part_path: String) -> CoreResult<Vec<u8>>;

    /// Decodes the body of one part fetched with
    /// [`MailSession::fetch_part`](crate::ports::MailSession::fetch_part)
    /// from its Content-Transfer-Encoding (`7bit`, `8bit`, `binary`,
    /// `base64`, `quoted-printable`, as
    /// [`RemotePart::encoding`](crate::model::RemotePart::encoding) gives
    /// it; any case). Malformed base64 or quoted-printable is decoded as
    /// far as it goes, as mail clients do. Any other encoding cannot be
    /// decoded: the bytes come back as they are (the file the server
    /// holds), as the IMAP adapter already treats such parts as opaque.
    async fn decode_part(&self, body: Vec<u8>, transfer_encoding: String) -> CoreResult<Vec<u8>>;

    /// Builds the MIME bytes to send. The local copy is these bytes parsed
    /// back with [`Self::parse`], so the chat shows what recipients get.
    /// Line ends are CRLF only: the same bytes are sent and appended to
    /// Sent. `Validation` if the message cannot be sent as is (no
    /// recipients).
    async fn build(&self, message: OutgoingMessage) -> CoreResult<Vec<u8>>;

    /// Builds what is encrypted of `message`: a MIME part of its own with the
    /// text, the files and the whole header, the subject included (RFC 9788).
    async fn build_content(&self, message: OutgoingMessage) -> CoreResult<Vec<u8>>;

    /// Builds the message to send around `encrypted`, the encrypted
    /// [`build_content`](Self::build_content) (PGP/MIME, RFC 3156).
    /// `envelope` is the header everybody on the way can read
    /// ([`OutgoingMessage::envelope`]). Otherwise as [`Self::build`].
    async fn build_encrypted(
        &self,
        envelope: OutgoingMessage,
        encrypted: Vec<u8>,
    ) -> CoreResult<Vec<u8>>;

    /// Cleans a message's stored HTML for showing (ADR 0014): no scripts,
    /// event handlers, forms, frames, stylesheets or CSS that loads
    /// anything; links only to `http`, `https` and `mailto`. Remote images
    /// (`http`, `https`) stay only with [`RemoteImages::Allowed`]; the
    /// message's own (`cid:`) are written into the HTML when they are in
    /// `embedded`. Images left out are counted, each kind on its own.
    /// `Validation` when the HTML is too complex to clean within the
    /// codec's budget (the UI offers the original .eml instead).
    async fn clean_html(
        &self,
        html: String,
        remote: RemoteImages,
        embedded: EmbeddedImages,
    ) -> CoreResult<CleanHtml>;

    /// The pictures of a raw message that its own HTML shows through
    /// `cid:`, for [`Self::clean_html`]. Pictures of an unknown format, and
    /// those past the codec's size limit, are left out. `Protocol` as in
    /// [`Self::parse`].
    async fn embedded_images(&self, raw: Vec<u8>) -> CoreResult<EmbeddedImages>;

    /// What the headers of a message say about unsubscribing (RFC 2369,
    /// RFC 8058). `raw` may be the header alone, without a body. `None` if
    /// it has no `List-Unsubscribe`. The links are as the sender wrote
    /// them: [`Unsubscriber::check`](super::Unsubscriber::check) decides
    /// which may be contacted. `Protocol` as in [`Self::parse`].
    async fn unsubscribe_headers(&self, raw: Vec<u8>) -> CoreResult<Option<UnsubscribeHeaders>>;

    /// A small copy of the picture file `content`, drawn from its pixels
    /// and turned upright (ADR 0017). `None` if it is not a picture the
    /// codec can read, is damaged, or has too many pixels.
    async fn photo_preview(&self, content: Vec<u8>) -> CoreResult<Option<PhotoPreview>>;

    /// The meeting the calendar file `content` invites to, changes or
    /// cancels (ADR 0035), with a file for a calendar app that is written
    /// anew. `None` if it is no such file, holds no meeting or several, or is
    /// a guest's answer.
    async fn read_invitation(&self, content: Vec<u8>) -> CoreResult<Option<Invitation>>;
}
