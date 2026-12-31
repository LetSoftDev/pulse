//! Filing mail again when the user's addresses change: the contract of
//! [`AccountRepo::update_account`](pulse_core::ports::AccountRepo::update_account),
//! in the caller's transaction.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use pulse_core::model::{
    Account, Conversation, ConversationKey, Counted, Direction, Message, MessageKind,
};
use pulse_core::rules::{Filing, conversation_title, refile};
use pulse_core::{AccountId, ConversationId, EmailAddress, Mailbox, MessageId, Timestamp};
use rusqlite::{Connection, params};

use super::blocked_senders::is_quiet;
use super::choices::new_conversation;
use super::codec::{enum_value, parse, text};
use super::contacts::{prune_contacts, upsert_contact};
use super::drafts::{load_draft, replace_draft, take_draft};
use super::keys::close_lock;
use super::rows::{
    CONVERSATION_COLUMNS, conversation_from_row, find_conversation, load_conversation,
    load_message, save_conversation,
};
use crate::StorageError;

/// Where the newest message of a conversation went: its date and `seq`, then
/// the conversation.
type Heir = ((Timestamp, i64), ConversationId);

/// Files again what names an address that `account` has now and did not have
/// `before`, or the other way round.
pub(super) fn refile_account(
    conn: &Connection,
    account: &Account,
    before: &[EmailAddress],
) -> Result<(), StorageError> {
    let own = account.own_addresses();
    let mut made = BTreeSet::new();
    // The conversations mail moves to or from, and whether each was quiet.
    let mut touched = BTreeMap::new();
    let mut heirs: BTreeMap<ConversationId, Heir> = BTreeMap::new();
    // One message at a time: there may be thousands, each with its text.
    for (seq, id) in naming(conn, account, before)? {
        let mut message = load_message(conn, id)?;
        touch(conn, message.conversation_id, &mut touched)?;
        let filing = refile(&mut message, &own);
        let (left, at) = (message.conversation_id, (message.date, seq));
        if let Some(filing) = filing {
            let subject = message.subject.as_deref();
            message.conversation_id =
                open(conn, account, &filing, subject, message.date, &mut made)?;
        }
        let now = message.conversation_id;
        touch(conn, now, &mut touched)?;
        save_filing(conn, seq, &message)?;
        if left != now && heirs.get(&left).is_none_or(|(newest, _)| *newest < at) {
            heirs.insert(left, (at, now));
        }
    }
    let new = made.clone();
    for &id in touched.keys() {
        let mut conversation = load_conversation(conn, id)?;
        conversation.recount(counted(conn, id)?);
        save_conversation(conn, &conversation)?;
    }
    let mut heirs: Vec<(ConversationId, Heir)> = heirs.into_iter().collect();
    heirs.sort_by_key(|(_, (at, _))| *at);
    for (left, (_, heir)) in heirs {
        absorb(conn, left, heir, touched[&left], &mut made)?;
    }
    for chat in chats_with_oneself(conn, account)? {
        let me = Mailbox::new(account.address.clone(), None);
        let heir = open_direct(conn, account, &me, chat.created_at, &mut made)?;
        // An address of the user's own is not blocked.
        absorb(conn, chat.id, heir, false, &mut made)?;
    }
    for (id, was_quiet) in touched {
        settle(conn, id, was_quiet, new.contains(&id))?;
    }
    forget_answers(conn, account.id)?;
    prune_contacts(conn)
}

/// Notes whether the conversation `id` is quiet before any of its mail moves.
fn touch(
    conn: &Connection,
    id: ConversationId,
    touched: &mut BTreeMap<ConversationId, bool>,
) -> Result<(), StorageError> {
    if let Entry::Vacant(new) = touched.entry(id) {
        new.insert(is_quiet(conn, id)?);
    }
    Ok(())
}

const NAMING_SQL: &str = "\
    SELECT seq, id FROM messages
    WHERE account_id = ?1 AND (from_address = ?2 OR seq IN
        (SELECT message_seq FROM message_recipients WHERE address = ?2 AND role <> 'bcc'))";

