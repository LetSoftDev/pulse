//! Account and contact cases of the [`Store`] contract.

use super::setup;
use crate::model::{
    Account, AuthMethod, Category, Endpoint, FolderCursor, ProviderKind, SecretRef, Security,
};
use crate::ports::Store;
use crate::testing::delete_whole;
use crate::testing::fixtures::{OWNER, account, account_at, batch, incoming, mailbox};
use crate::views::ChatListQuery;
use crate::{AccountId, CoreError, Timestamp};

/// Accounts can be stored, read, listed and deleted; addresses are unique.
pub async fn account_roundtrip(store: &dyn Store) {
    let account = account();
    store.insert_account(&account).await.unwrap();
    assert_eq!(store.account(account.id).await.unwrap(), account);
    assert_eq!(store.accounts().await.unwrap(), vec![account.clone()]);
    let duplicate = Account {
        id: AccountId::new(),
        ..account.clone()
    };
    assert!(matches!(
        store.insert_account(&duplicate).await,
        Err(CoreError::Validation(_))
    ));
    delete_whole(store, account.id, 2).await.unwrap();
    assert!(matches!(
        store.account(account.id).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        delete_whole(store, account.id, 2).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Deleting an account removes its conversations, messages and contacts.
pub async fn delete_account_removes_its_data(store: &dyn Store) {
    let account = setup(store).await;
    let message = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();

    delete_whole(store, account.id, 2).await.unwrap();
    assert!(matches!(
        store.conversation(outcome.conversations[0]).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store.message(outcome.inserted[0]).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(store.contacts("anna", 10).await.unwrap().is_empty());
    assert!(
        store
            .chat_list(&ChatListQuery::new(Category::Chat))
            .await
            .unwrap()
            .is_empty()
    );
}

/// Contacts are found by name or address and sorted by display name.
pub async fn contacts_are_searchable_by_name_and_address(store: &dyn Store) {
    let account = setup(store).await;
    let now = Timestamp::from_millis(5);
    store
        .open_direct(
            account.id,
            &mailbox("julia@pulse.example", Some("Julia")),
            now,
        )
        .await
        .unwrap();
    store
        .open_direct(account.id, &mailbox("anna@pulse.example", None), now)
        .await
        .unwrap();

    let all = store.contacts("", 10).await.unwrap();
    let names: Vec<_> = all
        .iter()
        .map(|contact| contact.display_name().to_owned())
        .collect();
    assert_eq!(names, vec!["anna@pulse.example", "Julia"]);
    assert_eq!(store.contacts("JUL", 10).await.unwrap().len(), 1);
    assert_eq!(store.contacts("pulse.example", 1).await.unwrap().len(), 1);
}

/// Deleting one account keeps the other account's data and the contacts it
/// still needs; only contacts nobody refers to any more disappear.
pub async fn delete_account_keeps_shared_contacts_and_other_accounts(store: &dyn Store) {
    let doomed = setup(store).await;
    let kept = account_at("second@pulse.example");
    store.insert_account(&kept).await.unwrap();

    let from_anna = |id: &str, owner: &str| incoming(id, "anna@pulse.example", &[owner], 1_000);
    let from_marek = incoming("m1@pulse.example", "marek@pulse.example", &[OWNER], 2_000);
    store
        .ingest(&batch(
            &doomed,
            vec![from_anna("a1@pulse.example", OWNER), from_marek],
            None,
        ))
        .await
        .unwrap();
    let survivor = store
        .ingest(&batch(
            &kept,
            vec![from_anna("a2@pulse.example", "second@pulse.example")],
            None,
        ))
        .await
        .unwrap();

    delete_whole(store, doomed.id, 2).await.unwrap();

    assert_eq!(store.contacts("anna", 10).await.unwrap().len(), 1);
    assert!(store.contacts("marek", 10).await.unwrap().is_empty());
    let conversation = store.conversation(survivor.conversations[0]).await.unwrap();
    assert_eq!(conversation.account_id, kept.id);
    assert_eq!(
        store
            .message(survivor.inserted[0])
            .await
            .unwrap()
            .account_id,
        kept.id
    );
    assert_eq!(
        store
            .chat_list(&ChatListQuery::new(Category::Chat))
            .await
            .unwrap()
            .len(),
        1
    );
}

/// A longer history opens a finished backfill again where it ended, in
/// this account only; a shorter one, or another name, does not.
pub async fn a_longer_history_backfills_again(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("second@pulse.example");
    store.insert_account(&other).await.unwrap();
    for owner in [&account, &other] {
        let mut done = FolderCursor::new(owner.id, "INBOX", 7, 1_000);
        done.record_backfill(900, true);
        let empty = FolderCursor::new(owner.id, "Sent", 7, 1);
        let mut complete = FolderCursor::new(owner.id, "Lists", 7, 50);
        complete.record_backfill(1, true);
        for cursor in [done, empty, complete] {
            store
                .ingest(&batch(owner, Vec::new(), Some(cursor)))
                .await
                .unwrap();
        }
    }
    let done = async |id| {
        let cursor = store.cursor(id, "INBOX").await.unwrap().unwrap();
        assert_eq!((cursor.high_uid, cursor.low_uid), (999, Some(900)));
        cursor.backfill_done
    };
    let with = |days| Account {
        history_days: days,
        ..account.clone()
    };

    store.update_account(&with(Some(30))).await.unwrap();
    assert!(done(account.id).await, "shorter");
    store.update_account(&with(Some(365))).await.unwrap();
    assert!(!done(account.id).await, "longer");
    assert!(done(other.id).await, "another account");
    for whole in ["Sent", "Lists"] {
        let cursor = store.cursor(account.id, whole).await.unwrap().unwrap();
        assert!(cursor.backfill_done, "nothing is left in {whole}");
    }
}

/// Settings can change; the address and creation time cannot.
pub async fn update_account_changes_settings_but_not_identity(store: &dyn Store) {
    let account = setup(store).await;
    let changed = Account {
        display_name: Some("Work".into()),
        provider: ProviderKind::Outlook,
        imap: Endpoint {
            host: "imap.work.example".into(),
            port: 143,
            security: Security::StartTls,
        },
        smtp: Endpoint {
            host: "smtp.work.example".into(),
            port: 587,
            security: Security::StartTls,
        },
        auth: AuthMethod::OAuth2(SecretRef::for_account(account.id)),
        history_days: None,
        login: Some("me-at-work".into()),
        created_at: Timestamp::from_millis(99),
        ..account.clone()
    };
    store.update_account(&changed).await.unwrap();
    let stored = store.account(account.id).await.unwrap();
    assert_eq!(
        stored,
        Account {
            created_at: account.created_at,
            ..changed.clone()
        }
    );

    let moved = Account {
        address: crate::testing::fixtures::addr("other@pulse.example"),
        ..changed.clone()
    };
    assert!(matches!(
        store.update_account(&moved).await,
        Err(CoreError::Validation(_))
    ));
    let missing = Account {
        id: AccountId::new(),
        ..changed
    };
    assert!(matches!(
        store.update_account(&missing).await,
        Err(CoreError::NotFound(_))
    ));
}
