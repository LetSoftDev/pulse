//! The lock of a conversation (ADR 0027), which closes with the first
//! encrypted message: cases of the [`Store`] contract.

use super::setup;
use crate::model::{
    Account, Conversation, ConversationKey, Encryption, Fingerprint, Lock, MessageContent, OwnKey,
    PublicKey,
};
use crate::ports::Store;
use crate::testing::fixtures::{account_at, addr, batch, incoming, mailbox};
use crate::{AccountId, ConversationId, MessageId, Timestamp};

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";

pub(super) async fn encryption_on(store: &dyn Store, account_id: AccountId) {
    let key = OwnKey {
        account_id,
        public: PublicKey {
            bytes: b"key".to_vec(),
            fingerprint: Fingerprint::new("AA".to_owned()),
        },
        created_at: Timestamp::from_millis(7),
    };
    store.add_own_key(&key).await.unwrap();
}

/// Stores mail from `from`, encrypted or not, in the chat with them.
async fn mail(
    store: &dyn Store,
    account: &Account,
    from: &str,
    encryption: Option<Encryption>,
) -> (MessageId, ConversationId) {
    let id = format!("{}@pulse.example", MessageId::new());
    let mut message = incoming(&id, from, &[account.address.as_str()], 1_000);
    message.encryption = encryption;
    let stored = store.ingest(&batch(account, vec![message], None)).await;
    let id = stored.unwrap().inserted[0];
    (id, store.message(id).await.unwrap().conversation_id)
}

async fn lock(store: &dyn Store, chat: ConversationId) -> Option<Lock> {
    store.conversation(chat).await.unwrap().lock
}

/// Read or not, one encrypted message is enough, in its own chat only.
pub async fn an_encrypted_message_closes_the_lock(store: &dyn Store) {
    let account = setup(store).await;
    encryption_on(store, account.id).await;
    let (_, anna) = mail(store, &account, ANNA, Some(Encryption::NoKey)).await;
    let (message, ben) = mail(store, &account, BEN, None).await;
    assert_eq!(lock(store, anna).await, Some(Lock::Closed));
    assert_eq!(lock(store, ben).await, None);

    // One that turns out to be encrypted once it is loaded.
    let content = MessageContent {
        encryption: Some(Encryption::Signed),
        ..MessageContent::default()
    };
    store.set_message_content(message, &content).await.unwrap();
    assert_eq!(lock(store, ben).await, Some(Lock::Closed));

    store.set_lock(anna, Lock::Open).await.unwrap();
    mail(store, &account, ANNA, Some(Encryption::Signed)).await;
    assert_eq!(lock(store, anna).await, Some(Lock::Open), "the user chose");
}

/// Without a key of one's own nothing can be encrypted, so nothing closes
/// until there is one.
pub async fn a_key_of_ones_own_closes_the_locks(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let locked = Some(Encryption::NoKey);
    let (_, anna) = mail(store, &account, ANNA, locked).await;
    let (_, ben) = mail(store, &account, BEN, None).await;
    let (_, open) = mail(store, &account, "carl@pulse.example", locked).await;
    let (_, elsewhere) = mail(store, &other, ANNA, locked).await;
    assert_eq!(lock(store, anna).await, None);
    store.set_lock(open, Lock::Open).await.unwrap();

    encryption_on(store, account.id).await;

    assert_eq!(lock(store, anna).await, Some(Lock::Closed));
    assert_eq!(lock(store, ben).await, None);
    assert_eq!(lock(store, open).await, Some(Lock::Open));
    assert_eq!(lock(store, elsewhere).await, None);
}

/// Clearing a chat must not make the next message go out in the clear. It
/// leaves nothing else: the user deleted it.
pub async fn a_closed_lock_outlives_its_chat(store: &dyn Store) {
    let account = setup(store).await;
    encryption_on(store, account.id).await;
    let now = Timestamp::from_millis(9_000);
    let reopened = async |peer: &str, set: Lock| -> Conversation {
        let (message, chat) = mail(store, &account, peer, None).await;
        store.set_lock(chat, set).await.unwrap();
        store.set_muted(chat, true).await.unwrap();
        store.delete_messages(&[message]).await.unwrap();
        store.delete_empty_conversation(chat).await.unwrap();
        let peer = mailbox(peer, None);
        store.open_direct(account.id, &peer, now).await.unwrap()
    };

    let anna = reopened(ANNA, Lock::Closed).await;
    assert_eq!((anna.lock, anna.muted), (Some(Lock::Closed), false));
    let ben = reopened(BEN, Lock::Open).await;
    assert_eq!(ben.lock, None);
}

/// The lock of a chat is known by its key, there or not.
pub async fn a_lock_is_found_by_the_key_of_its_chat(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let key = ConversationKey::Direct { peer: addr(ANNA) };
    let found = async |account: AccountId| store.lock_of(account, &key).await.unwrap();
    assert_eq!(found(account.id).await, None);
    let (message, chat) = mail(store, &account, ANNA, None).await;
    assert_eq!(found(account.id).await, None);
    store.set_lock(chat, Lock::Closed).await.unwrap();
    assert_eq!(found(account.id).await, Some(Lock::Closed));

    store.delete_messages(&[message]).await.unwrap();
    store.delete_empty_conversation(chat).await.unwrap();

    assert_eq!(found(account.id).await, Some(Lock::Closed));
    assert_eq!(found(other.id).await, None);
}
