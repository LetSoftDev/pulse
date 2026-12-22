//! Senders whose remote images load without asking.

use crate::{AccountId, EmailAddress};

/// A sender the user chose to load remote images from, in mail one account
/// receives. The derived `Debug` is safe to log: an address redacts itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageSender {
    /// The account that receives the mail.
    pub account_id: AccountId,
    /// The sender's address, as
    /// [`Message::from`](crate::model::Message::from) has it.
    pub address: EmailAddress,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_the_address() {
        let sender = ImageSender {
            account_id: AccountId::new(),
            address: EmailAddress::parse("news@shop.example").unwrap(),
        };
        assert!(!format!("{sender:?}").contains("shop"));
    }
}