/// The messages of `account` from or to an address that came or went, in
/// storage order.
fn naming(
    conn: &Connection,
    account: &Account,
    before: &[EmailAddress],
) -> Result<BTreeMap<i64, MessageId>, StorageError> {
    let now = &account.aliases;
    let came = now.iter().filter(|address| !before.contains(address));
    let went = before.iter().filter(|address| !now.contains(address));
    let mut statement = conn.prepare_cached(NAMING_SQL)?;
    let mut found = BTreeMap::new();
    for address in came.chain(went) {
        let named = params![account.id.to_string(), address.as_str()];
        for row in statement.query_and_then(named, |row| -> Result<_, StorageError> {
            Ok((row.get(0)?, parse(&text(row, 1)?, "message id")?))
        })? {
            let (seq, id) = row?;
            found.insert(seq, id);
        }
    }
    Ok(found)
}

/// Stores what [`refile`] and the new conversation changed of `message`.
fn save_filing(conn: &Connection, seq: i64, message: &Message) -> Result<(), StorageError> {
    let conversation = message.conversation_id.to_string();
    conn.prepare_cached(
        "UPDATE messages SET conversation_id = ?2, direction = ?3, kind = ?4, status = ?5,
             seen = ?6
         WHERE seq = ?1",
    )?
    .execute(params![
        seq,
        conversation,
        message.direction.as_str(),
        message.kind.as_str(),
        message.status.as_str(),
        message.seen,
    ])?;
    if message.bcc.is_empty() {
        conn.prepare_cached(
            "DELETE FROM message_recipients WHERE message_seq = ?1 AND role = 'bcc'",
        )?
        .execute([seq])?;
    }
    conn.prepare_cached("UPDATE outbox_jobs SET conversation_id = ?2 WHERE message_id = ?1")?
        .execute(params![message.id.to_string(), conversation])?;
    if message.encryption.is_some() {
        close_lock(conn, message.conversation_id)?;
    }
    Ok(())
}

/// The conversation of `filing`. One `made` for it is new.
fn open(
    conn: &Connection,
    account: &Account,
    filing: &Filing,
    subject: Option<&str>,
    date: Timestamp,
    made: &mut BTreeSet<ConversationId>,
) -> Result<ConversationId, StorageError> {
    if let Some(peer) = &filing.peer {
        return open_direct(conn, account, peer, date, made);
    }
    if let Some(known) = find_conversation(conn, account.id, &filing.key)? {
        return Ok(known.id);
    }
    let title = conversation_title(filing, subject);
    let new = new_conversation(conn, account.id, filing.key.clone(), title, date)?;
    save_conversation(conn, &new)?;
    made.insert(new.id);
    Ok(new.id)
}

/// The chat with `peer`. One that is new takes the name of the person as it
/// becomes known.
fn open_direct(
    conn: &Connection,
    account: &Account,
    peer: &Mailbox,
    date: Timestamp,
    made: &mut BTreeSet<ConversationId>,
) -> Result<ConversationId, StorageError> {
    let key = ConversationKey::Direct {
        peer: peer.address.clone(),
    };
    let known = find_conversation(conn, account.id, &key)?;
    if let Some(known) = known.as_ref().filter(|known| !made.contains(&known.id)) {
        return Ok(known.id);
    }
    let peer = Mailbox::new(peer.address.clone(), upsert_contact(conn, peer)?);
    let mut chat = match known {
        Some(chat) => chat,
        None => {
            let title = Some(peer.display_name().to_owned());
            new_conversation(conn, account.id, key, title, date)?
        }
    };
    chat.update_title_from_peer(&peer);
    save_conversation(conn, &chat)?;
    made.insert(chat.id);
    Ok(chat.id)
}

/// Puts a conversation that mail was moved to or from out of sight, if only
/// blocked senders write in it, and brings back one that `was_quiet` and is
/// not any more. A quiet thread that was there before stays where the user
/// has it.
fn settle(
    conn: &Connection,
    id: ConversationId,
    was_quiet: bool,
    is_new: bool,
) -> Result<(), StorageError> {
    // It may have been left without messages, and deleted.
    let mut conversation = match load_conversation(conn, id) {
        Err(StorageError::NotFound(_)) => return Ok(()),
        found => found?,
    };
    if !is_quiet(conn, id)? {
        if was_quiet {
            conversation.no_longer_quiet();
        }
    } else if conversation.key.peer().is_some() {
        conversation.set_archived(true);
    } else if is_new {
        conversation.begun_by_blocked();
    }
    save_conversation(conn, &conversation)
}

