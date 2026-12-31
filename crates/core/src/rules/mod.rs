//! Pure rules that decide where a message belongs (spec §3.1) and how
//! replies are threaded. No I/O, no state: easy to read, easy to test,
//! shared by every store and adapter.

mod emoji;
mod filing;
mod folders;
mod forward;
mod kind;
mod known_servers;
mod lock;
mod mailto;
mod message_id;
mod namesake;
mod parties;
mod person;
mod reactions;
mod recipients;
mod reply;
mod same_message;
mod search_fold;
mod sender;
mod sign_in_code;
mod topic;

pub use emoji::is_emoji;
pub use filing::{Filing, auto_category, conversation_title, file_message, refile};
pub use folders::{SyncPlan, sync_plan, text_part_to_fetch, with_fallback_roles};
pub use forward::{FORWARD_MARKERS, Forward, is_forward_marker, split_forward};
pub use kind::classify_kind;
pub use known_servers::known_servers;
pub use lock::{LockState, OwnKeyUse, Readers};
pub use mailto::MailtoLink;
pub use message_id::{
    fallback_message_id, is_fallback_message_id, is_searchable_message_id, normalize_message_id,
    resolve_message_id,
};
pub use namesake::KnownPeople;
pub use parties::Parties;
pub use person::{
    addresses_of, correspondent, join_addresses, joined_to, main_address, receiver,
    separate_address,
};
pub use reactions::{may_react, may_stand_on};
pub use recipients::{Recipients, recipients};
pub use reply::{
    MAX_REFERENCES, forward_subject, has_subject_prefix, is_forward_subject, new_message_id,
    opening_subject, reply_references, reply_subject,
};
pub use same_message::{StoredCopy, apart_from};
pub(crate) use search_fold::fold_accents;
pub use search_fold::{SEARCH_FOLDS, fold_for_search, fold_search_char};
pub use sender::sender;
pub use sign_in_code::sign_in_code;
pub use topic::{opens_with_topic, same_topic, topic};
