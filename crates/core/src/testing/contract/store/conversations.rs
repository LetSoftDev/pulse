//! Conversation and chat-list cases of the [`Store`] contract.

use super::setup;
use crate::model::{Category, CategorySource, Direction, Lock, MessageStatus, Reminder};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, batch, incoming, mailbox};
use crate::views::{ChatListQuery, preview_of};
use crate::{AccountId, ConversationId, CoreError, Timestamp};

/// A category chosen by the user survives new mail until reset.
pub async fn manual_category_is_sticky(store: &dyn Store) {
    let account = setup(store).await;
    let mut news = incoming("n1@pulse.example", "news@shop.example", &[OWNER], 1_000);
    news.headers.list_unsubscribe = true;
    let mut more_news = incoming("n2@pulse.example", "news@shop.example", &[OWNER], 2_000);
    more_news.headers.list_unsubscribe = true;
    let id = store
        .ingest(&batch(&account, vec![news], None))
        .await
        .unwrap()
        .conversations[0];

    store.set_category(id, Some(Category::Chat)).await.unwrap();
    store
        .ingest(&batch(&account, vec![more_news], None))
        .await
        .unwrap();
    let conversation = store.conversation(id).await.unwrap();
    assert_eq!(conversation.category, Category::Chat);
    assert_eq!(conversation.category_source, CategorySource::Manual);

    store.set_category(id, None).await.unwrap();
    let conversation = store.conversation(id).await.unwrap();
    assert_eq!(conversation.category, Category::Newsletter);
    assert_eq!(conversation.category_source, CategorySource::Auto);
    assert!(matches!(
        store.set_category(ConversationId::new(), None).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Archiving hides a conversation; new incoming mail brings it back.
pub async fn incoming_message_unarchives(store: &dyn Store) {
    let account = setup(store).await;
    let first = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let id = store
        .ingest(&batch(&account, vec![first], None))
        .await
        .unwrap()
        .conversations[0];

    store.set_archived(id, true).await.unwrap();
    let chats = ChatListQuery::new(Category::Chat);
    assert!(store.chat_list(&chats).await.unwrap().is_empty());
    assert_eq!(
        store
            .chat_list(&chats.clone().archived())
            .await
            .unwrap()
            .len(),
        1
    );

    let second = incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
    store
        .ingest(&batch(&account, vec![second], None))
        .await
        .unwrap();
    assert_eq!(store.chat_list(&chats).await.unwrap().len(), 1);
    // Names repeat and can be made up: the list says whom a chat is with.
    let peer = store.chat_list(&chats).await.unwrap()[0].peer.clone();
    assert_eq!(peer.unwrap().as_str(), "anna@pulse.example");
    assert!(matches!(
        store.set_archived(ConversationId::new(), true).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Chat rows say whether the chat is archived and whether its category was
/// chosen by hand, so the chat menu offers the right actions.
pub async fn chat_rows_say_archived_and_manual(store: &dyn Store) {
    let account = setup(store).await;
    let anna = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let id = store
        .ingest(&batch(&account, vec![anna], None))
        .await
        .unwrap()
        .conversations[0];
    let chats = ChatListQuery::new(Category::Chat);
    let row = &store.chat_list(&chats).await.unwrap()[0];
    assert!(!row.archived);
    assert!(!row.manual_category);

    store.set_archived(id, true).await.unwrap();
    let row = &store.chat_list(&chats.clone().archived()).await.unwrap()[0];
    assert!(row.archived);

    store.set_archived(id, false).await.unwrap();
    store.set_category(id, Some(Category::Chat)).await.unwrap();
    let row = &store.chat_list(&chats).await.unwrap()[0];
    assert!(!row.archived);
    assert!(row.manual_category);
}

/// Marking read returns exactly the unread incoming messages, oldest first.
pub async fn mark_read_returns_unread_messages(store: &dyn Store) {
    let account = setup(store).await;
    let first = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let second = incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
    let mut already_read = incoming("a3@pulse.example", "anna@pulse.example", &[OWNER], 3_000);
    already_read.seen = true;
    let outcome = store
        .ingest(&batch(&account, vec![first, second, already_read], None))
        .await
        .unwrap();
    let id = outcome.conversations[0];
    assert_eq!(store.conversation(id).await.unwrap().unread_count, 2);

    assert_eq!(
        store.mark_read(id).await.unwrap(),
        outcome.inserted[..2].to_vec()
    );
    assert_eq!(store.conversation(id).await.unwrap().unread_count, 0);
    assert!(store.mark_read(id).await.unwrap().is_empty());
    assert!(
        store
            .messages_page(id, None, 10)
            .await
            .unwrap()
            .iter()
            .all(|message| message.seen)
    );
    assert!(matches!(
        store.mark_read(ConversationId::new()).await,
        Err(CoreError::NotFound(_))
    ));
}

/// "New chat" creates one empty chat per person, listed under Chats.
pub async fn open_direct_is_idempotent_and_listed(store: &dyn Store) {
    let account = setup(store).await;
    let julia = mailbox("julia@pulse.example", Some("Julia"));
    let first = store
        .open_direct(account.id, &julia, Timestamp::from_millis(5))
        .await
        .unwrap();
    let second = store
        .open_direct(account.id, &julia, Timestamp::from_millis(6))
        .await
        .unwrap();
    assert_eq!(first.id, second.id);
    assert_eq!(first.category, Category::Chat);

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].title.as_deref(), Some("Julia"));
    assert_eq!(chats[0].preview, None);
    assert_eq!(chats[0].last_status, None);
    let missing = store
        .open_direct(AccountId::new(), &julia, Timestamp::from_millis(7))
        .await;
    assert!(matches!(missing, Err(CoreError::NotFound(_))));
}

/// The chat list is ordered by activity, filtered by category and account,
/// limited, and shows the newest message.
pub async fn chat_list_orders_by_activity_and_filters(store: &dyn Store) {
    let account = setup(store).await;
    let anna = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let marek = incoming("m1@pulse.example", "marek@pulse.example", &[OWNER], 2_000);
    let mut news = incoming("n1@pulse.example", "news@shop.example", &[OWNER], 3_000);
    news.headers.list_unsubscribe = true;
    store
        .ingest(&batch(&account, vec![anna, marek, news], None))
        .await
        .unwrap();

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    let titles: Vec<_> = chats
        .iter()
        .map(|item| item.title.clone().unwrap())
        .collect();
    assert_eq!(titles, vec!["marek@pulse.example", "anna@pulse.example"]);
    assert_eq!(
        chats[0].preview.as_deref(),
        Some("Body of m1@pulse.example")
    );
    assert_eq!(chats[0].last_direction, Some(Direction::Incoming));
    assert_eq!(chats[0].last_status, Some(MessageStatus::Received));
    assert_eq!(chats[0].unread_count, 1);
    assert_eq!(chats[0].account_id, account.id);

    assert_eq!(
        store
            .chat_list(&ChatListQuery::new(Category::Newsletter))
            .await
            .unwrap()
            .len(),
        1
    );
    let limited = ChatListQuery {
        limit: 1,
        ..ChatListQuery::new(Category::Chat)
    };
    assert_eq!(store.chat_list(&limited).await.unwrap().len(), 1);
    let other_account = ChatListQuery {
        account: Some(AccountId::new()),
        ..ChatListQuery::new(Category::Chat)
    };
    assert!(store.chat_list(&other_account).await.unwrap().is_empty());
}

/// Unread messages come back oldest first however they were stored, and
/// messages we sent are never among them.
pub async fn mark_read_is_oldest_first_and_skips_outgoing(store: &dyn Store) {
    let account = setup(store).await;
    let newer = incoming("a3@pulse.example", "anna@pulse.example", &[OWNER], 3_000);
    let sent = incoming("s2@pulse.example", OWNER, &["anna@pulse.example"], 2_000);
    let older = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let outcome = store
        .ingest(&batch(&account, vec![newer, sent, older], None))
        .await
        .unwrap();
    let id = outcome.conversations[0];

    let returned = store.mark_read(id).await.unwrap();
    assert_eq!(returned, vec![outcome.inserted[2], outcome.inserted[0]]);
}

/// "New chat" with a new name renames the chat; later mail without a name
/// never erases a known name.
pub async fn open_direct_refreshes_title_and_ingest_keeps_known_name(store: &dyn Store) {
    let account = setup(store).await;
    let now = Timestamp::from_millis(5);
    let first = store
        .open_direct(
            account.id,
            &mailbox("julia@pulse.example", Some("Julia")),
            now,
        )
        .await
        .unwrap();
    let renamed = store
        .open_direct(
            account.id,
            &mailbox("julia@pulse.example", Some("Julia Smith")),
            now,
        )
        .await
        .unwrap();
    assert_eq!(renamed.id, first.id);
    assert_eq!(renamed.title.as_deref(), Some("Julia Smith"));
    assert_eq!(
        store.conversation(first.id).await.unwrap().title.as_deref(),
        Some("Julia Smith")
    );

    // `incoming` gives the sender no name.
    let message = incoming("j1@pulse.example", "julia@pulse.example", &[OWNER], 1_000);
    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    assert_eq!(outcome.conversations, vec![first.id]);
    assert_eq!(
        store.conversation(first.id).await.unwrap().title.as_deref(),
        Some("Julia Smith")
    );
    let contacts = store.contacts("julia", 10).await.unwrap();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].name.as_deref(), Some("Julia Smith"));
}

/// An empty chat sorts by its creation time among chats with messages.
pub async fn chat_list_orders_empty_conversations_by_creation_time(store: &dyn Store) {
    let account = setup(store).await;
    let anna = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let marek = incoming("m1@pulse.example", "marek@pulse.example", &[OWNER], 9_000);
    store
        .ingest(&batch(&account, vec![anna, marek], None))
        .await
        .unwrap();
    store
        .open_direct(
            account.id,
            &mailbox("julia@pulse.example", Some("Julia")),
            Timestamp::from_millis(5_000),
        )
        .await
        .unwrap();

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    let titles: Vec<_> = chats
        .iter()
        .map(|item| item.title.clone().unwrap())
        .collect();
    assert_eq!(
        titles,
        vec!["marek@pulse.example", "Julia", "anna@pulse.example"]
    );
}

/// The preview is cut from the newest message by date (not by storage
/// order) the way [`preview_of`] cuts it.
pub async fn chat_list_preview_is_latest_message_truncated(store: &dyn Store) {
    let account = setup(store).await;
    let long_body = "word ".repeat(100);
    let mut newest = incoming("n@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
    newest.body_text = long_body.clone();
    let oldest = incoming("o@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    store
        .ingest(&batch(&account, vec![newest, oldest], None))
        .await
        .unwrap();

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    let preview = chats[0].preview.clone().unwrap();
    assert_eq!(preview, preview_of(&long_body));
    assert!(preview.ends_with('…'));
    assert!(preview.chars().count() < long_body.chars().count());
}

/// Pinned chats come before newer ones, newest first among themselves;
/// archiving unpins for good; a mute shows in the row and stays.
pub async fn pinned_chats_come_first_and_archiving_unpins(store: &dyn Store) {
    let account = setup(store).await;
    let mut ids = Vec::new();
    for (index, peer) in ["anna", "bob", "carl"].iter().enumerate() {
        let peer = mailbox(&format!("{peer}@pulse.example"), None);
        let at = Timestamp::from_millis(i64::try_from(index).unwrap());
        let chat = store.open_direct(account.id, &peer, at).await.unwrap();
        ids.push(chat.id);
    }
    let [anna, bob, carl] = ids[..] else {
        unreachable!("three chats");
    };
    let listed = async |query: ChatListQuery| -> Vec<_> {
        let rows = store.chat_list(&query).await.unwrap();
        rows.iter()
            .map(|row| (row.conversation_id, row.pinned, row.muted))
            .collect()
    };
    let main = ChatListQuery::new(Category::Chat);
    store.set_pinned(anna, true).await.unwrap();
    store.set_pinned(bob, true).await.unwrap();
    store.set_muted(anna, true).await.unwrap();
    assert_eq!(
        listed(main.clone()).await,
        [(bob, true, false), (anna, true, true), (carl, false, false)]
    );

    store.set_archived(anna, true).await.unwrap();
    assert_eq!(listed(main.clone().archived()).await, [(anna, false, true)]);
    store.set_archived(anna, false).await.unwrap();
    assert_eq!(
        listed(main).await,
        [
            (bob, true, false),
            (carl, false, false),
            (anna, false, true)
        ]
    );
    let missing = ConversationId::new();
    for changed in [
        store.set_pinned(missing, true).await,
        store.set_muted(missing, true).await,
        store.set_lock(missing, Lock::Closed).await,
    ] {
        assert!(matches!(changed, Err(CoreError::NotFound(_))));
    }
}

/// Mail that comes later leaves the lock as the user set it.
pub async fn the_lock_of_a_chat_is_kept(store: &dyn Store) {
    let account = setup(store).await;
    let anna = mailbox("anna@pulse.example", None);
    let chat = store.open_direct(account.id, &anna, Timestamp::from_millis(1));
    let chat = chat.await.unwrap();
    assert_eq!(chat.lock, None);
    for lock in [Lock::Closed, Lock::Open] {
        store.set_lock(chat.id, lock).await.unwrap();
        let id = format!("{}@pulse.example", lock.as_str());
        let mail = incoming(&id, "anna@pulse.example", &[OWNER], 1_000);
        let mail = batch(&account, vec![mail], None);
        store.ingest(&mail).await.unwrap();
        let kept = store.conversation(chat.id).await.unwrap();
        assert_eq!(kept.lock, Some(lock));
    }
}

/// A chat with a reminder waits in the archive, comes back once when its
/// time is there, and then stands by that time.
pub async fn a_reminder_puts_a_chat_away_until_its_time(store: &dyn Store) {
    let account = setup(store).await;
    let at = Timestamp::from_millis;
    let mut ids = Vec::new();
    for (index, peer) in ["anna", "bob", "carl", "dora"].iter().enumerate() {
        let peer = mailbox(&format!("{peer}@pulse.example"), None);
        let made = at(100 + i64::try_from(index).unwrap());
        let chat = store.open_direct(account.id, &peer, made).await.unwrap();
        ids.push(chat.id);
    }
    let [anna, bob, carl, dora] = ids[..] else {
        unreachable!("four chats");
    };
    let listed = async |query: ChatListQuery| -> Vec<_> {
        let rows = store.chat_list(&query).await.unwrap();
        rows.iter()
            .map(|row| (row.conversation_id, row.remind_at))
            .collect()
    };
    let main = ChatListQuery::new(Category::Chat);
    let reminder = |millis| Reminder::new(at(millis), at(200));
    store.set_archived(dora, true).await.unwrap();
    store.set_reminder(anna, reminder(900)).await.unwrap();
    store.set_reminder(bob, reminder(500)).await.unwrap();
    assert_eq!(listed(main.clone()).await, [(carl, None)]);
    let waiting = [(anna, Some(at(900))), (bob, Some(at(500))), (dora, None)];
    assert_eq!(listed(main.clone().archived()).await, waiting);

    assert_eq!(store.bring_back_due(at(499)).await.unwrap(), []);
    let back = store.bring_back_due(at(900)).await.unwrap();
    let back: Vec<_> = back.iter().map(|chat| (chat.id, chat.archived)).collect();
    assert_eq!(back, [(bob, false), (anna, false)], "longest due first");
    assert_eq!(store.bring_back_due(at(900)).await.unwrap(), []);
    // Back at the same moment, in either order, above the chat that stayed.
    let list = listed(main).await;
    assert!(list[..2].contains(&(anna, Some(at(900)))));
    assert!(list[..2].contains(&(bob, Some(at(500)))));
    assert_eq!(list[2..], [(carl, None)]);

    // By hand it is over.
    store.set_archived(anna, false).await.unwrap();
    assert_eq!(store.conversation(anna).await.unwrap().reminder, None);
    let missing = store.set_reminder(ConversationId::new(), reminder(1)).await;
    assert!(matches!(missing, Err(CoreError::NotFound(_))));
}

/// Pulse did not run at the time: the chat still comes back above the mail
/// that arrived in between.
pub async fn an_overdue_reminder_puts_its_chat_on_top(store: &dyn Store) {
    let account = setup(store).await;
    let at = Timestamp::from_millis;
    let peer = mailbox("anna@pulse.example", None);
    let anna = store.open_direct(account.id, &peer, at(100)).await.unwrap();
    let reminder = Reminder::new(at(500), at(200));
    store.set_reminder(anna.id, reminder).await.unwrap();
    let news = incoming("b1@pulse.example", "bob@pulse.example", &[OWNER], 700);
    let stored = store.ingest(&batch(&account, vec![news], None)).await;
    let bob = stored.unwrap().conversations[0];
    let back = store.bring_back_due(at(900)).await.unwrap();
    assert_eq!(back[0].reminder.unwrap().came_at, Some(at(900)));
    let list = store.chat_list(&ChatListQuery::new(Category::Chat)).await;
    let list: Vec<_> = list
        .unwrap()
        .iter()
        .map(|row| row.conversation_id)
        .collect();
    assert_eq!(list, [anna.id, bob]);
}

/// Chats of an account being deleted stay away.
pub async fn reminders_of_an_account_being_deleted_do_not_come(store: &dyn Store) {
    let account = setup(store).await;
    let at = Timestamp::from_millis(500);
    let peer = mailbox("anna@pulse.example", None);
    let chat = store.open_direct(account.id, &peer, at).await.unwrap();
    let reminder = Reminder::new(at, at);
    store.set_reminder(chat.id, reminder).await.unwrap();
    store.begin_account_deletion(account.id).await.unwrap();
    assert_eq!(store.bring_back_due(at).await.unwrap(), []);
}

/// Unread messages of every chat are counted together; other categories,
/// muted and archived chats, and accounts being deleted are not.
pub async fn unread_in_chats_leaves_out_quiet_ones(store: &dyn Store) {
    let account = setup(store).await;
    assert_eq!(store.unread_in_chats().await.unwrap(), 0);
    let mut news = incoming("n1@pulse.example", "news@shop.example", &[OWNER], 5_000);
    news.headers.list_unsubscribe = true;
    let mail = vec![
        incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000),
        incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000),
        incoming("b1@pulse.example", "bob@pulse.example", &[OWNER], 3_000),
        incoming("c1@pulse.example", "carl@pulse.example", &[OWNER], 4_000),
        news,
    ];
    store.ingest(&batch(&account, mail, None)).await.unwrap();
    assert_eq!(store.unread_in_chats().await.unwrap(), 4);

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    let [carl, bob, _anna] = &chats[..] else {
        unreachable!("three chats");
    };
    store.set_muted(carl.conversation_id, true).await.unwrap();
    assert_eq!(store.unread_in_chats().await.unwrap(), 3);
    store.set_archived(bob.conversation_id, true).await.unwrap();
    assert_eq!(store.unread_in_chats().await.unwrap(), 2);
    store.begin_account_deletion(account.id).await.unwrap();
    assert_eq!(store.unread_in_chats().await.unwrap(), 0);
}
