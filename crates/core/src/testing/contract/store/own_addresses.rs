//! What `update_account` does to stored mail when the user's other addresses
//! change (ADR 0031): cases of the [`Store`] contract.

use super::drafts::draft;
use super::locks::encryption_on;
use super::setup;
use crate::model::{
    Account, Category, ConversationKey, Direction, Encryption, FiledMessage, IncomingMessage, Lock,
    MessageKind, MessageStatus,
};
use crate::ports::{QueuedSend, Store, Typed};
use crate::testing::fixtures::{OWNER, addr, batch, incoming, mailbox};
use crate::{BlobId, ConversationId, CoreError, MessageId, Timestamp};

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";
const WORK: &str = "me@work.example";

/// `account` with the other addresses `aliases`, stored.
async fn owning(store: &dyn Store, account: &Account, aliases: &[&str]) -> Account {
    let account = Account {
        aliases: aliases.iter().map(|alias| addr(alias)).collect(),
        ..account.clone()
    };
    store.update_account(&account).await.unwrap();
    account
}

/// Stores `messages`; their ids.
async fn stored(
    store: &dyn Store,
    account: &Account,
    messages: Vec<IncomingMessage>,
) -> Vec<MessageId> {
    let outcome = store.ingest(&batch(account, messages, None)).await;
    outcome.unwrap().inserted
}

async fn chat_of(store: &dyn Store, message: MessageId) -> ConversationId {
    store.message(message).await.unwrap().conversation_id
}

async fn is_gone(store: &dyn Store, chat: ConversationId) -> bool {
    matches!(store.conversation(chat).await, Err(CoreError::NotFound(_)))
}

fn direct(address: &str) -> ConversationKey {
    ConversationKey::Direct {
        peer: addr(address),
    }
}

/// The other addresses and the signature are kept as given.
pub async fn other_addresses_and_the_signature_are_stored(store: &dyn Store) {
    let account = Account {
        signature: Some("Me\nPulse Ltd".into()),
        ..setup(store).await
    };
    for aliases in [&[WORK, "a@work.example"][..], &[WORK], &[]] {
        let changed = owning(store, &account, aliases).await;
        assert_eq!(store.account(account.id).await.unwrap(), changed);
    }
}

/// Mail to two addresses of the user looked like a group of three, and the
/// user's own answers from the other address like mail from a stranger.
pub async fn a_new_own_address_brings_a_false_group_into_the_chat(store: &dyn Store) {
    let account = setup(store).await;
    let mut answer = incoming("a3@work.example", WORK, &[ANNA], 3_000);
    answer.references = vec!["a2@pulse.example".into()];
    let ids = stored(
        store,
        &account,
        vec![
            incoming("a1@pulse.example", ANNA, &[OWNER], 1_000),
            incoming("a2@pulse.example", ANNA, &[OWNER, WORK], 2_000),
            answer,
        ],
    )
    .await;
    let (chat, group) = (chat_of(store, ids[0]).await, chat_of(store, ids[1]).await);
    let stranger = chat_of(store, ids[2]).await;

    owning(store, &account, &[WORK]).await;

    assert_eq!(store.message_ids(chat).await.unwrap(), ids);
    assert!(is_gone(store, group).await && is_gone(store, stranger).await);
    let answer = store.message(ids[2]).await.unwrap();
    assert_eq!(answer.direction, Direction::Outgoing);
    assert_eq!((answer.status, answer.seen), (MessageStatus::Sent, true));
    let received = store.message(ids[1]).await.unwrap();
    assert_eq!((received.kind, received.seen), (MessageKind::Direct, false));
    let chat = store.conversation(chat).await.unwrap();
    assert_eq!((chat.stats.message_count, chat.unread_count), (3, 2));
    assert!(chat.stats.user_sent);
    assert_eq!(chat.last_message_at, Some(Timestamp::from_millis(3_000)));
    let people = store.contacts("", 10).await.unwrap();
    assert_eq!(people.len(), 1, "the other address is nobody to write to");
}

