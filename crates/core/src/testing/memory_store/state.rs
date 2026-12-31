//! The data behind [`InMemoryStore`](super::InMemoryStore) and the helpers
//! several ports share.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::model::{
    Account, Attachment, AutoLock, Contact, Conversation, ConversationKey, Draft, Folder,
    FolderCursor, ImageSender, JoinedAddress, Lock, Mark, Message, MessageLocation, OutboxJob,
    OwnKey, PeerKey, PendingChoice, Settings, Template, UnreadableMessage,
};
use crate::ports::Typed;
use crate::rules::{main_address, may_stand_on};
use crate::{
    AccountId, AttachmentId, ContactId, ConversationId, CoreError, CoreResult, EmailAddress,
    Mailbox, MessageId, OutboxJobId, TemplateId, Timestamp,
};

/// Everything the store holds, behind one lock like a SQLite transaction.
#[derive(Default)]
pub(super) struct State {
    pub(super) accounts: Vec<Account>,
    pub(super) contacts: Vec<Contact>,
    pub(super) conversations: Vec<Conversation>,
    /// Insertion order is the storage order used to break date ties.
    pub(super) messages: Vec<Message>,
    pub(super) locations: Vec<(AccountId, MessageLocation, MessageId)>,
    pub(super) cursors: Vec<FolderCursor>,
    pub(super) folders: Vec<(AccountId, Folder)>,
    /// In creation order.
    pub(super) outbox: Vec<OutboxJob>,
    /// What the user typed for the jobs that keep it.
    pub(super) typed: HashMap<OutboxJobId, Typed>,
    pub(super) unreadable: Vec<(AccountId, UnreadableMessage)>,
    pub(super) drafts: Vec<Draft>,
    /// `None` until saved.
    pub(super) settings: Option<Settings>,
    pub(super) auto_lock: AutoLock,
    /// Categories restored for conversations not created yet (the SQLite
    /// store's `conversation_choices`).
    pub(super) pending_choices: Vec<PendingChoice>,
    /// Senders whose remote images load (the SQLite store's
    /// `image_senders`).
    pub(super) image_senders: Vec<ImageSender>,
    /// Blocked senders (the SQLite store's `blocked_senders`).
    pub(super) blocked: BTreeSet<EmailAddress>,
    /// Confirmed senders (the SQLite store's `confirmed_senders`).
    pub(super) confirmed: BTreeSet<EmailAddress>,
    /// The user's templates (the SQLite store's `templates`).
    pub(super) templates: BTreeMap<TemplateId, Template>,
    /// Joined addresses (the SQLite store's `joined_addresses`).
    pub(super) joined: Vec<JoinedAddress>,
    /// The user's keys (the SQLite store's `own_keys`).
    pub(super) own_keys: Vec<OwnKey>,
    /// Other people's keys (the SQLite store's `peer_keys`).
    pub(super) peer_keys: Vec<PeerKey>,
    /// `InMemoryStore::fail_image_senders`.
    pub(super) image_senders_fail: bool,
    /// `InMemoryStore::fail_own_key_saves`.
    pub(super) own_key_saves_fail: bool,
    /// `InMemoryStore::fail_job_saves`.
    pub(super) job_saves_fail: bool,
    /// `InMemoryStore::overtake_next_job_save`.
    pub(super) overtaking_job: Option<OutboxJob>,
    /// Messages whose reads fail (`InMemoryStore::fail_message_reads`).
    pub(super) unreadable_rows: Vec<MessageId>,
    /// Accounts whose reads find nothing
    /// (`InMemoryStore::lose_account_reads`).
    pub(super) lost_accounts: Vec<AccountId>,
    /// Downloaded attachments: decoded size and when last used (the
    /// SQLite store's `blob_bytes` and `blob_used_at`).
    pub(super) cached: HashMap<AttachmentId, (u64, Timestamp)>,
    /// The marks not pushed yet, by location (the SQLite store's
    /// `message_locations.seen_pending` and `star_pending`). Only those still
    /// in `locations` count.
    pub(super) pending_marks: Vec<(AccountId, MessageLocation, Mark)>,
    /// The flag the server last had at a location (the SQLite store's
    /// `message_locations.server_seen` and `server_starred`); absent: not
    /// known.
    pub(super) server_marks: HashMap<(AccountId, MessageLocation, Mark), bool>,
    /// Accounts whose deletion was begun (the SQLite store's
    /// `accounts.deleting`).
    pub(super) deleting: Vec<AccountId>,
    /// Deletion steps left before they fail
    /// (`InMemoryStore::fail_deletion_batches_after`).
    pub(super) deletion_batches_left: Option<u32>,
    /// `MessageRepo::message` calls so far (`InMemoryStore::message_reads`).
    pub(super) message_reads: u32,
    /// `OutboxRepo::job_for_message` calls so far.
    pub(super) job_reads: u32,
}

impl State {
    pub(super) fn attachment_mut(&mut self, id: AttachmentId) -> Option<&mut Attachment> {
        self.messages
            .iter_mut()
            .flat_map(|message| &mut message.attachments)
            .find(|attachment| attachment.id == id)
    }

    pub(super) fn require_account(&self, id: AccountId) -> CoreResult<()> {
        if self.accounts.iter().any(|account| account.id == id) {
            Ok(())
        } else {
            Err(CoreError::NotFound("account".into()))
        }
    }

