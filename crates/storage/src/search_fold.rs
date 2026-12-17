//! The `pulse_fold` SQL function behind the full-text index (ADR 0005).
//!
//! The index is fed from the `messages_search` view, which folds subject
//! and body with [`fold_for_search`]: one Rust table for the index, the
//! query side (`pulse-search`) and the in-memory fake, so they cannot drift.
//! Because the schema calls the function, every connection must register
//! it before touching `messages`: [`crate::migrations::migrate`] does that,
//! and every connection goes through it.

use pulse_core::rules::fold_for_search;
use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;

/// The SQL name used by migration `0002`.
const NAME: &str = "pulse_fold";

/// Registers `pulse_fold(text)`: `NULL` stays `NULL`, text is folded.
///
/// Deterministic and innocuous (no side effects), so SQLite allows it in
/// views and triggers even with `trusted_schema` off.
pub(crate) fn register_search_fold(connection: &Connection) -> rusqlite::Result<()> {
    connection.create_scalar_function(
        NAME,
        1,
        FunctionFlags::SQLITE_UTF8
            | FunctionFlags::SQLITE_DETERMINISTIC
            | FunctionFlags::SQLITE_INNOCUOUS,
        |context| {
            Ok(context
                .get::<Option<String>>(0)?
                .map(|text| fold_for_search(&text)))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_text_and_keeps_null() {
        let connection = Connection::open_in_memory().unwrap();
        register_search_fold(&connection).unwrap();
        let folded: Option<String> = connection
            .query_row("SELECT pulse_fold('Отчёт')", [], |row| row.get(0))
            .unwrap();
        assert_eq!(folded.as_deref(), Some("Отчет"));
        let null: Option<String> = connection
            .query_row("SELECT pulse_fold(NULL)", [], |row| row.get(0))
            .unwrap();
        assert_eq!(null, None);
    }
}