/// A group stays one while somebody else is in it.
pub async fn a_real_group_stays_a_group(store: &dyn Store) {
    let account = setup(store).await;
    let mail = incoming("g1@pulse.example", ANNA, &[OWNER, WORK, BEN], 1_000);
    let ids = stored(store, &account, vec![mail]).await;
    let group = chat_of(store, ids[0]).await;
    owning(store, &account, &[WORK]).await;
    assert_eq!(chat_of(store, ids[0]).await, group);
    let group = store.conversation(group).await.unwrap();
    assert_eq!(group.category, Category::OtherMail);
    assert_eq!(group.stats.message_count, 1);
}

/// Taking the address away again undoes it.
pub async fn an_address_taken_away_is_somebody_else_again(store: &dyn Store) {
    let account = setup(store).await;
    let account = owning(store, &account, &[WORK]).await;
    let mut sent = incoming("w1@work.example", WORK, &[ANNA], 1_000);
    sent.bcc = vec![mailbox(BEN, None)];
    let ids = stored(
        store,
        &account,
        vec![
            sent,
            incoming("w2@pulse.example", ANNA, &[OWNER, WORK], 2_000),
        ],
    )
    .await;
    let chat = chat_of(store, ids[0]).await;
    assert_eq!(chat_of(store, ids[1]).await, chat);

    owning(store, &account, &[]).await;

    let from_work = store.message(ids[0]).await.unwrap();
    assert_eq!(from_work.direction, Direction::Incoming);
    assert_eq!(from_work.status, MessageStatus::Received);
    assert!(from_work.bcc.is_empty(), "as of any received mail");
    // Mail from somebody to somebody else, and mail to three.
    let group = store.message(ids[1]).await.unwrap();
    assert_eq!(
        (from_work.kind, group.kind),
        (MessageKind::Multi, MessageKind::Multi)
    );
    assert_ne!(from_work.conversation_id, group.conversation_id);
    assert!(is_gone(store, chat).await);
    assert!(store.contacts("", 10).await.unwrap().is_empty());
}

/// The user's settings and draft of a conversation that ends go along.
pub async fn a_conversation_that_ends_leaves_its_settings_and_draft(store: &dyn Store) {
    let account = setup(store).await;
    let ids = stored(
        store,
        &account,
        vec![
            incoming("s1@pulse.example", ANNA, &[OWNER], 1_000),
            incoming("s2@pulse.example", ANNA, &[OWNER, WORK], 2_000),
        ],
    )
    .await;
    let (chat, group) = (chat_of(store, ids[0]).await, chat_of(store, ids[1]).await);
    store.set_pinned(group, true).await.unwrap();
    let mut in_group = draft(&account, group, "to both", 1);
    in_group.reply_to = Some(ids[1]);
    in_group.unsigned = true;
    store.save_draft(&in_group).await.unwrap();
    let in_chat = draft(&account, chat, "to her", 1);
    store.save_draft(&in_chat).await.unwrap();

    owning(store, &account, &[WORK]).await;

    assert!(store.conversation(chat).await.unwrap().pinned);
    let merged = store.draft(chat).await.unwrap().unwrap();
    assert_eq!(merged.body_text, "to her\n\nto both");
    assert_eq!(merged.attachments.len(), 2);
    assert_eq!(merged.reply_to, Some(ids[1]), "it is in this chat now");
    assert!(merged.unsigned);
}

/// A draft cannot answer a message that is elsewhere.
pub async fn a_draft_does_not_answer_a_message_that_moved(store: &dyn Store) {
    let account = setup(store).await;
    let account = owning(store, &account, &[WORK]).await;
    let ids = stored(
        store,
        &account,
        vec![
            incoming("d1@pulse.example", ANNA, &[OWNER], 1_000),
            incoming("d2@pulse.example", ANNA, &[OWNER, WORK], 2_000),
        ],
    )
    .await;
    let chat = chat_of(store, ids[0]).await;
    let mut answer = draft(&account, chat, "yes", 0);
    answer.reply_to = Some(ids[1]);
    answer.from = Some(addr(WORK));
    store.save_draft(&answer).await.unwrap();
    assert_eq!(store.draft(chat).await.unwrap().unwrap(), answer);

    owning(store, &account, &[]).await;

    let kept = store.draft(chat).await.unwrap().unwrap();
    assert_eq!((kept.reply_to, kept.body_text.as_str()), (None, "yes"));
}

