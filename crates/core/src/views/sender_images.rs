//! Whose remote images "Show original" may load without asking.

use crate::EmailAddress;
use crate::model::RemoteImages;

/// The user's choice for the sender of a message. The derived `Debug` is
/// safe to log: an address redacts itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenderImages {
    /// The sender the choice is for: the message's `From`, or its `Sender`
    /// header when `From` has no valid address.
    pub sender: EmailAddress,
    /// Whether the sender's remote images load without asking.
    pub images: RemoteImages,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_the_address() {
        let choice = SenderImages {
            sender: EmailAddress::parse("news@shop.example").unwrap(),
            images: RemoteImages::Allowed,
        };
        assert!(!format!("{choice:?}").contains("shop"));
    }
}
