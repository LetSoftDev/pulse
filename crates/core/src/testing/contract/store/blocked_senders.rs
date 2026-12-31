//! Blocked senders (ADR 0034): cases of the [`Store`] contract.

use super::drafts::draft;
use super::setup;
use crate::model::{
    Account, Category, ConversationKey, FiledMessage, IncomingMessage, Reaction, Reminder,
};
use crate::ports::{QueuedSend, Store};
use crate::testing::fixtures::{OWNER, account_at, addr, batch, incoming, mailbox};
use crate::views::{ChatListItem, ChatListQuery};
use crate::{BlobId, ConversationId, Timestamp};

const SPAM: &str = "win@casino.example";
const MORE_SPAM: &str = "win@lottery.example";
const ANNA: &str = "anna@pulse.example";
const WORK: &str = "me@work.example";

/// Stores `message`; its conversation.
async fn stored(store: &dyn Store, account: &Account, message: IncomingMessage) -> ConversationId {
    let outcome = store.ingest(&batch(account, vec![message], None)).await;
    outcome.unwrap().conversations[0]
}

async fn is_archived(store: &dyn Store, chat: ConversationId) -> bool {
    store.conversation(chat).await.unwrap().archived
}

async fn listed(store: &dyn Store, query: ChatListQuery) -> Vec<ChatListItem> {
    store.chat_list(&query).await.unwrap()
}

/// A message `id` from `from` to the user and Anna, in the thread `root`.
fn in_thread(root: &str, id: &str, from: &str, date: i64) -> IncomingMessage {
    let everybody = [OWNER, ANNA, SPAM, MORE_SPAM];
    let others: Vec<&str> = everybody.into_iter().filter(|to| *to != from).collect();
    let mut message = incoming(&format!("{id}.{root}"), from, &others, date);
    message.references = vec![root.to_owned()];
    message
}

/// Blocking takes the sender's chats on every account out of the lists and
/// the count, and keeps them out; unblocking brings them back.
pub async fn a_blocked_sender_stays_out_of_the_lists(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let letter = |id: &str, from: &str, date| incoming(id, from, &[OWNER], date);
    let anna = stored(store, &account, letter("a1@x.example", ANNA, 1_000)).await;
    let here = stored(store, &account, letter("s1@x.example", SPAM, 2_000)).await;
    let elsewhere = incoming("s2@x.example", SPAM, &["other@pulse.example"], 3_000);
    let there = stored(store, &other, elsewhere).await;
    store.set_pinned(here, true).await.unwrap();
    let reminder = Reminder {
        at: Timestamp::from_millis(5_000),
        set_at: Timestamp::from_millis(4_000),
        came_at: None,
    };
    store.set_reminder(there, reminder).await.unwrap();

    for _ in 0..2 {
        store.block_sender(&addr(SPAM)).await.unwrap();
    }
    stored(store, &account, letter("s3@x.example", SPAM, 6_000)).await;

    assert_eq!(store.blocked_senders().await.unwrap(), [addr(SPAM)]);
    let chats = listed(store, ChatListQuery::new(Category::Chat)).await;
    assert_eq!(chats.len(), 1);
    assert_eq!((chats[0].conversation_id, chats[0].blocked), (anna, false));
    assert_eq!(store.unread_in_chats().await.unwrap(), 1);
    let archive = listed(store, ChatListQuery::new(Category::Chat).archived()).await;
    assert_eq!(archive.len(), 2);
    assert!(archive.iter().all(|chat| chat.blocked && !chat.pinned));
    assert!(archive.iter().all(|chat| chat.remind_at.is_none()));
    let unread = archive.iter().find(|chat| chat.conversation_id == here);
    assert_eq!(unread.unwrap().unread_count, 2, "the mail is kept");
    let due = store.bring_back_due(Timestamp::from_millis(9_000)).await;
    assert!(due.unwrap().is_empty());

    for _ in 0..2 {
        store.unblock_sender(&addr(SPAM)).await.unwrap();
    }
    assert_eq!(store.blocked_senders().await.unwrap(), []);
    let chats = listed(store, ChatListQuery::new(Category::Chat)).await;
    assert_eq!(chats.len(), 3);
    assert!(chats.iter().all(|chat| !chat.blocked));

    // Nobody is blocked by it: a chat the user archived stays there.
    store.set_archived(anna, true).await.unwrap();
    store.unblock_sender(&addr(ANNA)).await.unwrap();
    assert!(is_archived(store, anna).await);
}

