//! Remembered remote images: cases of the [`Store`] contract.

use super::setup;
use crate::model::ImageSender;
use crate::ports::Store;
use crate::testing::fixtures::account_at;
use crate::{AccountId, CoreError, EmailAddress};

fn sender(account_id: AccountId, address: &str) -> ImageSender {
    ImageSender {
        account_id,
        address: EmailAddress::parse(address).unwrap(),
    }
}

/// A choice holds for its account and sender only, repeated or not, until
/// it is taken back.
pub async fn image_senders_are_remembered_per_account(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let shop = sender(account.id, "news@shop.example");
    let bank = sender(account.id, "info@bank.example");
    let elsewhere = sender(other.id, "news@shop.example");
    assert!(!store.loads_images_from(&shop).await.unwrap());
    assert_eq!(store.image_senders().await.unwrap(), []);

    for chosen in [&shop, &shop, &bank] {
        store.set_loads_images_from(chosen, true).await.unwrap();
    }
    assert!(store.loads_images_from(&shop).await.unwrap());
    assert!(!store.loads_images_from(&elsewhere).await.unwrap());
    assert_eq!(
        store.image_senders().await.unwrap(),
        [bank.clone(), shop.clone()],
        "by address"
    );

    for _ in 0..2 {
        store.set_loads_images_from(&shop, false).await.unwrap();
    }
    assert!(!store.loads_images_from(&shop).await.unwrap());
    assert_eq!(store.image_senders().await.unwrap(), [bank]);
}

/// The choices go with their account, and are not listed while it is being
/// deleted; an unknown account has none and takes none.
pub async fn image_senders_go_with_their_account(store: &dyn Store) {
    let account = setup(store).await;
    let shop = sender(account.id, "news@shop.example");
    store.set_loads_images_from(&shop, true).await.unwrap();

    store.begin_account_deletion(account.id).await.unwrap();
    assert_eq!(store.image_senders().await.unwrap(), []);
    while !store
        .delete_account_batch(account.id, 100)
        .await
        .unwrap()
        .done
    {}

    assert!(!store.loads_images_from(&shop).await.unwrap());
    let refused = store.set_loads_images_from(&shop, true).await;
    assert!(
        matches!(refused, Err(CoreError::NotFound(_))),
        "{refused:?}"
    );
}
