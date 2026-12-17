//! Full-text search for Pulse (FR-05, spec §2.1). The index lives inside the
//! encrypted database of `pulse-storage` and is kept up to date by triggers;
//! this crate only queries it.

mod fts;
mod query;
mod snippet;

pub use fts::{FtsSearch, MAX_RESULTS};
pub use query::{MAX_TERMS, MAX_WORD_CHARS, to_match_expression};