    pub(super) fn conversation(&self, id: ConversationId) -> CoreResult<&Conversation> {
        self.conversations
            .iter()
            .find(|conversation| conversation.id == id)
            .ok_or_else(|| CoreError::NotFound("conversation".into()))
    }

    pub(super) fn conversation_mut(&mut self, id: ConversationId) -> CoreResult<&mut Conversation> {
        self.conversations
            .iter_mut()
            .find(|conversation| conversation.id == id)
            .ok_or_else(|| CoreError::NotFound("conversation".into()))
    }

    /// Creates or refreshes the contact for `peer`; returns the name known now.
    pub(super) fn upsert_contact(&mut self, peer: &Mailbox) -> Option<String> {
        let mut contacts = self.contacts.iter_mut();
        if let Some(contact) = contacts.find(|contact| contact.address == peer.address) {
            if peer.name.is_some() {
                contact.name.clone_from(&peer.name);
            }
            return contact.name.clone();
        }
        self.contacts.push(Contact {
            id: ContactId::new(),
            address: peer.address.clone(),
            name: peer.name.clone(),
        });
        peer.name.clone()
    }

    /// `key`, or the one of the person whom its address was joined to.
    pub(super) fn person_key(&self, key: &ConversationKey) -> ConversationKey {
        let main = |peer| main_address(&self.joined, peer).clone();
        match key.peer() {
            Some(peer) => ConversationKey::Direct { peer: main(peer) },
            None => key.clone(),
        }
    }

    /// Index of the conversation with `key`, created if missing. The one
    /// place conversations are created: a new one takes the pending
    /// choice for its key, which is used up. A joined address means the chat
    /// of its person.
    pub(super) fn conversation_index(
        &mut self,
        account: AccountId,
        key: &ConversationKey,
        title: Option<String>,
        now: Timestamp,
    ) -> usize {
        let (key, title) = match key.peer() {
            Some(peer) if main_address(&self.joined, peer) != peer => {
                let main = main_address(&self.joined, peer).clone();
                let nameless = |address: &EmailAddress| Mailbox::new(address.clone(), None);
                let name = self.upsert_contact(&nameless(&main));
                let name = name.or_else(|| self.upsert_contact(&nameless(peer)));
                let title = Mailbox::new(main.clone(), name).display_name().to_owned();
                (&ConversationKey::Direct { peer: main }, Some(title))
            }
            _ => (key, title),
        };
        if let Some(index) = self
            .conversations
            .iter()
            .position(|conversation| conversation.account_id == account && conversation.key == *key)
        {
            return index;
        }
        let mut conversation = Conversation::new(account, key.clone(), title, now);
        if let Some(index) = self
            .pending_choices
            .iter()
            .position(|choice| choice.account_id == account && choice.key == *key)
        {
            let choice = self.pending_choices.remove(index);
            choice.apply_to(&mut conversation);
        }
        if key.peer().is_some_and(|peer| self.blocked.contains(peer)) {
            conversation.set_archived(true);
        }
        self.conversations.push(conversation);
        self.conversations.len() - 1
    }

    /// The conversation got an encrypted message: its lock closes, unless
    /// the user chose for it, or the account cannot encrypt.
    pub(super) fn close_lock(&mut self, id: ConversationId) -> CoreResult<()> {
        let account = self.conversation(id)?.account_id;
        if self.own_keys.iter().any(|key| key.account_id == account) {
            self.conversation_mut(id)?.lock.get_or_insert(Lock::Closed);
        }
        Ok(())
    }

    /// The newest message; with `reactions`, that may be one put on another
    /// message ([`Self::target_of`]).
    pub(super) fn last_message(&self, chat: ConversationId, reactions: bool) -> Option<&Message> {
        // `max_by_key` returns the last of equal maxima: newest date, then
        // latest stored, like `ORDER BY date DESC, seq DESC`.
        self.messages
            .iter()
            .filter(|message| message.conversation_id == chat)
            .filter(|message| reactions || self.target_of(message).is_none())
            .max_by_key(|message| message.date)
    }

    /// The message that `reaction` is shown on; `None` if it is shown as a
    /// message of its own, or is no reaction.
    pub(super) fn target_of(&self, reaction: &Message) -> Option<&Message> {
        reaction.reaction.as_ref()?;
        let target = reaction.in_reply_to.as_deref()?;
        self.messages.iter().find(|message| {
            message.message_id_header == target
                && message.account_id == reaction.account_id
                && message.conversation_id == reaction.conversation_id
                && message.reaction.is_none()
                && may_stand_on(reaction, message)
        })
    }

    pub(super) fn prune_contacts(&mut self) {
        let peers: Vec<EmailAddress> = self
            .conversations
            .iter()
            .filter_map(|conversation| match &conversation.key {
                ConversationKey::Direct { peer } => Some(peer.clone()),
                ConversationKey::Thread { .. } => None,
            })
            .collect();
        let joined = &self.joined;
        self.contacts
            .retain(|contact| peers.contains(main_address(joined, &contact.address)));
    }
}

pub(super) fn to_usize(limit: u32) -> usize {
    usize::try_from(limit).unwrap_or(usize::MAX)
}
