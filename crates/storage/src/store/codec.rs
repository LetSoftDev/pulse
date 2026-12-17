//! Conversions between domain values and SQLite values. A stored value that
//! cannot be converted back is reported as [`StorageError::CorruptRow`].

use std::str::FromStr;

use pulse_core::{EmailAddress, Mailbox};
use rusqlite::Row;

use crate::StorageError;

/// Reads a non-null text column.
pub(super) fn text(row: &Row<'_>, index: usize) -> Result<String, StorageError> {
    Ok(row.get(index)?)
}

/// Parses an id (or any `FromStr` value) stored as text.
pub(super) fn parse<T: FromStr>(value: &str, what: &'static str) -> Result<T, StorageError> {
    value.parse().map_err(|_| StorageError::CorruptRow(what))
}

/// Parses a `string_enum!` value with its `parse` function.
pub(super) fn enum_value<T>(
    value: &str,
    parse: fn(&str) -> Option<T>,
    what: &'static str,
) -> Result<T, StorageError> {
    parse(value).ok_or(StorageError::CorruptRow(what))
}

/// Parses a stored address.
pub(super) fn address(value: &str) -> Result<EmailAddress, StorageError> {
    EmailAddress::parse(value).map_err(|_| StorageError::CorruptRow("address"))
}

/// Rebuilds a mailbox from its two columns.
pub(super) fn mailbox(address_text: &str, name: Option<String>) -> Result<Mailbox, StorageError> {
    Ok(Mailbox::new(address(address_text)?, name))
}

/// SQLite integers are signed; values above `i64::MAX` are refused.
pub(super) fn to_i64(value: u64, what: &'static str) -> Result<i64, StorageError> {
    i64::try_from(value).map_err(|_| StorageError::OutOfRange(what))
}

/// The inverse of [`to_i64`].
pub(super) fn to_u64(value: i64, what: &'static str) -> Result<u64, StorageError> {
    u64::try_from(value).map_err(|_| StorageError::CorruptRow(what))
}

/// A `u32` limit as a SQL parameter.
pub(super) fn limit(value: u32) -> i64 {
    i64::from(value)
}
