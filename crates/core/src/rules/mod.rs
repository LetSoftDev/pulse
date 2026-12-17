//! Pure rules that decide where a message belongs (spec §3.1). No I/O, no
//! state: easy to read, easy to test, shared by every store.

mod filing;
mod kind;
mod message_id;
mod search_fold;

pub use filing::{
    Filing, auto_category, conversation_title, direction_of, file_message, thread_root,
};
pub use kind::{classify_kind, other_participants};
pub use message_id::{fallback_message_id, normalize_message_id, resolve_message_id};
pub use search_fold::{SEARCH_FOLDS, fold_for_search, fold_search_char};