/// Mail between the user's addresses is a note to self, in one chat. An
/// empty chat with the other address is not kept beside it.
pub async fn mail_between_own_addresses_is_a_note_to_self(store: &dyn Store) {
    let account = setup(store).await;
    let mail = incoming("n1@pulse.example", OWNER, &[WORK], 1_000);
    let ids = stored(store, &account, vec![mail]).await;
    let to_work = chat_of(store, ids[0]).await;
    let other = "me@home.example";
    let at = Timestamp::from_millis(1);
    let peer = mailbox(other, None);
    let home = store.open_direct(account.id, &peer, at).await.unwrap().id;
    let text = draft(&account, home, "milk", 0);
    store.save_draft(&text).await.unwrap();

    owning(store, &account, &[WORK, other]).await;

    let notes = chat_of(store, ids[0]).await;
    let chat = store.conversation(notes).await.unwrap();
    assert_eq!(chat.key, direct(OWNER));
    assert!(is_gone(store, to_work).await && is_gone(store, home).await);
    let kept = store.draft(notes).await.unwrap().unwrap();
    assert_eq!(kept.body_text, "milk");
}

/// A message on its way keeps its job, and stays the user's even when the
/// address it goes out from is not theirs any more.
pub async fn a_message_on_its_way_moves_with_its_job(store: &dyn Store) {
    let account = setup(store).await;
    let account = owning(store, &account, &[WORK]).await;
    let mail = incoming("o1@pulse.example", ANNA, &[OWNER, WORK], 1_000);
    let ids = stored(store, &account, vec![mail]).await;
    let chat = chat_of(store, ids[0]).await;
    let message = incoming("o2@work.example", WORK, &[ANNA], 2_000);
    let now = Timestamp::from_millis(2_000);
    let send = QueuedSend {
        account_id: account.id,
        message: FiledMessage::new(&account.own_addresses(), message),
        mime_blob: BlobId::new(),
        now,
        due: now,
        send_at: None,
        clears_draft: None,
        typed: Some(Typed {
            text: "yes".into(),
            reply_to: Some(ids[0]),
            unsigned: true,
        }),
    };
    let job = store.enqueue(&send).await.unwrap();
    assert_eq!(job.conversation_id, chat);
    assert!(store.has_outgoing(chat).await.unwrap());

    let account = owning(store, &account, &[]).await;

    let message = store.message(job.message_id).await.unwrap();
    assert_eq!(message.direction, Direction::Outgoing);
    assert_eq!(message.status, MessageStatus::Sending);
    let job = store.outbox_job(job.id).await.unwrap();
    assert_eq!(job.conversation_id, message.conversation_id);
    let group = chat_of(store, ids[0]).await;
    assert_ne!(group, job.conversation_id);
    assert!(!store.has_outgoing(group).await.unwrap());

    // Taken back, it answers nothing: that message is in the group.
    let returned = draft(&account, job.conversation_id, "", 0);
    store.cancel_job(job.id, Some(&returned)).await.unwrap();
    let returned = store.draft(job.conversation_id).await.unwrap().unwrap();
    assert_eq!(returned.body_text, "yes");
    assert_eq!((returned.reply_to, returned.unsigned), (None, true));
}

/// Another account's mail is left alone.
pub async fn the_mail_of_another_account_stays(store: &dyn Store) {
    let account = setup(store).await;
    let other = crate::testing::fixtures::account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let mail = incoming("x1@pulse.example", WORK, &["other@pulse.example"], 1_000);
    let ids = stored(store, &other, vec![mail]).await;
    let before = store.message(ids[0]).await.unwrap();
    owning(store, &account, &[WORK]).await;
    assert_eq!(store.message(ids[0]).await.unwrap(), before);
    assert!(store.conversation(before.conversation_id).await.is_ok());
}

