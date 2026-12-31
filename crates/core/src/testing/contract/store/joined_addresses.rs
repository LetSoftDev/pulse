//! Addresses joined into one chat (ADR 0036): cases of the [`Store`]
//! contract.

use super::setup;
use crate::model::{
    Account, Category, ConversationKey, IncomingMessage, JoinedAddress, Lock, PendingChoice,
};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account_at, addr, batch, incoming, mailbox};
use crate::views::ChatListQuery;
use crate::{ConversationId, CoreError, MessageId, Timestamp};

pub(super) const WORK: &str = "anna@work.example";
pub(super) const HOME: &str = "anna@home.example";
const OLD: &str = "anna@old.example";
const BEN: &str = "ben@pulse.example";

/// Stores `messages`; their ids.
pub(super) async fn stored(
    store: &dyn Store,
    account: &Account,
    messages: Vec<IncomingMessage>,
) -> Vec<MessageId> {
    let outcome = store.ingest(&batch(account, messages, None)).await;
    outcome.unwrap().inserted
}

/// A letter from `from` to the user.
pub(super) fn letter(id: &str, from: &str, date: i64) -> IncomingMessage {
    incoming(&format!("{id}@mail.example"), from, &[OWNER], date)
}

/// One from the user to `to`.
pub(super) fn sent(id: &str, to: &str, date: i64) -> IncomingMessage {
    incoming(&format!("{id}@mail.example"), OWNER, &[to], date)
}

pub(super) async fn chat_of(store: &dyn Store, message: MessageId) -> ConversationId {
    store.message(message).await.unwrap().conversation_id
}

pub(super) async fn join(store: &dyn Store, address: &str, other: &str) -> Vec<ConversationId> {
    let joined = store.join_addresses(&addr(address), &addr(other)).await;
    joined.unwrap()
}

pub(super) async fn separate(store: &dyn Store, address: &str) -> Vec<ConversationId> {
    store.separate_address(&addr(address)).await.unwrap()
}

pub(super) async fn is_gone(store: &dyn Store, chat: ConversationId) -> bool {
    matches!(store.conversation(chat).await, Err(CoreError::NotFound(_)))
}

fn entry(address: &str, main: &str) -> JoinedAddress {
    JoinedAddress {
        address: addr(address),
        main: addr(main),
    }
}

/// Old mail and new, whichever address it names; and back.
pub async fn joined_addresses_share_a_chat_until_separated(store: &dyn Store) {
    let account = setup(store).await;
    let mut from_home = letter("h1", HOME, 2_000);
    from_home.from = mailbox(HOME, Some("Anna at home"));
    let mut from_work = letter("w1", WORK, 1_000);
    from_work.from = mailbox(WORK, Some("Anna Novak"));
    let mail = vec![from_work, from_home, sent("h2", HOME, 3_000)];
    let mut ids = stored(store, &account, mail).await;
    let (work, home) = (chat_of(store, ids[0]).await, chat_of(store, ids[1]).await);
    assert_ne!(work, home);

    let changed = join(store, WORK, HOME).await;
    assert!(changed.contains(&work));
    assert!(join(store, HOME, WORK).await.is_empty(), "they are one");
    assert!(is_gone(store, home).await);
    let mut again = letter("h3", HOME, 4_000);
    again.from = mailbox(HOME, Some("Anna at home"));
    ids.extend(stored(store, &account, vec![again]).await);
    assert_eq!(store.message_ids(work).await.unwrap(), ids);
    let chat = store.conversation(work).await.unwrap();
    assert_eq!((chat.stats.message_count, chat.unread_count), (4, 3));
    assert_eq!(chat.title.as_deref(), Some("Anna Novak"));
    let anywhere = mailbox(HOME, None);
    let now = Timestamp::from_millis(5_000);
    let opened = store.open_direct(account.id, &anywhere, now).await.unwrap();
    assert_eq!(opened.id, work);
    let chats = ChatListQuery::new(Category::Chat);
    let rows = store.chat_list(&chats).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (&rows[0].peer, &rows[0].joined),
        (&Some(addr(WORK)), &vec![addr(HOME)])
    );
    assert_eq!(store.contacts("", 10).await.unwrap().len(), 2);
    let known = store.correspondence(&addr(HOME), 1).await.unwrap();
    assert_eq!(known.first_message_at, Some(Timestamp::from_millis(1_000)));

    let changed = separate(store, HOME).await;
    assert!(changed.contains(&work));
    assert!(separate(store, HOME).await.is_empty());
    let home = chat_of(store, ids[1]).await;
    assert_eq!(store.message_ids(work).await.unwrap(), ids[..1]);
    assert_eq!(store.message_ids(home).await.unwrap(), ids[1..]);
    let chat = store.conversation(home).await.unwrap();
    assert_eq!(chat.title.as_deref(), Some("Anna at home"));
    assert_eq!((chat.stats.message_count, chat.unread_count), (3, 2));
    assert!(store.joined_addresses().await.unwrap().is_empty());
}

