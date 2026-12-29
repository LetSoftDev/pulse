//! Conversions between domain values and SQLite values. A stored value that
//! cannot be converted back is reported as [`StorageError::CorruptRow`].

use std::str::FromStr;

use pulse_core::{EmailAddress, Mailbox};
use rusqlite::{CachedStatement, Params, Row};

use crate::StorageError;

/// `ids` as a JSON array for `json_each`: ids are UUIDs, so they need no
/// escaping.
pub(super) fn id_list<T: std::fmt::Display>(ids: &[T]) -> String {
    let quoted: Vec<String> = ids.iter().map(|id| format!("\"{id}\"")).collect();
    format!("[{}]", quoted.join(","))
}

/// Runs a query that yields at most one row and maps it.
pub(super) fn first_row<T>(
    statement: &mut CachedStatement<'_>,
    params: impl Params,
    map: impl FnMut(&Row<'_>) -> Result<T, StorageError>,
) -> Result<Option<T>, StorageError> {
    statement.query_and_then(params, map)?.next().transpose()
}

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

/// Joins Message-IDs for the `references_list` column. A reference that is
/// empty or contains a line break would not survive the round trip.
/// `FiledMessage::new` already drops those, so this is only a backstop
/// against a hand-built `FiledMessage`.
pub(super) fn encode_references(references: &[String]) -> Result<String, StorageError> {
    if references
        .iter()
        .any(|reference| reference.is_empty() || reference.contains(['\n', '\r']))
    {
        return Err(StorageError::InvalidValue("reference"));
    }
    Ok(references.join("\n"))
}

/// The inverse of [`encode_references`]; an empty column is an empty list.
pub(super) fn decode_references(stored: &str) -> Vec<String> {
    if stored.is_empty() {
        Vec::new()
    } else {
        stored.split('\n').map(str::to_owned).collect()
    }
}

/// Addresses for one column, one per line: an address holds no line break.
pub(super) fn encode_addresses(addresses: &[EmailAddress]) -> String {
    let lines: Vec<&str> = addresses.iter().map(EmailAddress::as_str).collect();
    lines.join("\n")
}

/// The inverse of [`encode_addresses`].
pub(super) fn decode_addresses(stored: &str) -> Result<Vec<EmailAddress>, StorageError> {
    stored.lines().map(address).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn references_roundtrip() {
        for list in [refs(&[]), refs(&["a"]), refs(&["a", "b"])] {
            let stored = encode_references(&list).unwrap();
            assert_eq!(decode_references(&stored), list);
        }
    }

    #[test]
    fn references_that_cannot_roundtrip_are_rejected() {
        for list in [
            refs(&[""]),
            refs(&["a\nb"]),
            refs(&["a\r"]),
            refs(&["a", ""]),
        ] {
            assert!(matches!(
                encode_references(&list),
                Err(StorageError::InvalidValue("reference"))
            ));
        }
    }
}
