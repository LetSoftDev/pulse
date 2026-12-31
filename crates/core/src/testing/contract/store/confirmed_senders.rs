//! Confirmed senders (ADR 0039): cases of the [`Store`] contract.

use super::joined_addresses::delete_account;
use super::setup;
use crate::ports::Store;
use crate::testing::fixtures::{account_at, addr};

/// Confirmed once and for every account, until there is none.
pub async fn confirmed_senders_go_with_the_last_account(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    assert!(store.confirmed_senders().await.unwrap().is_empty());
    let (anna, ben) = (addr("anna@home.example"), addr("ben@home.example"));
    for address in [&ben, &anna, &ben] {
        store.confirm_sender(address).await.unwrap();
    }
    let both = [anna, ben];
    assert_eq!(store.confirmed_senders().await.unwrap(), both);
    delete_account(store, &other).await;
    assert_eq!(store.confirmed_senders().await.unwrap(), both);
    delete_account(store, &account).await;
    assert!(store.confirmed_senders().await.unwrap().is_empty());
}