/// A chat that is new is called what the person is called, whichever of the
/// messages says it.
pub async fn a_chat_made_of_groups_has_the_persons_name(store: &dyn Store) {
    let account = setup(store).await;
    let mut from_anna = incoming("t2@pulse.example", ANNA, &[OWNER, WORK], 2_000);
    from_anna.from = mailbox(ANNA, Some("Anna Novak"));
    let messages = vec![
        incoming("t1@pulse.example", OWNER, &[ANNA, WORK], 1_000),
        from_anna,
        incoming("t3@pulse.example", OWNER, &[ANNA, WORK], 3_000),
    ];
    let ids = stored(store, &account, messages).await;

    owning(store, &account, &[WORK]).await;

    let chat = chat_of(store, ids[0]).await;
    assert_eq!(store.message_ids(chat).await.unwrap(), ids);
    let chat = store.conversation(chat).await.unwrap();
    assert_eq!(chat.title.as_deref(), Some("Anna Novak"));
    let people = store.contacts("", 10).await.unwrap();
    assert_eq!(people[0].name.as_deref(), Some("Anna Novak"));
}

/// The user took somebody's address for their own, and takes that back: the
/// chat has the person's name again, as their messages say it.
pub async fn an_address_taken_away_has_its_name_again(store: &dyn Store) {
    let account = setup(store).await;
    let mut before = incoming("n1@pulse.example", WORK, &[OWNER], 1_000);
    before.from = mailbox(WORK, Some("Wanda Work"));
    let mut meanwhile = incoming("n2@pulse.example", BEN, &[OWNER], 2_000);
    meanwhile.from = mailbox(BEN, Some("Ben Novak"));
    let first = stored(store, &account, vec![before]).await;
    let account = owning(store, &account, &[WORK, BEN]).await;
    let second = stored(store, &account, vec![meanwhile]).await;

    owning(store, &account, &[]).await;

    for (id, name) in [(first[0], "Wanda Work"), (second[0], "Ben Novak")] {
        let chat = store.conversation(chat_of(store, id).await).await.unwrap();
        assert_eq!(chat.title.as_deref(), Some(name));
    }
    let people = store.contacts("", 10).await.unwrap();
    let names: Vec<_> = people.iter().map(|p| p.name.as_deref()).collect();
    assert_eq!(names, [Some("Ben Novak"), Some("Wanda Work")]);
}

/// The chat an encrypted message comes to goes on encrypted.
pub async fn an_encrypted_message_that_moves_closes_the_lock(store: &dyn Store) {
    let account = setup(store).await;
    encryption_on(store, account.id).await;
    let mut secret = incoming("e2@pulse.example", ANNA, &[OWNER, WORK], 2_000);
    secret.encryption = Some(Encryption::Signed);
    let hello = incoming("e1@pulse.example", ANNA, &[OWNER], 1_000);
    let ids = stored(store, &account, vec![hello, secret]).await;
    let chat = chat_of(store, ids[0]).await;
    assert_eq!(store.conversation(chat).await.unwrap().lock, None);

    owning(store, &account, &[WORK]).await;

    assert_eq!(chat_of(store, ids[1]).await, chat);
    let chat = store.conversation(chat).await.unwrap();
    assert_eq!(chat.lock, Some(Lock::Closed));
}

/// Two messages with one id: the second is known by another one, but its
/// answers go to the thread it opened, and it stays there.
pub async fn a_group_whose_first_message_has_a_used_id_stays_together(store: &dyn Store) {
    let account = setup(store).await;
    let first = incoming("same@pulse.example", BEN, &[OWNER], 500);
    let opening = incoming("same@pulse.example", ANNA, &[OWNER, WORK, BEN], 1_000);
    let mut answer = incoming("g2@pulse.example", BEN, &[OWNER, WORK, ANNA], 2_000);
    answer.references = vec!["same@pulse.example".into()];
    let mut ids = Vec::new();
    for mail in [first, opening, answer] {
        ids.extend(stored(store, &account, vec![mail]).await);
    }
    assert_eq!(ids.len(), 3);
    let group = chat_of(store, ids[1]).await;
    assert_eq!(chat_of(store, ids[2]).await, group);

    owning(store, &account, &[WORK]).await;

    assert_eq!(chat_of(store, ids[1]).await, group);
    assert_eq!(chat_of(store, ids[2]).await, group);
}
