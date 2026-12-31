//! [`Store`] contract (spec §3, §3.1, §4), grouped by area. Every `pub`
//! function is one case; the list lives in `store_contract_tests!`.

use crate::model::Account;
use crate::ports::Store;
use crate::testing::fixtures::account;

mod account_deletion;
mod accounts;
mod blob_refs;
mod blocked_senders;
mod confirmed_senders;
mod conversations;
mod deletion;
mod drafts;
mod files;
mod image_senders;
mod ingest;
mod joined_addresses;
mod joined_drafts;
mod keys;
mod locks;
mod marks;
mod messages;
mod outbox;
mod own_addresses;
mod people;
mod reactions;
mod reused_ids;
mod settings;
mod stars;
mod sync;
mod templates;

pub use account_deletion::*;
pub use accounts::*;
pub use blob_refs::*;
pub use blocked_senders::*;
pub use confirmed_senders::*;
pub use conversations::*;
pub use deletion::*;
pub use drafts::*;
pub use files::*;
pub use image_senders::*;
pub use ingest::*;
pub use joined_addresses::*;
pub use joined_drafts::*;
pub use keys::*;
pub use locks::*;
pub use marks::*;
pub use messages::*;
pub use outbox::*;
pub use own_addresses::*;
pub use people::*;
pub use reactions::*;
pub use reused_ids::*;
pub use settings::*;
pub use stars::*;
pub use sync::*;
pub use templates::*;

/// Connects a fresh account: the starting point of most cases.
async fn setup(store: &dyn Store) -> Account {
    let account = account();
    store.insert_account(&account).await.unwrap();
    account
}
