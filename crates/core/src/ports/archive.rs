//! The store port of export and import (ADR 0013): the rows an export
//! reads and an import writes. Turning them into an
//! [`Archive`](crate::model::Archive) (reading draft files, new account
//! ids) is the export service's work.

use std::fmt;

use async_trait::async_trait;

use crate::model::{
    Account, ArchivedContact, Contact, ConversationKey, Draft, DraftAttachment, JoinedAddress,
    OwnKey, PendingChoice, Settings, Template,
};
use crate::{AccountId, CoreError, CoreResult, EmailAddress, Mailbox, Timestamp};

/// Reads and restores everything an export holds.
#[async_trait]
pub trait ArchiveRepo: Send + Sync {
    /// In one read transaction: the settings; the accounts not being
    /// deleted, oldest first; every contact, by
    /// [`Contact::sort_key`]; for those accounts, what the user
    /// set for each conversation ([`PendingChoice::of`]) and the pending
    /// choices not used yet; and their drafts with the key and
    /// title of their conversation; the blocked and the confirmed senders;
    /// the templates; and the joined addresses. Choices, drafts and
    /// templates come in no particular order.
    async fn archive_rows(&self) -> CoreResult<ArchiveRows>;

    /// Writes `rows` in one transaction: the settings are replaced; the
    /// accounts and contacts inserted (an address listed twice keeps the
    /// first name given); the templates added, but for those there are
    /// already (by id: the user may have changed one since); the senders
    /// blocked or confirmed and the addresses joined, but for those of the
    /// accounts; the choices stored as pending (one per account and key, the
    /// last wins); and for every non-empty draft its
    /// conversation is created (title from the draft, created at `now`,
    /// taking a pending choice for its key) and the draft saved with no
    /// reply target, updated at `now`. No other conversation is created:
    /// the rest come back with sync, and take their choice then.
    ///
    /// `Validation`, writing nothing, if any account is stored (also one
    /// being deleted) or [`RestoreRows::check`] refuses the rows.
    async fn restore(&self, rows: &RestoreRows, now: Timestamp) -> CoreResult<()>;
}

/// What [`ArchiveRepo::archive_rows`] reads.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchiveRows {
    /// The settings.
    pub settings: Settings,
    /// Accounts not being deleted, oldest first.
    pub accounts: Vec<Account>,
    /// Every contact.
    pub contacts: Vec<Contact>,
    /// What the user set for conversations, existing and pending.
    pub choices: Vec<PendingChoice>,
    /// Drafts with their conversation's key and title.
    pub drafts: Vec<DraftRow>,
    /// The blocked senders.
    pub blocked: Vec<EmailAddress>,
    /// The confirmed senders.
    pub confirmed: Vec<EmailAddress>,
    /// The user's templates.
    pub templates: Vec<Template>,
    /// The addresses joined to others, in the order they were joined.
    pub joined: Vec<JoinedAddress>,
}

/// A stored draft with what identifies its conversation across an import.
#[derive(Clone, PartialEq, Eq)]
pub struct DraftRow {
    /// The conversation's key.
    pub key: ConversationKey,
    /// The conversation's title.
    pub title: Option<String>,
    /// The draft.
    pub draft: Draft,
}

/// What [`ArchiveRepo::restore`] writes.
#[derive(Clone, PartialEq, Eq)]
pub struct RestoreRows {
    /// The settings, already validated.
    pub settings: Settings,
    /// Accounts with new ids; their secrets are not stored yet.
    pub accounts: Vec<Account>,
    /// Contacts.
    pub contacts: Vec<ArchivedContact>,
    /// What the user set for conversations, stored as pending.
    pub choices: Vec<PendingChoice>,
    /// Drafts; their files are already in the blob store.
    pub drafts: Vec<RestoredDraft>,
    /// The keys of accounts that had encryption switched on.
    pub keys: Vec<OwnKey>,
    /// The blocked senders.
    pub blocked: Vec<EmailAddress>,
    /// The confirmed senders.
    pub confirmed: Vec<EmailAddress>,
    /// The user's templates.
    pub templates: Vec<Template>,
    /// The addresses joined to others, in the order they were joined.
    pub joined: Vec<JoinedAddress>,
}

