//! Reactions (ADR 0038): cases of the [`Store`] contract.

use super::marks::seen;
use super::setup;
use crate::model::{
    Account, Category, Direction, Encryption, FiledMessage, IncomingMessage, IngestOutcome, Mark,
    MessageContent, MessageLocation, MessageStatus, Reaction, Reminder, ServerMark,
};
use crate::ports::{QueuedSend, Store};
use crate::testing::fixtures::{self, OWNER, addr, batch, incoming};
use crate::views::{ChatListItem, ChatListQuery, LastReaction};
use crate::{BlobId, ConversationId, CoreError, MessageId, Timestamp};

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";

/// The mail `id` with which `from` puts `emoji` on the message `on`.
fn reaction(id: &str, from: &str, on: &str, emoji: &str, date: i64) -> IncomingMessage {
    let to = if from == OWNER { ANNA } else { OWNER };
    fixtures::reaction(id, from, &[to], on, emoji, date)
}

fn from_anna(id: &str, date: i64) -> IncomingMessage {
    incoming(id, ANNA, &[OWNER], date)
}

async fn ingest(
    store: &dyn Store,
    account: &Account,
    messages: Vec<IncomingMessage>,
) -> IngestOutcome {
    store.ingest(&batch(account, messages, None)).await.unwrap()
}

/// The ids of the messages the chat shows on their own, oldest first.
async fn shown(store: &dyn Store, chat: ConversationId) -> Vec<MessageId> {
    let page = store.messages_page(chat, None, 50).await.unwrap();
    page.into_iter().map(|message| message.id).collect()
}

async fn row(store: &dyn Store, chat: ConversationId) -> ChatListItem {
    let row = store.chat_row(chat).await.unwrap();
    let query = ChatListQuery::new(row.category);
    let query = if row.archived {
        query.archived()
    } else {
        query
    };
    let listed = store.chat_list(&query).await.unwrap();
    let listed = listed.into_iter().find(|row| row.conversation_id == chat);
    assert_eq!(listed.as_ref(), Some(&row), "one row, asked for either way");
    row
}

/// A reaction is shown on the message it is about, whichever came first, and
/// as a message of its own while that one is not in the conversation.
pub async fn a_reaction_goes_to_its_message(store: &dyn Store) {
    let account = setup(store).await;
    let early = ingest(
        store,
        &account,
        vec![reaction("r1@x.example", ANNA, "m1@x.example", "👍", 3_000)],
    );
    let early = early.await;
    let chat = early.conversations[0];
    assert_eq!(shown(store, chat).await, early.inserted);
    assert_eq!(row(store, chat).await.last_reaction, None);
    let alone = store.message(early.inserted[0]).await.unwrap();
    assert_eq!(alone.reaction, Reaction::parse("👍"));

    let mails = vec![
        incoming("m1@x.example", OWNER, &[ANNA], 1_000),
        reaction("r2@x.example", OWNER, "m1@x.example", "🎉", 2_000),
        // Nobody reacts to a reaction: it is about nothing the chat shows.
        reaction("r3@x.example", ANNA, "r2@x.example", "🙏", 4_000),
        // A message of another person's chat is not there.
        reaction("r4@x.example", BEN, "m1@x.example", "👀", 5_000),
    ];
    let rest = ingest(store, &account, mails).await.inserted;
    assert_eq!(shown(store, chat).await, [rest[0], rest[2]]);

    let put = store.reactions_to(&[rest[0], rest[2]]).await.unwrap();
    let ids: Vec<MessageId> = put.iter().map(|message| message.id).collect();
    assert_eq!(ids, [rest[1], early.inserted[0]], "in conversation order");
    assert_eq!(put[0].to[0].address, addr(ANNA), "whole messages");
    assert_eq!(store.reactions_to(&[]).await.unwrap(), []);
}

/// A page has as many messages as asked for, however many reactions are
/// between them.
pub async fn reactions_take_no_place_on_a_page(store: &dyn Store) {
    let account = setup(store).await;
    let mut mails = Vec::new();
    for n in 1..=3 {
        let id = format!("m{n}@x.example");
        mails.push(from_anna(&id, n * 10_000));
        for r in 1..=3 {
            let own = format!("r{r}.{id}");
            mails.push(reaction(&own, OWNER, &id, "👍", n * 10_000 + r));
        }
    }
    let outcome = ingest(store, &account, mails).await;
    let (chat, ids) = (outcome.conversations[0], outcome.inserted);
    let page = store.messages_page(chat, None, 2).await.unwrap();
    assert_eq!([page[0].id, page[1].id], [ids[4], ids[8]]);
    let before = store.messages_page(chat, Some(ids[4]), 2).await.unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].id, ids[0]);
    assert_eq!(store.message_ids(chat).await.unwrap().len(), 12, "all mail");
}

