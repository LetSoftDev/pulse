//! The address book of the system (ADR 0037).

use async_trait::async_trait;

use crate::CoreResult;
use crate::model::BookPerson;

/// Reads the user's address book; it is never written. Implemented by
/// `pulse-contacts` and by `testing::FakeAddressBook` in tests.
#[async_trait]
pub trait AddressBook: Send + Sync {
    /// Every card with an email address, in any order; `None` if the user or
    /// the system does not let Pulse read them. The first call may ask the
    /// user, and then takes as long as they think: call it only once they want
    /// the names.
    async fn people(&self) -> CoreResult<Option<Vec<BookPerson>>>;
}