impl RestoreRows {
    /// The checks of [`ArchiveRepo::restore`] that need no stored data:
    /// `Validation` if two accounts share an id or an address of the user, a choice or
    /// a draft names an account not in [`Self::accounts`], or two drafts
    /// share a conversation (account and key), or one address is joined
    /// to two, or to one that is joined itself, or has a choice or a draft of
    /// its own, or is blocked without the other addresses of its person.
    pub fn check(&self) -> CoreResult<()> {
        for (index, account) in self.accounts.iter().enumerate() {
            if self.accounts[..index]
                .iter()
                .any(|other| other.id == account.id || shares_address(other, account))
            {
                return Err(CoreError::Validation(
                    "two accounts in the export share an address".into(),
                ));
            }
        }
        let named = self.choices.iter().map(|choice| choice.account_id);
        let named = named.chain(self.drafts.iter().map(|draft| draft.account_id));
        let mut named = named.chain(self.keys.iter().map(|key| key.account_id));
        if named.any(|id| !self.accounts.iter().any(|account| account.id == id)) {
            return Err(CoreError::Validation(
                "the export names an account it does not hold".into(),
            ));
        }
        for (index, draft) in self.drafts.iter().enumerate() {
            if self.drafts[..index]
                .iter()
                .any(|other| other.account_id == draft.account_id && other.key == draft.key)
            {
                return Err(CoreError::Validation(
                    "two drafts in the export share a conversation".into(),
                ));
            }
        }
        let is_joined = |address: &EmailAddress| self.joined.iter().any(|j| j.address == *address);
        let keys = self.choices.iter().map(|choice| &choice.key);
        let mut keys = keys.chain(self.drafts.iter().map(|draft| &draft.key));
        let twice = |(index, joined): (usize, &JoinedAddress)| {
            let mut before = self.joined[..index].iter();
            before.any(|other| other.address == joined.address)
        };
        let is_blocked = |address: &EmailAddress| self.blocked.contains(address);
        let blocked_apart =
            |joined: &JoinedAddress| is_blocked(&joined.address) != is_blocked(&joined.main);
        if self.joined.iter().any(|joined| is_joined(&joined.main))
            || self.joined.iter().enumerate().any(twice)
            || keys.any(|key| key.peer().is_some_and(is_joined))
            || self.joined.iter().any(blocked_apart)
        {
            return Err(CoreError::Validation(
                "the export joins addresses that cannot be".into(),
            ));
        }
        Ok(())
    }
}

fn shares_address(one: &Account, other: &Account) -> bool {
    one.own_addresses().iter().any(|own| other.is_own(own))
}

/// A draft to restore with its conversation.
#[derive(Clone, PartialEq, Eq)]
pub struct RestoredDraft {
    /// The conversation's account (one of [`RestoreRows::accounts`]).
    pub account_id: AccountId,
    /// The conversation's key.
    pub key: ConversationKey,
    /// The conversation's title.
    pub title: Option<String>,
    /// What the user typed.
    pub body_text: String,
    /// Blind copy recipients.
    pub bcc: Vec<Mailbox>,
    /// Attached files, in order.
    pub attachments: Vec<DraftAttachment>,
}

impl fmt::Debug for ArchiveRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchiveRows")
            .field("accounts", &self.accounts.len())
            .field("contacts", &self.contacts.len())
            .field("choices", &self.choices.len())
            .field("drafts", &self.drafts.len())
            .field("blocked", &self.blocked.len())
            .field("confirmed", &self.confirmed.len())
            .field("templates", &self.templates.len())
            .field("joined", &self.joined.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for DraftRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DraftRow")
            .field("key", &self.key)
            .field("draft", &self.draft)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for RestoreRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestoreRows")
            .field("accounts", &self.accounts.len())
            .field("contacts", &self.contacts.len())
            .field("choices", &self.choices.len())
            .field("drafts", &self.drafts.len())
            .field("blocked", &self.blocked.len())
            .field("confirmed", &self.confirmed.len())
            .field("templates", &self.templates.len())
            .field("joined", &self.joined.len())
            .finish_non_exhaustive()
    }
}