/// A reaction moves the chat up its list, but is nothing to read, brings
/// nothing back from the archive and answers no reminder.
pub async fn a_reaction_is_no_news(store: &dyn Store) {
    let account = setup(store).await;
    let sent = incoming("m1@x.example", OWNER, &[ANNA], 1_000);
    let outcome = ingest(store, &account, vec![sent]).await;
    let chat = outcome.conversations[0];
    let reminder = Reminder {
        at: Timestamp::from_millis(9_000),
        set_at: Timestamp::from_millis(1_500),
        came_at: None,
    };
    store.set_reminder(chat, reminder).await.unwrap();

    let mail = reaction("r1@x.example", ANNA, "m1@x.example", "👍 🎉", 2_000);
    ingest(store, &account, vec![mail]).await;

    let conversation = store.conversation(chat).await.unwrap();
    assert!(conversation.archived);
    assert_eq!(conversation.reminder, Some(reminder));
    assert_eq!(conversation.unread_count, 0);
    let before = row(store, chat).await;
    assert_eq!(before.last_message_at, Some(Timestamp::from_millis(2_000)));
    assert_eq!(before.last_written_at, Some(Timestamp::from_millis(1_000)));
    assert_eq!(before.last_status, Some(MessageStatus::Sent));
    assert_eq!(before.preview.as_deref(), Some("Body of m1@x.example"));
    let last = LastReaction {
        emoji: "👍 🎉".into(),
        on: "Body of m1@x.example".into(),
        direction: Direction::Incoming,
        status: MessageStatus::Received,
    };
    assert_eq!(before.last_reaction, Some(last));

    // What is written after it takes the row back.
    ingest(store, &account, vec![from_anna("m2@x.example", 3_000)]).await;
    let after = row(store, chat).await;
    assert_eq!(after.last_reaction, None);
    assert_eq!((after.archived, after.unread_count), (false, 1));
}

/// Reading the chat marks its reactions for the server; no flag of theirs
/// changes the count.
pub async fn reactions_are_marked_but_not_counted(store: &dyn Store) {
    let account = setup(store).await;
    let at = |uid| MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 7,
        uid,
    };
    let mut message = from_anna("m1@x.example", 1_000);
    message.location = Some(at(1));
    let mut put = reaction("r1@x.example", ANNA, "m1@x.example", "👍", 2_000);
    put.location = Some(at(2));
    let outcome = ingest(store, &account, vec![message, put.clone()]).await;
    let (chat, ids) = (outcome.conversations[0], outcome.inserted);
    assert_eq!(store.unread_in_chats().await.unwrap(), 1);

    assert_eq!(store.mark_read(chat).await.unwrap(), ids);
    let mark = |uid| ServerMark {
        location: at(uid),
        mark: Mark::Read,
        set: true,
    };
    let marks = store.marks_to_push(account.id).await.unwrap();
    assert_eq!(marks, [mark(1), mark(2)]);
    let account = account.id;
    store.marks_pushed(account, &marks).await.unwrap();

    let (unseen, read) = (seen(&[(2, false)]), seen(&[(2, true)]));
    let changed = store.apply_server_flags(account, "INBOX", 7, &unseen);
    changed.await.unwrap();
    assert!(!store.message(ids[1]).await.unwrap().seen);
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 0);
    let changed = store.apply_server_flags(account, "INBOX", 7, &read);
    changed.await.unwrap();
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 0);

    // "Mark as unread" means the message, not what was put on it.
    assert_eq!(store.mark_unread(chat).await.unwrap(), Some(ids[0]));
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 1);
}

/// Every way to count a conversation afresh leaves its reactions out.
pub async fn counting_afresh_leaves_reactions_out(store: &dyn Store) {
    let account = setup(store).await;
    let work = "me@work.example";
    let mut thread = incoming("m1@x.example", ANNA, &[OWNER, work], 1_000);
    thread.cc = Vec::new();
    let mut put = reaction("r1@x.example", ANNA, "m1@x.example", "👍", 2_000);
    put.to.extend(incoming("x", ANNA, &[work], 1).to);
    let extra = incoming("m2@x.example", ANNA, &[OWNER], 3_000);
    let outcome = ingest(store, &account, vec![thread, put, extra]).await;
    let extra = outcome.inserted[2];

    // Deleting counts afresh, and so does filing the mail again.
    store.delete_messages(&[extra]).await.unwrap();
    let mut account = account;
    account.aliases = vec![addr(work)];
    store.update_account(&account).await.unwrap();

    let list = store.chat_list(&ChatListQuery::new(Category::Chat)).await;
    let list = list.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].unread_count, 1);
    assert!(list[0].last_reaction.is_some());
}

/// Mail that could not be read when it came may turn out to be a reaction.
pub async fn a_decrypted_reaction_stops_counting(store: &dyn Store) {
    let account = setup(store).await;
    let mut sealed = reaction("r1@x.example", ANNA, "m1@x.example", "👍", 2_000);
    sealed.reaction = None;
    sealed.encryption = Some(Encryption::NoKey);
    let message = from_anna("m1@x.example", 1_000);
    let outcome = ingest(store, &account, vec![message, sealed]).await;
    let (chat, ids) = (outcome.conversations[0], outcome.inserted);
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 2);

    let content = MessageContent {
        body_text: "👍".into(),
        reaction: Reaction::parse("👍"),
        encryption: Some(Encryption::Signed),
        ..MessageContent::default()
    };
    for _ in 0..2 {
        store.set_message_content(ids[1], &content).await.unwrap();
        assert_eq!(store.conversation(chat).await.unwrap().unread_count, 1);
    }
    assert_eq!(shown(store, chat).await, [ids[0]]);
    let read = store.message(ids[1]).await.unwrap();
    assert_eq!(read.reaction, content.reaction);
}

