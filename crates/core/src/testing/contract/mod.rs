//! Behaviour every adapter must have. Each function is one test case taking
//! the port under test; the macros below turn the whole list into
//! `#[tokio::test]`s for a given implementation:
//!
//! ```ignore
//! mod store_contract {
//!     use super::*;
//!     pulse_core::store_contract_tests!(std::sync::Arc::new(MyStore::new()));
//! }
//! ```
//!
//! The expression is evaluated once per test and must dereference (`&*`) to
//! the implementation. The calling crate needs `tokio` with `macros` and `rt`
//! in its dev-dependencies.

// Contract cases are test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

pub mod blobs;
pub mod store;

/// Generates one `#[tokio::test]` per [`store`] contract case.
#[macro_export]
macro_rules! store_contract_tests {
    (@cases $make:expr; $($case:ident),+ $(,)?) => {
        $(
            #[tokio::test]
            async fn $case() {
                let fixture = $make;
                $crate::testing::contract::store::$case(&*fixture).await;
            }
        )+
    };
    ($make:expr) => {
        $crate::store_contract_tests!(@cases $make;
            account_roundtrip,
            ingest_creates_direct_conversation_and_contact,
            message_roundtrip_keeps_all_fields,
            ingest_is_idempotent_across_folders,
            newsletter_becomes_chat_when_user_writes,
            multi_party_messages_form_a_thread,
            manual_category_is_sticky,
            incoming_message_unarchives,
            mark_read_returns_unread_messages,
            messages_page_is_oldest_first_and_paginates,
            open_direct_is_idempotent_and_listed,
            chat_list_orders_by_activity_and_filters,
            cursor_is_saved_with_the_batch_and_reset,
            delete_account_removes_its_data,
            contacts_are_searchable_by_name_and_address,
        );
    };
}

/// Generates one `#[tokio::test]` per [`blobs`] contract case.
#[macro_export]
macro_rules! blob_store_contract_tests {
    (@cases $make:expr; $($case:ident),+ $(,)?) => {
        $(
            #[tokio::test]
            async fn $case() {
                let fixture = $make;
                $crate::testing::contract::blobs::$case(&*fixture).await;
            }
        )+
    };
    ($make:expr) => {
        $crate::blob_store_contract_tests!(@cases $make;
            put_get_roundtrip,
            missing_blob_is_not_found,
            delete_is_idempotent_and_frees_space,
        );
    };
}
