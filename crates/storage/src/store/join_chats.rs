//! Making the chats with several addresses of a person one, and separate
//! again: the contract of
//! [`JoinedAddressRepo`](pulse_core::ports::JoinedAddressRepo), in the
//! caller's transaction.

use pulse_core::model::{Conversation, ConversationKey, Draft, Lock, Message, PendingChoice};
use pulse_core::rules::{self, addresses_of, correspondent, main_address, receiver};
use pulse_core::{AccountId, ConversationId, EmailAddress, Mailbox, MessageId, Timestamp};
use rusqlite::{Connection, params};

use super::accounts::is_own;
use super::blocked_senders::{is_blocked, unblock};
use super::choices::{lock_of, new_conversation, save_pending_choice, take_pending_choice};
use super::codec::{first_row, parse, text};
use super::contacts::{prune_contacts, upsert_contact};
use super::drafts::{load_draft, replace_draft, take_draft};
use super::joined_addresses::{all, replace_all};
use super::reactions::stands_alone;
use super::refile::{counted, forget_answers, hand_over};
use super::rows::{find_conversation, load_message, save_conversation};
use crate::StorageError;

/// Makes the person with `other` the one with `address`; returns the
/// conversations it changed.
pub(super) fn join(
    conn: &Connection,
    address: &EmailAddress,
    other: &EmailAddress,
) -> Result<Vec<ConversationId>, StorageError> {
    if is_own(conn, address)? || is_own(conn, other)? {
        return Err(StorageError::InvalidValue(
            "one of the user's own addresses cannot be joined",
        ));
    }
    let joined = all(conn)?;
    let person = addresses_of(&joined, address);
    let others = addresses_of(&joined, other);
    let (main, left) = (&person[0], &others[0]);
    if main == left {
        return Ok(Vec::new());
    }
    if is_blocked(conn, main)? != is_blocked(conn, left)? {
        unblock(conn, main)?;
        unblock(conn, left)?;
    }
    let mut changed = Vec::new();
    for account in accounts(conn)? {
        settle_draft(conn, account, &person)?;
        settle_draft(conn, account, &others)?;
        changed.extend(join_chats(conn, account, main, left)?);
        join_choices(conn, account, main, left)?;
    }
    replace_all(conn, &rules::join_addresses(joined, main, left))?;
    Ok(changed)
}

/// Makes `address` a person of its own; returns the conversations it
/// changed.
pub(super) fn separate(
    conn: &Connection,
    address: &EmailAddress,
) -> Result<Vec<ConversationId>, StorageError> {
    let joined = all(conn)?;
    let person = addresses_of(&joined, address);
    if person.len() < 2 {
        return Ok(Vec::new());
    }
    let accounts = accounts(conn)?;
    for account in &accounts {
        settle_draft(conn, *account, &person)?;
    }
    let joined = rules::separate_address(joined, address);
    replace_all(conn, &joined)?;
    // The chats stay with the first address; the others leave.
    let stays = &person[0];
    let leaves = if address == stays {
        main_address(&joined, &person[1])
    } else {
        address
    };
    let goes = |address: &EmailAddress| main_address(&joined, address) == leaves;
    let mut changed = Vec::new();
    for account in accounts {
        let locked = is_locked(conn, account, stays)?;
        changed.extend(split_chat(conn, account, &person, leaves, goes)?);
        for peer in [stays, leaves] {
            if locked && !is_locked(conn, account, peer)? {
                save_pending_choice(conn, &PendingChoice::locked(account, direct(peer)))?;
            }
        }
        forget_answers(conn, account)?;
    }
    prune_contacts(conn)?;
    Ok(changed)
}

/// The accounts not being deleted.
fn accounts(conn: &Connection) -> Result<Vec<AccountId>, StorageError> {
    conn.prepare_cached("SELECT id FROM accounts WHERE deleting = 0")?
        .query_and_then([], |row| parse(&text(row, 0)?, "account id"))?
        .collect()
}

fn direct(peer: &EmailAddress) -> ConversationKey {
    ConversationKey::Direct { peer: peer.clone() }
}

/// Moves the chat with `left` into the one with `main`.
fn join_chats(
    conn: &Connection,
    account: AccountId,
    main: &EmailAddress,
    left: &EmailAddress,
) -> Result<Vec<ConversationId>, StorageError> {
    let Some(gone) = find_conversation(conn, account, &direct(left))? else {
        return Ok(Vec::new());
    };
    let (mut heir, is_new) = match find_conversation(conn, account, &direct(main))? {
        Some(chat) => (chat, false),
        None => (begin(conn, account, main, gone.created_at)?, true),
    };
    let messages = message_ids(conn, gone.id)?;
    move_messages(conn, &messages, heir.id)?;
    heir.recount(counted(conn, heir.id)?);
    heir.join(&gone, is_new);
    save_conversation(conn, &heir)?;
    hand_over(conn, gone.id, heir.id)?;
    Ok(vec![heir.id, gone.id])
}

/// A new chat with `peer`, stored.
fn begin(
    conn: &Connection,
    account: AccountId,
    peer: &EmailAddress,
    now: Timestamp,
) -> Result<Conversation, StorageError> {
    let name = upsert_contact(conn, &Mailbox::new(peer.clone(), None))?;
    let title = Mailbox::new(peer.clone(), name).display_name().to_owned();
    let chat = new_conversation(conn, account, direct(peer), Some(title), now)?;
    save_conversation(conn, &chat)?;
    Ok(chat)
}