/// Separating the address the chat is kept under leaves the others together.
pub async fn the_main_address_can_be_separated(store: &dyn Store) {
    let account = setup(store).await;
    let mail = vec![
        letter("w", WORK, 1_000),
        letter("h", HOME, 2_000),
        letter("o", OLD, 3_000),
    ];
    let ids = stored(store, &account, mail).await;
    join(store, WORK, HOME).await;
    join(store, WORK, OLD).await;
    let joined = [entry(HOME, WORK), entry(OLD, WORK)];
    assert_eq!(store.joined_addresses().await.unwrap(), joined);
    separate(store, WORK).await;
    assert_eq!(store.joined_addresses().await.unwrap(), [entry(OLD, HOME)]);
    let others = chat_of(store, ids[1]).await;
    assert_eq!(chat_of(store, ids[2]).await, others);
    assert_ne!(chat_of(store, ids[0]).await, others);
    let key = store.conversation(others).await.unwrap().key;
    assert_eq!(key, ConversationKey::Direct { peer: addr(HOME) });
}

/// Every account has a chat of its own with the person, also one that knows
/// them only by the other address.
pub async fn joined_addresses_are_one_on_every_account(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let here = stored(store, &account, vec![letter("w", WORK, 1_000)]).await[0];
    let mail = incoming("h@mail.example", HOME, &["other@pulse.example"], 2_000);
    let there = stored(store, &other, vec![mail]).await[0];
    join(store, WORK, HOME).await;
    let chat = store
        .conversation(chat_of(store, there).await)
        .await
        .unwrap();
    assert_eq!(chat.key.peer(), Some(&addr(WORK)));
    assert_eq!(chat.account_id, other.id);
    assert_ne!(chat_of(store, here).await, chat.id);

    separate(store, HOME).await;
    let chat = store
        .conversation(chat_of(store, there).await)
        .await
        .unwrap();
    assert_eq!(chat.key.peer(), Some(&addr(HOME)));
    let chats = store.direct_conversations().await.unwrap();
    assert_eq!(chats.len(), 2, "no empty chat is left");
}

/// Nothing the user set gets lost, and a closed lock wins; both chats go on
/// with it.
pub async fn joined_chats_share_what_the_user_set(store: &dyn Store) {
    let account = setup(store).await;
    let mail = vec![letter("w", WORK, 1_000), letter("h", HOME, 2_000)];
    let ids = stored(store, &account, mail).await;
    let (work, home) = (chat_of(store, ids[0]).await, chat_of(store, ids[1]).await);
    store.set_muted(work, true).await.unwrap();
    store.set_pinned(home, true).await.unwrap();
    store.set_lock(home, Lock::Closed).await.unwrap();
    join(store, WORK, HOME).await;
    let chat = store.conversation(work).await.unwrap();
    assert_eq!((chat.pinned, chat.muted), (true, false));
    assert_eq!(chat.lock, Some(Lock::Closed));

    store.set_archived(work, true).await.unwrap();
    store
        .set_category(work, Some(Category::OtherMail))
        .await
        .unwrap();
    separate(store, HOME).await;
    for message in ids {
        let chat = chat_of(store, message).await;
        let chat = store.conversation(chat).await.unwrap();
        assert!(chat.archived);
        assert_eq!(chat.category, Category::OtherMail);
        assert_eq!(chat.lock, Some(Lock::Closed));
    }
}

/// A closed lock holds for the other address, also before there is a chat.
pub async fn a_closed_lock_that_waits_is_joined_and_separated(store: &dyn Store) {
    let account = setup(store).await;
    let direct = |peer: &str| ConversationKey::Direct { peer: addr(peer) };
    let ids = stored(
        store,
        &account,
        vec![letter("w", WORK, 1_000), letter("h", HOME, 2_000)],
    )
    .await;
    let home = chat_of(store, ids[1]).await;
    store.set_lock(home, Lock::Closed).await.unwrap();
    store.delete_messages(&ids[1..]).await.unwrap();
    store.delete_empty_conversation(home).await.unwrap();

    join(store, WORK, HOME).await;
    let work = chat_of(store, ids[0]).await;
    let chat = store.conversation(work).await.unwrap();
    assert_eq!(chat.lock, Some(Lock::Closed));
    separate(store, HOME).await;
    for peer in [WORK, HOME] {
        let lock = store.lock_of(account.id, &direct(peer)).await.unwrap();
        assert_eq!(lock, Some(Lock::Closed), "{peer}");
    }

    // Neither has a chat: what waits is joined and separated too.
    store.delete_messages(&ids[..1]).await.unwrap();
    store.delete_empty_conversation(work).await.unwrap();
    join(store, WORK, HOME).await;
    let choices = store.archive_rows().await.unwrap().choices;
    assert_eq!(choices, [PendingChoice::locked(account.id, direct(WORK))]);
    let lock = store.lock_of(account.id, &direct(HOME)).await.unwrap();
    assert_eq!(lock, Some(Lock::Closed));
    separate(store, WORK).await;
    for peer in [WORK, HOME] {
        let lock = store.lock_of(account.id, &direct(peer)).await.unwrap();
        assert_eq!(lock, Some(Lock::Closed), "{peer}");
    }
}

