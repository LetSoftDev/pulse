//! Errors of the MIME codec.

use pulse_core::CoreError;

/// What went wrong while reading or writing MIME. Messages never contain
/// mail content: only which rule failed.
#[derive(Debug, thiserror::Error)]
pub enum MimeError {
    /// The bytes are not an RFC 5322 message.
    #[error("not a mail message")]
    NotAMessage,
    /// The message has no usable `From` address, so it cannot be filed.
    #[error("the message has no sender")]
    NoSender,
    /// The message is over `MAX_MESSAGE_BYTES` (32 MiB). Permanent: the
    /// same bytes always fail, so the sync engine stores a placeholder and
    /// moves on.
    #[error("the message is too large to read")]
    TooLarge,
    /// No MIME part has the requested IMAP part number.
    #[error("no such message part")]
    NoSuchPart,
    /// The message says it is encrypted, but holds nothing encrypted.
    #[error("nothing encrypted in the message")]
    NoEncryptedPart,
    /// An outgoing message without any recipient.
    #[error("the message has no recipients")]
    NoRecipients,
    /// HTML to show is too large, or too complex to clean within the
    /// budget (`MAX_HTML_ELEMENTS` and the rest). Permanent for these
    /// bytes: the UI offers the original .eml instead.
    #[error("the HTML is too large or too complex to show")]
    HtmlTooComplex,
    /// Writing the MIME bytes failed.
    #[error("could not write the message: {0}")]
    Write(#[from] std::io::Error),
}

impl From<MimeError> for CoreError {
    fn from(error: MimeError) -> Self {
        match error {
            MimeError::NotAMessage
            | MimeError::NoSender
            | MimeError::TooLarge
            | MimeError::NoEncryptedPart => Self::Protocol(error.to_string()),
            MimeError::NoSuchPart => Self::NotFound(error.to_string()),
            // Writing goes to memory, so a failure means the message
            // itself could not be encoded.
            MimeError::NoRecipients | MimeError::HtmlTooComplex | MimeError::Write(_) => {
                Self::Validation(error.to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_to_core_error_categories() {
        assert!(matches!(
            CoreError::from(MimeError::NoSender),
            CoreError::Protocol(_)
        ));
        assert!(matches!(
            CoreError::from(MimeError::TooLarge),
            CoreError::Protocol(_)
        ));
        assert!(matches!(
            CoreError::from(MimeError::NoSuchPart),
            CoreError::NotFound(_)
        ));
        assert!(matches!(
            CoreError::from(MimeError::NoRecipients),
            CoreError::Validation(_)
        ));
        assert!(matches!(
            CoreError::from(MimeError::HtmlTooComplex),
            CoreError::Validation(_)
        ));
    }
}