impl RestoredDraft {
    /// Whether [`ArchiveRepo::restore`] skips it: no text (blank counts
    /// as none), no Bcc and no files, as `Draft::is_empty`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.body_text.trim().is_empty() && self.bcc.is_empty() && self.attachments.is_empty()
    }
}

impl fmt::Debug for RestoredDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestoredDraft")
            .field("account_id", &self.account_id)
            .field("key", &self.key)
            .field("text_len", &self.body_text.len())
            .field("bcc", &self.bcc.len())
            .field("attachments", &self.attachments)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;
    use crate::testing::fixtures::{account, addr, mailbox};
    use crate::{BlobId, ConversationId, Timestamp};

    fn key() -> ConversationKey {
        ConversationKey::Direct {
            peer: addr("anna@pulse.example"),
        }
    }

    fn attachment() -> DraftAttachment {
        DraftAttachment {
            file_name: "salary.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 3,
            blob: BlobId::new(),
        }
    }

    fn assert_redacted(debug: &str) {
        for private in ["anna", "Anna", "secret", "salary", "pulse.example"] {
            assert!(!debug.contains(private), "{private} in {debug}");
        }
    }

    #[test]
    fn rows_debug_shows_counts_and_ids_only() {
        let owner = account();
        let draft = Draft {
            conversation_id: ConversationId::new(),
            account_id: owner.id,
            body_text: "secret plans".into(),
            reply_to: None,
            bcc: vec![mailbox("secret@pulse.example", None)],
            attachments: vec![attachment()],
            updated_at: Timestamp::from_millis(1),
            from: None,
            to: None,
            unsigned: false,
        };
        let choice = PendingChoice {
            account_id: owner.id,
            key: key(),
            category: Some(Category::Chat),
            pinned: false,
            muted: false,
            reminder: None,
            lock: None,
        };
        let read = ArchiveRows {
            settings: Settings::default(),
            accounts: vec![owner.clone()],
            contacts: Vec::new(),
            choices: vec![choice.clone()],
            drafts: vec![DraftRow {
                key: key(),
                title: Some("Anna".into()),
                draft,
            }],
            blocked: vec![addr("secret@pulse.example")],
            confirmed: vec![addr("secret@pulse.example")],
            templates: Vec::new(),
            joined: Vec::new(),
        };
        let restored = RestoreRows {
            settings: Settings::default(),
            accounts: vec![owner.clone()],
            contacts: vec![ArchivedContact {
                address: addr("anna@pulse.example"),
                name: Some("Anna".into()),
            }],
            choices: vec![choice],
            drafts: vec![RestoredDraft {
                account_id: owner.id,
                key: key(),
                title: Some("Anna".into()),
                body_text: "secret plans".into(),
                bcc: vec![mailbox("secret@pulse.example", Some("Anna"))],
                attachments: vec![attachment()],
            }],
            keys: Vec::new(),
            blocked: vec![addr("secret@pulse.example")],
            confirmed: vec![addr("secret@pulse.example")],
            templates: Vec::new(),
            joined: Vec::new(),
        };
        let debugs = [
            format!("{read:?}"),
            format!("{:?}", read.drafts[0]),
            format!("{restored:?}"),
            format!("{:?}", restored.drafts[0]),
        ];
        for debug in &debugs {
            assert_redacted(debug);
        }
        assert!(debugs[0].contains("drafts: 1"), "{}", debugs[0]);
        assert!(debugs[2].contains("contacts: 1"), "{}", debugs[2]);
    }
}
