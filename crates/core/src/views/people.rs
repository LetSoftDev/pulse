//! The people the user writes with, as the *People* tab shows them.

use crate::model::{AttachmentMeta, Contact};
use crate::{AttachmentId, EmailAddress, Timestamp};

/// Who is behind a contact's address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactKind {
    /// Somebody the user can write to.
    Person,
    /// A program: all its mail is automatic, and the user never wrote back.
    Service,
}

/// A contact in the *People* tab.
///
/// `Debug` is safe to log: [`Contact`]'s redacts the name and address, and
/// so does [`EmailAddress`]'s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonView {
    /// Name and address.
    pub contact: Contact,
    /// The other addresses of the same person (ADR 0036).
    pub joined: Vec<EmailAddress>,
    /// A person, or a program that sends mail.
    pub kind: ContactKind,
    /// The newest message to or from them; `None` for an empty chat.
    pub last_message_at: Option<Timestamp>,
}

/// What the user and one person have sent each other, on every account.
/// Threads with several people are not part of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Correspondence {
    /// The oldest message Pulse has; there may be older ones on the server.
    pub first_message_at: Option<Timestamp>,
    /// The newest files, newest first.
    pub files: Vec<SharedFile>,
}

/// A file of a stored message.
///
/// `Debug` is safe to log: [`AttachmentMeta`]'s redacts the file name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFile {
    /// The attachment, to open or download it.
    pub id: AttachmentId,
    /// Its name, type and size.
    pub meta: AttachmentMeta,
    /// The date of its message.
    pub date: Timestamp,
}