/// A new chat with a blocked sender is in the archive from the start, also
/// if the user's own mail to them, or *New chat*, makes it.
pub async fn a_chat_with_a_blocked_sender_begins_in_the_archive(store: &dyn Store) {
    let account = setup(store).await;
    for sender in [SPAM, MORE_SPAM, ANNA] {
        store.block_sender(&addr(sender)).await.unwrap();
    }
    let sent = incoming("o1@pulse.example", OWNER, &[SPAM], 1_000);
    let chat = stored(store, &account, sent).await;
    assert!(is_archived(store, chat).await);
    let received = incoming("s1@casino.example", SPAM, &[OWNER], 2_000);
    assert_eq!(stored(store, &account, received).await, chat);
    assert!(is_archived(store, chat).await);

    let received = incoming("s2@lottery.example", MORE_SPAM, &[OWNER], 3_000);
    assert!(is_archived(store, stored(store, &account, received).await).await);

    let anna = mailbox(ANNA, Some("Anna"));
    let now = Timestamp::from_millis(4_000);
    let opened = store.open_direct(account.id, &anna, now).await.unwrap();
    assert!(opened.archived);
}

/// Who wrote in a thread, and whether it is out of sight then.
const THREADS: [(&[&str], bool); 12] = [
    (&[SPAM], true),
    (&[SPAM, MORE_SPAM], true),
    (&[SPAM, ANNA], false),
    (&[SPAM, OWNER], false),
    (&[SPAM, MORE_SPAM, ANNA], false),
    (&[SPAM, ANNA, OWNER], false),
    // An emoji is no writing (ADR 0038).
    (&[SPAM, ANNAS_EMOJI], true),
    (&[SPAM, OWN_EMOJI], true),
    (&[SPAM, OWN_EMOJI, OWNER], false),
    (&[SPAM, ANNAS_EMOJI, ANNA], false),
    (&[SPAMS_EMOJI, ANNA], false),
    (&[SPAMS_EMOJI, OWNER], false),
];

/// Not addresses: they put an emoji on the first message.
const ANNAS_EMOJI: &str = "+anna@pulse.example";
const OWN_EMOJI: &str = "+me@pulse.example";
const SPAMS_EMOJI: &str = "+win@casino.example";

