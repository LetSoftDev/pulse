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
//! The expression is evaluated once per case, inside the async test body, so
//! it may `.await` and **must return a fresh, isolated store** (cases assume
//! an empty one). It must dereference (`&*`) to the implementation. Invoke
//! each macro in its own `mod`: the cases are plain function names. The
//! calling crate needs `tokio` with `macros` and `rt` in its dev-dependencies.
//!
//! `archive_contract_tests!` takes the same kind of expression as
//! `store_contract_tests!`: its cases are the [`Store`](crate::ports::Store)'s
//! [`ArchiveRepo`](crate::ports::ArchiveRepo) part.
//!
//! `search_contract_tests!` takes an expression returning a `(store,
//! search)` pair: the store the index reads from, and the index. Each must
//! dereference (`&*`) to its implementation.
//!
//! `secret_store_contract_tests!` and `mail_transport_contract_tests!` also
//! take `ignore = "reason",` before the expression, for adapters that need
//! a real keychain or mail server: the cases are then `#[ignore]`d and run
//! with `cargo xtask test-integration`. `mail_transport_contract_tests!`
//! takes an expression returning a [`transport::TransportFixture`] (or a
//! reference-like wrapper of one).

// Contract cases are test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

pub mod archive;
pub mod blobs;
pub mod search;
pub mod secrets;
pub mod store;
pub mod transport;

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
            the_least_recently_used_attachments_are_evicted_first,
            kept_attachments_are_never_evicted,
            eviction_never_touches_outbox_or_draft_files,
            blobs_in_use_lists_every_reference,
            messages_are_read_in_one_call,
            jobs_are_found_for_many_messages,
            update_account_changes_settings_but_not_identity,
            a_longer_history_backfills_again,
            other_addresses_and_the_signature_are_stored,
            a_new_own_address_brings_a_false_group_into_the_chat,
            a_real_group_stays_a_group,
            an_address_taken_away_has_its_name_again,
            an_address_taken_away_is_somebody_else_again,
            a_conversation_that_ends_leaves_its_settings_and_draft,
            a_draft_does_not_answer_a_message_that_moved,
            mail_between_own_addresses_is_a_note_to_self,
            a_message_on_its_way_moves_with_its_job,
            the_mail_of_another_account_stays,
            a_chat_made_of_groups_has_the_persons_name,
            an_encrypted_message_that_moves_closes_the_lock,
            a_group_whose_first_message_has_a_used_id_stays_together,
            ingest_creates_direct_conversation_and_contact,
            message_roundtrip_keeps_all_fields,
            html_omitted_is_kept,
            omitted_html_is_never_stored,
            invalid_references_are_dropped_and_the_message_is_stored,
            ingest_is_idempotent_across_folders,
            newsletter_becomes_chat_when_user_writes,
            multi_party_messages_form_a_thread,
            manual_category_is_sticky,
            incoming_message_unarchives,
            pinned_chats_come_first_and_archiving_unpins,
            the_lock_of_a_chat_is_kept,
            a_reminder_puts_a_chat_away_until_its_time,
            an_overdue_reminder_puts_its_chat_on_top,
            reminders_of_an_account_being_deleted_do_not_come,
            unread_in_chats_leaves_out_quiet_ones,
            chat_rows_say_archived_and_manual,
            mark_read_returns_unread_messages,
            messages_page_is_oldest_first_and_paginates,
            attachment_blob_can_be_linked_and_unlinked,
            delete_account_returns_its_blobs,
            open_direct_is_idempotent_and_listed,
            chat_list_orders_by_activity_and_filters,
            cursor_is_saved_with_the_batch_and_reset,
            delete_account_removes_its_data,
            contacts_are_searchable_by_name_and_address,
            direct_conversations_leave_out_threads_and_leaving_accounts,
            correspondence_is_with_one_address,
            files_of_every_chat_come_newest_first,
            files_are_found_by_name_sender_and_kind,
            files_not_sent_yet_are_not_listed,
            ingest_with_unknown_account_is_not_found_and_stores_nothing,
            duplicate_message_inside_one_batch_is_stored_once,
            mail_that_reuses_an_id_is_not_hidden,
            dedup_is_per_account,
            re_ingesting_a_known_location_adds_nothing,
            cursor_is_replaced_per_account_and_folder,
            locations_are_listed_once_per_folder,
            reset_folder_drops_its_locations,
            a_message_can_move_to_another_folder,
            mark_read_queues_its_marks_for_the_server,
            mark_unread_marks_the_newest_incoming_message,
            a_star_is_queued_for_the_server,
            a_star_and_a_read_mark_wait_apart,
            stars_on_the_server_are_taken_over,
            a_star_follows_the_copies_of_a_message,
            a_moved_message_hears_of_its_star,
            mark_unread_needs_an_incoming_message,
            a_mark_changed_while_it_was_pushed_stays_queued,
            unread_on_server_marks_unread,
            a_queued_mark_wins_over_the_server,
            a_refused_mark_stays_here,
            a_message_that_comes_back_unread_is_unread,
            a_waiting_mark_covers_a_copy_found_meanwhile,
            only_a_change_of_a_copy_counts,
            a_read_message_found_again_unread_queues_its_mark,
            deleting_messages_updates_their_conversation_and_returns_blobs,
            deleting_a_message_whose_send_may_be_out_is_refused,
            message_ids_are_listed_oldest_first,
            only_an_empty_conversation_is_deleted,
            an_account_is_deleted_in_batches,
            an_account_being_deleted_is_hidden,
            deletion_is_refused_while_a_send_is_running,
            a_batch_without_begin_is_refused,
            folders_are_replaced_as_a_list,
            invalid_folder_lists_are_rejected,
            enqueue_files_the_message_as_sending,
            a_held_message_is_due_later,
            a_scheduled_message_moves_to_its_time,
            a_scheduled_message_answers_a_reminder_when_it_goes_out,
            enqueue_rejects_what_cannot_be_sent,
            save_job_is_compare_and_set,
            save_job_rejects_moves_the_state_machine_forbids,
            the_worker_finds_due_and_scheduled_jobs,
            due_jobs_are_limited_to_the_given_accounts,
            the_local_copy_keeps_its_bcc,
            remove_job_only_after_sending,
            delete_account_returns_its_outbox_blobs,
            mark_read_is_oldest_first_and_skips_outgoing,
            delete_account_keeps_shared_contacts_and_other_accounts,
            open_direct_refreshes_title_and_ingest_keeps_known_name,
            chat_list_orders_empty_conversations_by_creation_time,
            chat_list_preview_is_latest_message_truncated,
            drafts_are_replaced_and_empty_ones_deleted,
            invalid_drafts_are_refused,
            cancel_turns_a_queued_send_into_a_draft,
            cancel_is_refused_while_the_mail_may_be_out,
            enqueue_can_clear_the_draft,
            cancel_merges_into_the_draft_already_there,
            cancel_returns_what_was_typed,
            delete_account_waits_for_sending_and_returns_draft_blobs,
            unreadable_messages_are_recorded_and_reset_with_the_folder,
            a_new_failure_keeps_the_tries_already_counted,
            unavailable_records_count_no_tries_and_remember_arrival,
            next_unreadable_retry_is_the_earliest_of_the_folder_after,
            seen_on_server_marks_read_once,
            settings_default_then_roundtrip,
            the_auto_lock_is_apart_from_the_settings,
            image_senders_are_remembered_per_account,
            image_senders_go_with_their_account,
            a_blocked_sender_stays_out_of_the_lists,
            a_chat_with_a_blocked_sender_begins_in_the_archive,
            a_thread_shows_once_somebody_else_writes,
            blocking_hides_the_threads_of_blocked_senders_only,
            moved_mail_of_a_blocked_sender_stays_out_of_sight,
            a_blocked_sender_does_not_raise_the_count,
            an_own_address_is_never_blocked,
            an_answer_in_a_quiet_thread_shows_it,
            moved_mail_of_others_is_not_hidden_by_a_block,
            confirmed_senders_go_with_the_last_account,
            templates_are_kept_without_an_account,
            a_reaction_goes_to_its_message,
            reactions_take_no_place_on_a_page,
            a_reaction_is_no_news,
            reactions_are_marked_but_not_counted,
            counting_afresh_leaves_reactions_out,
            a_decrypted_reaction_stops_counting,
            an_encrypted_message_takes_only_signed_reactions,
            the_users_own_reaction_is_no_message,
            the_reactions_used_last_come_first,
            a_missing_chat_has_no_row,
            joined_addresses_share_a_chat_until_separated,
            the_main_address_can_be_separated,
            joined_addresses_are_one_on_every_account,
            joined_chats_share_what_the_user_set,
            a_closed_lock_that_waits_is_joined_and_separated,
            a_person_is_blocked_with_every_address,
            an_own_address_is_never_joined,
            joined_addresses_go_with_the_last_account,
            a_draft_keeps_its_receiver,
            an_empty_chat_is_joined,
            a_job_moves_with_its_joined_message,
            a_scheduled_message_moves_while_it_goes_out,
            an_own_key_is_replaced_on_purpose,
            a_peer_key_is_stored_whole,
            an_encrypted_message_closes_the_lock,
            a_key_of_ones_own_closes_the_locks,
            a_closed_lock_outlives_its_chat,
            a_lock_is_found_by_the_key_of_its_chat,
            keys_go_with_their_account,
            an_account_being_deleted_takes_no_key,
            a_decrypted_message_gets_its_content,
            a_decrypted_thread_gets_its_title,
            the_chat_list_knows_an_encrypted_message,
        );
    };
}

