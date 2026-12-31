//! Platforms without a desktop build yet (Linux, Windows): nothing to read.

use async_trait::async_trait;
use pulse_core::CoreResult;
use pulse_core::model::BookPerson;
use pulse_core::ports::AddressBook;

/// No address book: this platform has no desktop build in this iteration.
#[derive(Debug, Default)]
pub struct SystemAddressBook;

#[async_trait]
impl AddressBook for SystemAddressBook {
    async fn people(&self) -> CoreResult<Option<Vec<BookPerson>>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn there_is_no_book() {
        assert!(SystemAddressBook.people().await.unwrap().is_none());
    }
}
