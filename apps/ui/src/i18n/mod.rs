//! Typed i18n (docs/ENGINEERING.md §8): every string the UI shows is a
//! field of [`Strings`], with one table per language. A missing message
//! is a compile error, not a runtime fallback.

mod en;
mod errors;
mod language;
mod plural;
mod ru;
mod strings;

pub use en::EN;
pub use errors::{ErrorText, error_text};
pub use language::Language;
pub use plural::{RussianPlural, russian_plural};
pub use ru::RU;
pub use strings::Strings;