/// Generates one `#[tokio::test]` per [`archive`] contract case.
#[macro_export]
macro_rules! archive_contract_tests {
    (@cases $make:expr; $($case:ident),+ $(,)?) => {
        $(
            #[tokio::test]
            async fn $case() {
                let fixture = $make;
                $crate::testing::contract::archive::$case(&*fixture).await;
            }
        )+
    };
    ($make:expr) => {
        $crate::archive_contract_tests!(@cases $make;
            archive_rows_lists_only_what_the_user_changed,
            archive_rows_keep_pinned_and_muted_chats,
            archive_rows_leave_out_accounts_being_deleted,
            restore_writes_everything_in_one_go,
            restore_into_a_pulse_with_accounts_is_refused,
            restore_refuses_inconsistent_rows,
            restore_brings_the_keys,
            restore_creates_conversations_only_for_drafts,
            a_pending_choice_applies_when_sync_creates_the_conversation,
            a_pending_choice_applies_when_a_chat_is_opened,
            a_pending_pin_and_mute_apply_to_the_new_chat,
            a_pending_lock_applies_to_the_new_chat,
            a_pending_reminder_applies_to_the_new_chat,
            a_pending_reminder_that_came_only_marks_the_new_chat,
            restored_blocks_hold_for_the_mail_to_come,
            restored_joins_hold_for_the_mail_to_come,
            restored_templates_replace_none,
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
            ids_lists_what_is_stored,
        );
    };
}