/// Every order of `items`.
fn orders(items: &[&'static str]) -> Vec<Vec<&'static str>> {
    if items.is_empty() {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for (index, first) in items.iter().enumerate() {
        let mut rest = items.to_vec();
        rest.remove(index);
        for mut order in orders(&rest) {
            order.insert(0, first);
            all.push(order);
        }
    }
    all
}

/// Stores each thread of [`THREADS`] in every order its messages may come:
/// the threads, and whether they must be out of sight.
async fn store_threads(store: &dyn Store, account: &Account) -> Vec<(ConversationId, bool)> {
    let mut threads = Vec::new();
    for (writers, hidden) in THREADS {
        for order in orders(writers) {
            let root = format!("{}@thread.example", threads.len());
            let mut chat = None;
            for (index, from) in (1_i64..).zip(&order) {
                let (writer, emoji) = match from.strip_prefix('+') {
                    Some(writer) => (writer, Reaction::parse("👍")),
                    None => (*from, None),
                };
                let id = format!("m{index}");
                let mut message = in_thread(&root, &id, writer, index * 1_000);
                message.in_reply_to = Some(root.clone());
                message.reaction = emoji;
                chat = Some(stored(store, account, message).await);
            }
            threads.push((chat.unwrap(), hidden));
        }
    }
    threads
}

/// A thread is out of sight while only blocked senders write in it, in
/// whatever order its mail comes.
pub async fn a_thread_shows_once_somebody_else_writes(store: &dyn Store) {
    let account = setup(store).await;
    for sender in [SPAM, MORE_SPAM] {
        store.block_sender(&addr(sender)).await.unwrap();
    }
    for (index, (thread, hidden)) in store_threads(store, &account).await.iter().enumerate() {
        assert_eq!(is_archived(store, *thread).await, *hidden, "thread {index}");
    }
}

/// Blocking does the same to the threads already there, and unblocking
/// undoes it.
pub async fn blocking_hides_the_threads_of_blocked_senders_only(store: &dyn Store) {
    let account = setup(store).await;
    let threads = store_threads(store, &account).await;
    for sender in [MORE_SPAM, SPAM] {
        store.block_sender(&addr(sender)).await.unwrap();
    }
    for (index, (thread, hidden)) in threads.iter().enumerate() {
        assert_eq!(is_archived(store, *thread).await, *hidden, "thread {index}");
    }
    store.unblock_sender(&addr(SPAM)).await.unwrap();
    for (thread, _) in threads {
        assert!(!is_archived(store, thread).await);
    }
}

/// Mail that moves because the user's addresses changed does not bring a
/// blocked sender back into sight.
pub async fn moved_mail_of_a_blocked_sender_stays_out_of_sight(store: &dyn Store) {
    let account = setup(store).await;
    let to_both = |id: &str, date| incoming(id, SPAM, &[OWNER, WORK], date);
    let group = stored(store, &account, to_both("s1@casino.example", 1_000)).await;
    store.block_sender(&addr(SPAM)).await.unwrap();
    // In sight by the user's own doing, which a chat would take over.
    store.set_archived(group, false).await.unwrap();
    store.set_pinned(group, true).await.unwrap();

    let with_work = Account {
        aliases: vec![addr(WORK)],
        ..account.clone()
    };
    store.update_account(&with_work).await.unwrap();
    let key = ConversationKey::Direct { peer: addr(SPAM) };
    let chats = store.direct_conversations().await.unwrap();
    let chat = chats.iter().find(|chat| chat.key == key).unwrap();
    assert!(chat.archived && !chat.pinned);

    // One message stays in the chat, the other makes a thread again.
    let to_me = incoming("s2@casino.example", SPAM, &[OWNER], 2_000);
    stored(store, &with_work, to_me).await;
    store.update_account(&account).await.unwrap();
    let threads = listed(store, ChatListQuery::new(Category::OtherMail)).await;
    assert!(threads.is_empty());
    let archive = ChatListQuery::new(Category::OtherMail).archived();
    assert_eq!(listed(store, archive).await.len(), 1);
}

/// A blocked sender's mail in a thread that shows does not raise the count,
/// and does not bring the thread back once the user put it away.
pub async fn a_blocked_sender_does_not_raise_the_count(store: &dyn Store) {
    let account = setup(store).await;
    let root = "r@thread.example";
    let thread = stored(store, &account, in_thread(root, "a1", ANNA, 1_000)).await;
    store
        .set_category(thread, Some(Category::Chat))
        .await
        .unwrap();
    store.block_sender(&addr(SPAM)).await.unwrap();

    stored(store, &account, in_thread(root, "s1", SPAM, 2_000)).await;
    assert_eq!(store.unread_in_chats().await.unwrap(), 1);
    let conversation = store.conversation(thread).await.unwrap();
    assert!(!conversation.archived);
    assert_eq!(conversation.unread_count, 2, "in the thread it is unread");

    store.set_archived(thread, true).await.unwrap();
    stored(store, &account, in_thread(root, "s2", SPAM, 3_000)).await;
    assert!(is_archived(store, thread).await);
    store.set_archived(thread, false).await.unwrap();
    store.unblock_sender(&addr(SPAM)).await.unwrap();
    assert_eq!(store.unread_in_chats().await.unwrap(), 3);
}

/// An account unblocks its addresses, with their chats.
pub async fn an_own_address_is_never_blocked(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    let letter = incoming("o1@x.example", "other@pulse.example", &[OWNER], 1_000);
    let chat = stored(store, &account, letter).await;
    for address in ["other@pulse.example", WORK, SPAM] {
        store.block_sender(&addr(address)).await.unwrap();
    }
    assert!(is_archived(store, chat).await);

    store.insert_account(&other).await.unwrap();
    assert!(!is_archived(store, chat).await);
    let with_work = Account {
        aliases: vec![addr(WORK)],
        ..account
    };
    store.update_account(&with_work).await.unwrap();
    assert_eq!(store.blocked_senders().await.unwrap(), [addr(SPAM)]);
}

/// Mail that moves because the user's addresses changed shows if somebody
/// else than a blocked sender wrote it, wherever it was and goes.
pub async fn moved_mail_of_others_is_not_hidden_by_a_block(store: &dyn Store) {
    let account = setup(store).await;
    let with_work = Account {
        aliases: vec![addr(WORK)],
        ..account.clone()
    };
    store.update_account(&with_work).await.unwrap();
    store.block_sender(&addr(SPAM)).await.unwrap();
    // The user answered in the blocked chat; without the alias it is a thread.
    let spam = incoming("q@thread.example", SPAM, &[OWNER, WORK], 1_000);
    let mut answer = incoming("o1@pulse.example", OWNER, &[SPAM, WORK], 2_000);
    answer.references = vec!["q@thread.example".into()];
    let chat = stored(store, &with_work, spam).await;
    assert_eq!(stored(store, &with_work, answer).await, chat);
    assert!(is_archived(store, chat).await);
    // Only the blocked sender wrote in this one, until Anna's mail joins it.
    let alone = stored(
        store,
        &with_work,
        in_thread("r@y.example", "s1", SPAM, 3_000),
    )
    .await;
    let mut from_anna = incoming("a1@pulse.example", ANNA, &[OWNER, WORK], 4_000);
    from_anna.references = vec!["r@y.example".into()];
    let with_anna = stored(store, &with_work, from_anna).await;
    // Her chat stays, so that it hands nothing over to the thread.
    let letter = incoming("a2@pulse.example", ANNA, &[OWNER], 5_000);
    assert_eq!(stored(store, &with_work, letter).await, with_anna);
    assert!(is_archived(store, alone).await);

    store.update_account(&account).await.unwrap();

    assert!(!is_archived(store, alone).await);
    let mut shown = 0;
    for category in [Category::Chat, Category::OtherMail] {
        shown += listed(store, ChatListQuery::new(category)).await.len();
        let archive = listed(store, ChatListQuery::new(category).archived()).await;
        assert!(archive.is_empty());
    }
    assert_eq!(shown, 3, "both threads and the chat with Anna");
}

/// The user's answer brings a thread of blocked senders into the list;
/// taking it back does not hide the text that waits there again.
pub async fn an_answer_in_a_quiet_thread_shows_it(store: &dyn Store) {
    let account = setup(store).await;
    store.block_sender(&addr(SPAM)).await.unwrap();
    let root = "r@thread.example";
    let thread = stored(store, &account, in_thread(root, "s1", SPAM, 1_000)).await;
    assert!(is_archived(store, thread).await);

    let now = Timestamp::from_millis(2_000);
    let answer = in_thread(root, "o1", OWNER, 2_000);
    let send = QueuedSend {
        account_id: account.id,
        message: FiledMessage::new(&account.own_addresses(), answer),
        mime_blob: BlobId::new(),
        now,
        due: now,
        send_at: None,
        clears_draft: None,
        typed: None,
    };
    let job = store.enqueue(&send).await.unwrap();
    assert_eq!(job.conversation_id, thread);
    assert!(!is_archived(store, thread).await);

    let taken_back = draft(&account, thread, "Stop writing", 0);
    store.cancel_job(job.id, Some(&taken_back)).await.unwrap();
    assert!(!is_archived(store, thread).await);
}