/// What the conversation counts of each of its messages.
pub(super) fn counted(conn: &Connection, id: ConversationId) -> Result<Vec<Counted>, StorageError> {
    conn.prepare_cached(
        "SELECT direction, kind, seen OR reaction IS NOT NULL, date FROM messages
         WHERE conversation_id = ?1",
    )?
    .query_and_then([id.to_string()], |row| {
        Ok(Counted {
            direction: enum_value(&text(row, 0)?, Direction::parse, "direction")?,
            kind: enum_value(&text(row, 1)?, MessageKind::parse, "message kind")?,
            seen: row.get(2)?,
            date: Timestamp::from_millis(row.get(3)?),
        })
    })?
    .collect()
}

/// Chats with an address that is the user's own by now.
fn chats_with_oneself(
    conn: &Connection,
    account: &Account,
) -> Result<Vec<Conversation>, StorageError> {
    let sql = format!(
        "SELECT {CONVERSATION_COLUMNS} FROM conversations
         WHERE account_id = ?1 AND key_kind = 'direct' AND key_value = ?2"
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let mut chats = Vec::new();
    for alias in &account.aliases {
        let with_alias = params![account.id.to_string(), alias.as_str()];
        for chat in statement.query_and_then(with_alias, conversation_from_row)? {
            chats.push(chat?);
        }
    }
    Ok(chats)
}

/// Deletes the conversation `left` if it has no messages any more; `heir`
/// takes over the rest; not that it was archived, if it `was_quiet`.
fn absorb(
    conn: &Connection,
    left: ConversationId,
    heir: ConversationId,
    was_quiet: bool,
    made: &mut BTreeSet<ConversationId>,
) -> Result<(), StorageError> {
    let mut gone = load_conversation(conn, left)?;
    if gone.stats.message_count > 0 {
        return Ok(());
    }
    let mut conversation = load_conversation(conn, heir)?;
    let is_new = made.remove(&heir);
    if is_new && was_quiet {
        gone.no_longer_quiet();
    }
    conversation.absorb(&gone, is_new);
    save_conversation(conn, &conversation)?;
    hand_over(conn, left, heir)
}

/// Moves the draft of the conversation `left` to `heir`, after one that is
/// there, and deletes `left`.
pub(super) fn hand_over(
    conn: &Connection,
    left: ConversationId,
    heir: ConversationId,
) -> Result<(), StorageError> {
    if let Some(mut draft) = load_draft(conn, left)? {
        draft.conversation_id = heir;
        if let Some(current) = load_draft(conn, heir)? {
            draft = current.merged_with(draft);
        }
        take_draft(conn, left)?;
        replace_draft(conn, &draft)?;
    }
    conn.prepare_cached("DELETE FROM conversations WHERE id = ?1")?
        .execute([left.to_string()])?;
    Ok(())
}

/// Drafts, and what was typed for jobs, no longer answer messages that are
/// in another conversation now.
pub(super) fn forget_answers(conn: &Connection, account: AccountId) -> Result<(), StorageError> {
    for sql in [
        "UPDATE drafts SET reply_to = NULL
         WHERE account_id = ?1 AND reply_to IS NOT NULL AND drafts.conversation_id IS NOT
             (SELECT m.conversation_id FROM messages m WHERE m.id = drafts.reply_to)",
        "UPDATE outbox_jobs SET typed_reply_to = NULL
         WHERE account_id = ?1 AND typed_reply_to IS NOT NULL AND outbox_jobs.conversation_id IS NOT
             (SELECT m.conversation_id FROM messages m WHERE m.id = outbox_jobs.typed_reply_to)",
    ] {
        conn.prepare_cached(sql)?.execute([account.to_string()])?;
    }
    Ok(())
}