/// What waits for a chat with `left` waits for one with `main`, or is set on
/// it if it is there.
fn join_choices(
    conn: &Connection,
    account: AccountId,
    main: &EmailAddress,
    left: &EmailAddress,
) -> Result<(), StorageError> {
    let Some(waiting) = take_pending_choice(conn, account, &direct(left))? else {
        return Ok(());
    };
    if let Some(mut chat) = find_conversation(conn, account, &direct(main))? {
        waiting.join_into(&mut chat);
        return save_conversation(conn, &chat);
    }
    let choice = match take_pending_choice(conn, account, &direct(main))? {
        Some(ours) => ours.joined_with(&waiting),
        None => PendingChoice {
            key: direct(main),
            ..waiting
        },
    };
    save_pending_choice(conn, &choice)
}

/// One that did not go out is not what the chat goes on with.
const NEWEST_SQL: &str = concat!(
    "SELECT id FROM messages
     WHERE conversation_id = ?1 AND (direction = 'in' OR status = 'sent') AND ",
    stands_alone!(),
    " ORDER BY date DESC, seq DESC LIMIT 1"
);

/// Writes down which address of the `person` the draft of their chat goes
/// to, before that would change.
fn settle_draft(
    conn: &Connection,
    account: AccountId,
    person: &[EmailAddress],
) -> Result<(), StorageError> {
    let Some(chat) = find_conversation(conn, account, &direct(&person[0]))? else {
        return Ok(());
    };
    let Some(draft) = load_draft(conn, chat.id)? else {
        return Ok(());
    };
    let answered = match draft.reply_to {
        Some(reply_to) => Some(reply_to),
        None => first_row(
            &mut conn.prepare_cached(NEWEST_SQL)?,
            [chat.id.to_string()],
            |row| parse(&text(row, 0)?, "message id"),
        )?,
    };
    let answered = answered.map(|id| load_message(conn, id)).transpose()?;
    let to = receiver(person, answered.as_ref(), draft.to.as_ref());
    conn.prepare_cached("UPDATE drafts SET to_address = ?2 WHERE conversation_id = ?1")?
        .execute(params![
            chat.id.to_string(),
            to.as_ref().map(EmailAddress::as_str)
        ])?;
    Ok(())
}

/// Moves what the chat with the first of the `person`'s addresses has from
/// and to an address that `goes` into a chat of its own with `leaves`.
fn split_chat(
    conn: &Connection,
    account: AccountId,
    person: &[EmailAddress],
    leaves: &EmailAddress,
    goes: impl Fn(&EmailAddress) -> bool,
) -> Result<Vec<ConversationId>, StorageError> {
    let Some(mut chat) = find_conversation(conn, account, &direct(&person[0]))? else {
        return Ok(Vec::new());
    };
    let moves = |message: &Message| correspondent(message, person).is_some_and(&goes);
    // One message at a time: there may be thousands, each with its text.
    let mut moving = Vec::new();
    for id in message_ids(conn, chat.id)? {
        if moves(&load_message(conn, id)?) {
            moving.push(id);
        }
    }
    let draft = load_draft(conn, chat.id)?;
    let draft = draft.filter(|draft| draft.to.as_ref().is_some_and(&goes));
    if moving.is_empty() && draft.is_none() {
        return Ok(Vec::new());
    }
    let mut new = begin(conn, account, leaves, chat.created_at)?;
    move_messages(conn, &moving, new.id)?;
    new.recount(counted(conn, new.id)?);
    new.split_from(&chat);
    save_conversation(conn, &new)?;
    chat.recount(counted(conn, chat.id)?);
    save_conversation(conn, &chat)?;
    if let Some(draft) = draft {
        take_draft(conn, chat.id)?;
        let draft = Draft {
            conversation_id: new.id,
            ..draft
        };
        replace_draft(conn, &draft)?;
    }
    if chat.stats.message_count == 0 && load_draft(conn, chat.id)?.is_none() {
        conn.prepare_cached("DELETE FROM conversations WHERE id = ?1")?
            .execute([chat.id.to_string()])?;
    }
    Ok(vec![chat.id, new.id])
}

fn is_locked(
    conn: &Connection,
    account: AccountId,
    peer: &EmailAddress,
) -> Result<bool, StorageError> {
    Ok(lock_of(conn, account, &direct(peer))? == Some(Lock::Closed))
}

fn message_ids(conn: &Connection, chat: ConversationId) -> Result<Vec<MessageId>, StorageError> {
    conn.prepare_cached("SELECT id FROM messages WHERE conversation_id = ?1")?
        .query_and_then([chat.to_string()], |row| {
            parse(&text(row, 0)?, "message id")
        })?
        .collect()
}

/// Moves the messages `ids`, and their jobs, to the conversation `to`.
fn move_messages(
    conn: &Connection,
    ids: &[MessageId],
    to: ConversationId,
) -> Result<(), StorageError> {
    let to = to.to_string();
    for sql in [
        "UPDATE messages SET conversation_id = ?2 WHERE id = ?1",
        "UPDATE outbox_jobs SET conversation_id = ?2 WHERE message_id = ?1",
    ] {
        let mut update = conn.prepare_cached(sql)?;
        for id in ids {
            update.execute(params![id.to_string(), to])?;
        }
    }
    Ok(())
}