/// All of a person's addresses are blocked, or none.
pub async fn a_person_is_blocked_with_every_address(store: &dyn Store) {
    let account = setup(store).await;
    let mail = vec![letter("w", WORK, 1_000), letter("h", HOME, 2_000)];
    let ids = stored(store, &account, mail).await;
    store.block_sender(&addr(HOME)).await.unwrap();
    join(store, WORK, HOME).await;
    assert!(store.blocked_senders().await.unwrap().is_empty());
    let chat = chat_of(store, ids[0]).await;
    assert!(!store.conversation(chat).await.unwrap().archived);

    store.block_sender(&addr(HOME)).await.unwrap();
    assert_eq!(store.blocked_senders().await.unwrap().len(), 2);
    stored(store, &account, vec![letter("w2", WORK, 3_000)]).await;
    assert!(store.conversation(chat).await.unwrap().archived);
    assert_eq!(store.unread_in_chats().await.unwrap(), 0);

    separate(store, HOME).await;
    assert_eq!(store.blocked_senders().await.unwrap().len(), 2);
    for id in ids {
        let chat = chat_of(store, id).await;
        assert!(store.conversation(chat).await.unwrap().archived);
    }
    join(store, WORK, HOME).await;
    assert_eq!(store.blocked_senders().await.unwrap().len(), 2);
    store.unblock_sender(&addr(WORK)).await.unwrap();
    assert!(store.blocked_senders().await.unwrap().is_empty());
    assert!(!store.conversation(chat).await.unwrap().archived);
}

/// Once an address is the user's own, it is nobody else's.
pub async fn an_own_address_is_never_joined(store: &dyn Store) {
    let account = setup(store).await;
    let refused = store.join_addresses(&addr(WORK), &addr(OWNER)).await;
    assert!(matches!(refused, Err(CoreError::Validation(_))));
    let mail = vec![
        letter("w", WORK, 1_000),
        letter("h", HOME, 2_000),
        letter("o", OLD, 3_000),
    ];
    let ids = stored(store, &account, mail).await;
    join(store, WORK, HOME).await;
    join(store, WORK, OLD).await;
    let mine = Account {
        aliases: vec![addr(WORK)],
        ..account
    };
    store.update_account(&mine).await.unwrap();
    assert_eq!(store.joined_addresses().await.unwrap(), [entry(OLD, HOME)]);
    let mut keys = Vec::new();
    for id in ids {
        let chat = store.conversation(chat_of(store, id).await).await.unwrap();
        keys.push(chat.key.peer().unwrap().as_str().to_owned());
    }
    assert_eq!(keys, [OWNER, HOME, HOME]);
    store.insert_account(&account_at(OLD)).await.unwrap();
    assert!(store.joined_addresses().await.unwrap().is_empty());
}

/// The user's choice outlives the chat, and any account but the last.
pub async fn joined_addresses_go_with_the_last_account(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let mail = vec![letter("w", WORK, 1_000), letter("h", HOME, 2_000)];
    let ids = stored(store, &account, mail).await;
    let ben = stored(store, &account, vec![letter("b", BEN, 1_000)]).await[0];
    join(store, WORK, HOME).await;
    let chat = chat_of(store, ids[0]).await;
    store.delete_messages(&ids).await.unwrap();
    store.delete_empty_conversation(chat).await.unwrap();
    assert_eq!(store.contacts("", 10).await.unwrap().len(), 1);
    delete_account(store, &other).await;
    assert_eq!(store.joined_addresses().await.unwrap(), [entry(HOME, WORK)]);
    // The next letter opens it again, with the person in the contacts.
    let again = stored(store, &account, vec![letter("h2", HOME, 3_000)]).await[0];
    let chat = store
        .conversation(chat_of(store, again).await)
        .await
        .unwrap();
    assert_eq!(chat.key.peer(), Some(&addr(WORK)));
    assert_eq!(store.contacts("", 10).await.unwrap().len(), 3);
    assert_ne!(chat_of(store, ben).await, chat.id);

    delete_account(store, &account).await;
    assert!(store.joined_addresses().await.unwrap().is_empty());
}

pub(super) async fn delete_account(store: &dyn Store, account: &Account) {
    store.begin_account_deletion(account.id).await.unwrap();
    while !store
        .delete_account_batch(account.id, 10)
        .await
        .unwrap()
        .done
    {}
}
