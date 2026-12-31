//! Whom the composer's message goes to, and how.

use std::fmt;

use crate::EmailAddress;
use crate::rules::{LockState, Recipients};

/// The answer of [`Pulse::recipients`](crate::facade::Pulse::recipients).
/// `Debug` hides the address and the signature.
#[derive(Clone, PartialEq, Eq)]
pub struct Addressing {
    /// Which of the user's addresses it goes out from.
    pub from: EmailAddress,
    /// Which address of the person it goes to
    /// ([`SendRequest::to`](crate::services::SendRequest)); `None` in a
    /// thread.
    pub to: Option<EmailAddress>,
    /// Whom it goes to.
    pub recipients: Recipients,
    /// The lock; `None` while the account has encryption switched off.
    pub lock: Option<LockState>,
    /// The signature it gets, unless the user takes it off
    /// ([`SendRequest::unsigned`](crate::services::SendRequest)); `None` if
    /// it gets none.
    pub signature: Option<String>,
}

impl fmt::Debug for Addressing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Addressing")
            .field("recipients", &self.recipients)
            .field("lock", &self.lock)
            .field("signed", &self.signature.is_some())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::{addr, mailbox};

    #[test]
    fn debug_hides_addresses_and_the_signature() {
        let addressing = Addressing {
            from: addr("me@pulse.example"),
            to: Some(addr("anna@pulse.example")),
            recipients: Recipients {
                to: vec![mailbox("anna@pulse.example", Some("Anna"))],
                cc: Vec::new(),
                bcc: Vec::new(),
            },
            lock: None,
            signature: Some("Regards, me".into()),
        };
        let debug = format!("{addressing:?}");
        for private in ["example", "nna", "Regards"] {
            assert!(!debug.contains(private), "{private} in {debug}");
        }
    }
}
