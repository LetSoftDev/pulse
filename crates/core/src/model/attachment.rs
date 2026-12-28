//! Attachments: metadata from the message, content downloaded on demand.

use std::fmt;

use crate::{AttachmentId, BlobId, MessageId};

/// What a message says about one of its attachments.
#[derive(Clone, PartialEq, Eq)]
pub struct AttachmentMeta {
    /// MIME part path inside the message (e.g. `2.1`), used to fetch it.
    pub part_path: String,
    /// Sanitized file name, safe to use on disk.
    pub file_name: String,
    /// MIME type, e.g. `application/pdf`.
    pub mime_type: String,
    /// Size of the file in bytes; of a message stored without its content,
    /// right to a few bytes.
    pub size: u64,
}

impl fmt::Debug for AttachmentMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AttachmentMeta")
            .field("part_path", &self.part_path)
            .field("mime_type", &self.mime_type)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// A stored attachment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    /// Identifier.
    pub id: AttachmentId,
    /// The message it belongs to.
    pub message_id: MessageId,
    /// Metadata from the message.
    pub meta: AttachmentMeta,
    /// Encrypted content, once downloaded.
    pub blob: Option<BlobId>,
}

/// The downloaded content of an attachment, as the store records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadedBlob {
    /// Where the content is, in the [`BlobStore`](crate::ports::BlobStore).
    pub blob: BlobId,
    /// Its decoded size, counted against the cache limit.
    pub bytes: u64,
}

impl Attachment {
    /// A not-yet-downloaded attachment of `message_id`.
    #[must_use]
    pub fn from_meta(meta: AttachmentMeta, message_id: MessageId) -> Self {
        Self {
            id: AttachmentId::new(),
            message_id,
            meta,
            blob: None,
        }
    }
}