/// A mail server could write a reaction that nobody signed.
pub async fn an_encrypted_message_takes_only_signed_reactions(store: &dyn Store) {
    use Encryption::{BadSignature, Signed, UnknownSigner, Unsigned};
    let account = setup(store).await;
    let mut sealed = from_anna("m1@x.example", 1_000);
    sealed.encryption = Some(Signed);
    let mut mails = vec![sealed, from_anna("m2@x.example", 1_001)];
    let cases = [
        (1, None, false),
        (1, Some(Unsigned), false),
        (1, Some(UnknownSigner), false),
        (1, Some(BadSignature), false),
        (1, Some(Signed), true),
        (2, None, true),
        (2, Some(BadSignature), false),
        (2, Some(Signed), true),
    ];
    for (n, (on, encryption, _)) in cases.iter().enumerate() {
        let id = format!("r{n}@x.example");
        let on = format!("m{on}@x.example");
        let mut put = reaction(&id, ANNA, &on, "👍", 2_000);
        put.encryption = *encryption;
        mails.push(put);
    }
    let outcome = ingest(store, &account, mails).await;
    let (chat, ids) = (outcome.conversations[0], outcome.inserted);
    let put = store.reactions_to(&ids[..2]).await.unwrap();
    let alone = shown(store, chat).await;
    for (id, (on, encryption, attached)) in ids[2..].iter().zip(cases) {
        let found = put.iter().any(|message| message.id == *id);
        assert_eq!(found, attached, "{encryption:?} on {on}");
        assert_eq!(alone.contains(id), !attached, "{encryption:?} on {on}");
    }
}

/// The user's reaction is not the first message they write, and cancelling
/// it leaves the draft of the chat alone.
pub async fn the_users_own_reaction_is_no_message(store: &dyn Store) {
    let account = setup(store).await;
    let outcome = ingest(store, &account, vec![from_anna("m1@x.example", 1_000)]);
    let chat = outcome.await.conversations[0];
    let put = reaction("r1@x.example", OWNER, "m1@x.example", "👍", 2_000);
    let mime_blob = BlobId::new();
    let now = Timestamp::from_millis(2_000);
    let send = QueuedSend {
        account_id: account.id,
        message: FiledMessage::new(&[addr(OWNER)], put),
        mime_blob,
        now,
        due: now,
        send_at: None,
        clears_draft: None,
        typed: None,
    };
    let job = store.enqueue(&send).await.unwrap();
    assert!(!store.has_outgoing(chat).await.unwrap());
    let last = row(store, chat).await.last_reaction.unwrap();
    assert_eq!(last.status, MessageStatus::Sending);

    assert_eq!(store.cancel_job(job.id, None).await.unwrap(), mime_blob);
    assert_eq!(store.draft(chat).await.unwrap(), None);
    let gone = store.message(job.message_id).await;
    assert!(matches!(gone, Err(CoreError::NotFound(_))), "{gone:?}");
    let conversation = store.conversation(chat).await.unwrap();
    assert_eq!(conversation.last_message_at.unwrap().as_millis(), 1_000);
}

/// The row of a chat that is not there.
pub async fn a_missing_chat_has_no_row(store: &dyn Store) {
    let account = setup(store).await;
    let missing = store.chat_row(ConversationId::new()).await;
    assert!(matches!(missing, Err(CoreError::NotFound(_))));
    let outcome = ingest(store, &account, vec![from_anna("m1@x.example", 1_000)]);
    let chat = outcome.await.conversations[0];
    store.begin_account_deletion(account.id).await.unwrap();
    let leaving = store.chat_row(chat).await;
    assert!(matches!(leaving, Err(CoreError::NotFound(_))));
}

/// Whatever they were put on, and by nobody else.
pub async fn the_reactions_used_last_come_first(store: &dyn Store) {
    let account = setup(store).await;
    assert_eq!(store.own_reactions(9).await.unwrap(), []);
    let mails = vec![
        from_anna("m1@x.example", 1_000),
        reaction("r1@x.example", OWNER, "m1@x.example", "👍", 6_000),
        reaction("r2@x.example", OWNER, "gone@x.example", "🎉", 3_000),
        reaction("r3@x.example", OWNER, "gone@x.example", "👀", 4_000),
        reaction("r4@x.example", OWNER, "gone@x.example", "👍", 2_000),
        reaction("r5@x.example", ANNA, "m1@x.example", "🙏", 9_000),
    ];
    ingest(store, &account, mails).await;
    let used = async |limit| {
        let used = store.own_reactions(limit).await.unwrap();
        used.iter().map(Reaction::text).collect::<Vec<_>>()
    };
    assert_eq!(used(9).await, ["👍", "👀", "🎉"]);
    assert_eq!(used(2).await, ["👍", "👀"]);
}