/// Generates one `#[tokio::test]` per [`search`] contract case.
#[macro_export]
macro_rules! search_contract_tests {
    (@cases $make:expr; $($case:ident),+ $(,)?) => {
        $(
            #[tokio::test]
            async fn $case() {
                let (store, search) = $make;
                $crate::testing::contract::search::$case(&*store, &*search).await;
            }
        )+
    };
    ($make:expr) => {
        $crate::search_contract_tests!(@cases $make;
            every_word_must_match_as_a_prefix,
            yo_and_greek_accents_are_folded,
            latin_accents_are_ignored,
            reactions_are_not_found,
            account_filter_limits_the_hits,
            newest_first_up_to_the_limit,
            a_query_without_words_finds_nothing,
            deleted_accounts_are_not_found,
            an_account_being_deleted_is_not_searched,
            search_can_be_limited_to_a_conversation,
            search_can_give_the_newest_hit_of_every_chat,
            filters_narrow_the_hits,
            starred_messages_are_found,
            starred_messages_show_how_they_start,
            senders_are_those_who_wrote_the_hits,
        );
    };
}

/// Generates one `#[tokio::test]` per [`secrets`] contract case.
#[macro_export]
macro_rules! secret_store_contract_tests {
    (@one [$($attr:meta)?] $make:expr; $case:ident) => {
        #[tokio::test]
        $(#[$attr])?
        async fn $case() {
            let fixture = $make;
            $crate::testing::contract::secrets::$case(&*fixture).await;
        }
    };
    // One `@one` per case: the optional attribute cannot repeat inside the
    // case repetition directly.
    (@cases $attr:tt $make:expr; $($case:ident),+ $(,)?) => {
        $( $crate::secret_store_contract_tests!(@one $attr $make; $case); )+
    };
    (@all [$($attr:meta)?] $make:expr) => {
        $crate::secret_store_contract_tests!(@cases [$($attr)?] $make;
            missing_secret_is_none,
            put_get_and_replace,
            delete_is_idempotent,
            names_are_independent,
            a_closed_store_refuses_writes,
        );
    };
    (ignore = $reason:literal, $make:expr) => {
        $crate::secret_store_contract_tests!(@all [ignore = $reason] $make);
    };
    ($make:expr) => {
        $crate::secret_store_contract_tests!(@all [] $make);
    };
}

/// Generates one `#[tokio::test]` per [`transport`] contract case.
#[macro_export]
macro_rules! mail_transport_contract_tests {
    (@one [$($attr:meta)?] $make:expr; $case:ident) => {
        #[tokio::test]
        $(#[$attr])?
        async fn $case() {
            let fixture = $make;
            $crate::testing::contract::transport::$case(&fixture).await;
        }
    };
    // One `@one` per case: the optional attribute cannot repeat inside the
    // case repetition directly.
    (@cases $attr:tt $make:expr; $($case:ident),+ $(,)?) => {
        $( $crate::mail_transport_contract_tests!(@one $attr $make; $case); )+
    };
    (@all [$($attr:meta)?] $make:expr) => {
        $crate::mail_transport_contract_tests!(@cases [$($attr)?] $make;
            connect_and_list_folders,
            wrong_credentials_are_refused,
            unreachable_server_is_a_network_error,
            sending_is_checked_without_a_message,
            a_stopped_send_delivers_nothing,
            appended_message_is_fetched_whole,
            large_message_comes_as_header_only,
            large_message_lists_its_parts,
            flags_are_set_and_cleared,
            moving_messages_takes_them_to_the_target,
            moving_checks_uidvalidity_and_the_target,
            stale_uidvalidity_is_not_found,
            status_follows_new_mail,
            range_past_the_newest_uid_is_empty,
            reversed_range_is_empty,
            message_id_search_misses_and_refuses,
            uids_since_includes_new_mail,
            missing_folder_is_not_found,
            append_to_missing_folder_is_not_found,
            idle_returns_when_woken,
            idle_reports_mail_that_arrived_before_it,
            sent_mail_is_delivered,
        );
    };
    (ignore = $reason:literal, $make:expr) => {
        $crate::mail_transport_contract_tests!(@all [ignore = $reason] $make);
    };
    ($make:expr) => {
        $crate::mail_transport_contract_tests!(@all [] $make);
    };
}

/// Guards against a case being written but never run: every `pub async fn`
/// in the suites must be listed in its macro, and the other way round.
#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    const MACROS: &str = include_str!("mod.rs");

    /// Names of the `pub async fn` items in `sources`.
    fn case_functions(sources: &[&str]) -> BTreeSet<String> {
        sources
            .iter()
            .flat_map(|source| source.lines())
            .filter_map(|line| line.strip_prefix("pub async fn "))
            .map(|rest| rest.split('(').next().unwrap().to_owned())
            .collect()
    }

    /// The case names listed after `$crate::<macro_name>!(@cases`, up to
    /// the closing `);` (the list starts after the first `;`).
    fn listed_cases(macro_name: &str) -> BTreeSet<String> {
        let start = format!("$crate::{macro_name}!(@cases");
        let after = MACROS.split(&start).nth(1).expect("macro call not found");
        let list = after.split(");").next().unwrap();
        let list = list.split_once(';').unwrap().1;
        list.split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn every_store_case_is_listed_in_the_macro() {
        // Add new case files here; every `pub async fn` in a case file is a
        // contract case.
        let functions = case_functions(&[
            include_str!("store/account_deletion.rs"),
            include_str!("store/accounts.rs"),
            include_str!("store/blob_refs.rs"),
            include_str!("store/blocked_senders.rs"),
            include_str!("store/confirmed_senders.rs"),
            include_str!("store/conversations.rs"),
            include_str!("store/deletion.rs"),
            include_str!("store/drafts.rs"),
            include_str!("store/files.rs"),
            include_str!("store/image_senders.rs"),
            include_str!("store/ingest.rs"),
            include_str!("store/joined_addresses.rs"),
            include_str!("store/joined_drafts.rs"),
            include_str!("store/keys.rs"),
            include_str!("store/locks.rs"),
            include_str!("store/messages.rs"),
            include_str!("store/outbox.rs"),
            include_str!("store/own_addresses.rs"),
            include_str!("store/people.rs"),
            include_str!("store/reactions.rs"),
            include_str!("store/marks.rs"),
            include_str!("store/stars.rs"),
            include_str!("store/reused_ids.rs"),
            include_str!("store/settings.rs"),
            include_str!("store/sync.rs"),
            include_str!("store/templates.rs"),
        ]);
        assert_eq!(functions, listed_cases("store_contract_tests"));
    }

    #[test]
    fn every_archive_case_is_listed_in_the_macro() {
        let functions = case_functions(&[
            include_str!("archive/pending.rs"),
            include_str!("archive/restore.rs"),
            include_str!("archive/rows.rs"),
        ]);
        assert_eq!(functions, listed_cases("archive_contract_tests"));
    }

    #[test]
    fn every_blob_case_is_listed_in_the_macro() {
        let functions = case_functions(&[include_str!("blobs.rs")]);
        assert_eq!(functions, listed_cases("blob_store_contract_tests"));
    }

    #[test]
    fn every_secret_case_is_listed_in_the_macro() {
        let functions = case_functions(&[include_str!("secrets.rs")]);
        assert_eq!(functions, listed_cases("secret_store_contract_tests"));
    }

    #[test]
    fn every_transport_case_is_listed_in_the_macro() {
        let functions = case_functions(&[include_str!("transport.rs")]);
        assert_eq!(functions, listed_cases("mail_transport_contract_tests"));
    }

    #[test]
    fn every_search_case_is_listed_in_the_macro() {
        let functions = case_functions(&[include_str!("search.rs")]);
        assert_eq!(functions, listed_cases("search_contract_tests"));
    }
}
