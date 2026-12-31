//! The export archive (ADR 0013, decision U26): what an encrypted export
//! holds, in domain types. The file format lives in `pulse-storage`; the
//! rows the store reads and writes for it in
//! [`ArchiveRepo`](crate::ports::ArchiveRepo).
//!
//! Mail is not exported (it syncs again), nor passwords or tokens. The keys
//! of encrypted mail are: nothing else could bring them back.
//! Archived flags are not kept either: synced mail is incoming and
//! un-archives its conversation (spec §2.3).
//!
//! Every type here holds addresses, names, text or file bytes, so `Debug`
//! shows counts, sizes and kinds only (`docs/ENGINEERING.md` §2).

use std::fmt;

use crate::model::{
    AuthMethod, Category, CategorySource, Conversation, ConversationKey, Endpoint, JoinedAddress,
    Lock, ProviderKind, Reminder, SecretRef, Settings, Template,
};
use crate::{AccountId, EmailAddress, Mailbox, Secret};

string_enum! {
    /// How an exported account signs in. Only the kind is kept: the
    /// password or the OAuth tokens stay in the keychain they were in.
    pub enum SignInKind {
        /// Password or app password.
        Password => "password",
        /// OAuth 2.0 sign-in with the provider.
        OAuth => "oauth2",
    }
}

impl SignInKind {
    /// How `auth` signs in.
    #[must_use]
    pub const fn of(auth: &AuthMethod) -> Self {
        match auth {
            AuthMethod::Password(_) => Self::Password,
            AuthMethod::OAuth2(_) => Self::OAuth,
        }
    }

    /// The sign-in method of this kind whose secret is `secret`.
    #[must_use]
    pub fn with_secret(self, secret: SecretRef) -> AuthMethod {
        match self {
            Self::Password => AuthMethod::Password(secret),
            Self::OAuth => AuthMethod::OAuth2(secret),
        }
    }
}

/// Everything an export holds.
#[derive(Clone, PartialEq, Eq)]
pub struct Archive {
    /// The user's settings.
    pub settings: Settings,
    /// Connected accounts, without secrets.
    pub accounts: Vec<ArchivedAccount>,
    /// People the user corresponds with.
    pub contacts: Vec<ArchivedContact>,
    /// What the user set for conversations by hand.
    pub conversations: Vec<ArchivedConversation>,
    /// Unsent drafts.
    pub drafts: Vec<ArchivedDraft>,
    /// The blocked senders.
    pub blocked: Vec<EmailAddress>,
    /// The confirmed senders.
    pub confirmed: Vec<EmailAddress>,
    /// The user's templates.
    pub templates: Vec<Template>,
    /// The addresses joined to others.
    pub joined: Vec<JoinedAddress>,
}

/// An account as exported: its settings without the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchivedAccount {
    /// The account's own address; identifies it in the archive.
    pub address: EmailAddress,
    /// Name used in the From header of sent mail.
    pub display_name: Option<String>,
    /// Provider kind.
    pub provider: ProviderKind,
    /// Incoming mail server.
    pub imap: Endpoint,
    /// Outgoing mail server.
    pub smtp: Endpoint,
    /// The user name for IMAP and SMTP when it is not the address.
    pub login: Option<String>,
    /// The user's other addresses in the mailbox.
    pub aliases: Vec<EmailAddress>,
    /// The signature.
    pub signature: Option<String>,
    /// How the account signs in (asked again after an import).
    pub sign_in: SignInKind,
    /// How many days of history to sync; `None` means all.
    pub history_days: Option<u32>,
    /// The secret half of its encryption key: the one secret an export holds
    /// (ADR 0025). Without it the encrypted mail could not be read elsewhere.
    pub encryption_key: Option<Secret>,
}

/// A contact as exported.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchivedContact {
    /// The person's address.
    pub address: EmailAddress,
    /// The name seen for them, if any.
    pub name: Option<String>,
}

/// What the user set for a conversation by hand. After an import it
/// waits as a [`PendingChoice`] until sync brings the conversation back.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchivedConversation {
    /// The address of the conversation's account.
    pub account: EmailAddress,
    /// The conversation's key within the account.
    pub key: ConversationKey,
    /// The category the user chose, if any.
    pub category: Option<Category>,
    /// Whether it is pinned.
    pub pinned: bool,
    /// Whether it is muted.
    pub muted: bool,
    /// Its reminder, waiting or already come.
    pub reminder: Option<Reminder>,
    /// Its lock ([`Conversation::lock`]).
    pub lock: Option<Lock>,
}

/// A draft as exported, with what it needs to recreate its conversation.
/// Its reply target is not kept: that message is not there after an
/// import.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchivedDraft {
    /// The address of the conversation's account.
    pub account: EmailAddress,
    /// The conversation's key within the account.
    pub key: ConversationKey,
    /// The conversation's title.
    pub title: Option<String>,
    /// What the user typed.
    pub body_text: String,
    /// Blind copy recipients.
    pub bcc: Vec<Mailbox>,
    /// Attached files, in order.
    pub files: Vec<ArchivedFile>,
}

/// A file attached to an exported draft, with its content.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchivedFile {
    /// The file's name.
    pub file_name: String,
    /// MIME type.
    pub mime_type: String,
    /// The file's bytes.
    pub content: Vec<u8>,
}

/// What the user set for a conversation by hand (category, pinned, muted,
/// a reminder, the lock), kept by its key: when a conversation with that key is
/// created (by sync, by sending, or by opening a chat), it takes the
/// choice, which is used up.
#[derive(Clone, PartialEq, Eq)]
pub struct PendingChoice {
    /// The conversation's account.
    pub account_id: AccountId,
    /// The conversation's key within the account.
    pub key: ConversationKey,
    /// The category the user chose, if any.
    pub category: Option<Category>,
    /// Whether it is pinned.
    pub pinned: bool,
    /// Whether it is muted.
    pub muted: bool,
    /// Its reminder. If it did not come yet, a new conversation waits with
    /// it, also when the time has passed: it comes back soon then.
    pub reminder: Option<Reminder>,
    /// Its lock ([`Conversation::lock`]). Lost, a closed one would open by
    /// itself.
    pub lock: Option<Lock>,
}

impl PendingChoice {
    /// What the user set for `conversation`; `None` if nothing.
    #[must_use]
    pub fn of(conversation: &Conversation) -> Option<Self> {
        let category = (conversation.category_source == CategorySource::Manual)
            .then_some(conversation.category);
        let any = category.is_some()
            || conversation.pinned
            || conversation.muted
            || conversation.reminder.is_some()
            || conversation.lock.is_some();
        any.then(|| Self {
            account_id: conversation.account_id,
            key: conversation.key.clone(),
            category,
            pinned: conversation.pinned,
            muted: conversation.muted,
            reminder: conversation.reminder,
            lock: conversation.lock,
        })
    }

    /// What stays of `conversation` when it is deleted: its closed lock. The
    /// next message to the same people must not go out in the clear because
    /// the chat was cleared.
    #[must_use]
    pub fn left_by(conversation: &Conversation) -> Option<Self> {
        let closed = conversation.lock == Some(Lock::Closed);
        closed.then(|| Self::locked(conversation.account_id, conversation.key.clone()))
    }

    /// A closed lock waiting for the conversation of `account` with `key`.
    #[must_use]
    pub const fn locked(account: AccountId, key: ConversationKey) -> Self {
        Self {
            account_id: account,
            key,
            category: None,
            pinned: false,
            muted: false,
            reminder: None,
            lock: Some(Lock::Closed),
        }
    }

    /// Sets the choice on `conversation`, just created.
    pub fn apply_to(&self, conversation: &mut Conversation) {
        if self.category.is_some() {
            conversation.set_manual_category(self.category);
        }
        conversation.set_pinned(self.pinned);
        conversation.muted = self.muted;
        conversation.lock = self.lock;
        match self.reminder {
            Some(reminder) if reminder.came_at.is_none() => conversation.set_reminder(reminder),
            // It came: the chat stays in its list, perhaps pinned.
            came => conversation.reminder = came,
        }
    }
}

impl fmt::Debug for Archive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Archive")
            .field("accounts", &self.accounts.len())
            .field("contacts", &self.contacts.len())
            .field("conversations", &self.conversations.len())
            .field("drafts", &self.drafts.len())
            .field("blocked", &self.blocked.len())
            .field("confirmed", &self.confirmed.len())
            .field("templates", &self.templates.len())
            .field("joined", &self.joined.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ArchivedAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchivedAccount")
            .field("provider", &self.provider)
            .field("sign_in", &self.sign_in)
            .field("has_encryption_key", &self.encryption_key.is_some())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ArchivedContact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchivedContact").finish_non_exhaustive()
    }
}

impl fmt::Debug for ArchivedConversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchivedConversation")
            .field("key", &self.key)
            .field("category", &self.category)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ArchivedDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchivedDraft")
            .field("key", &self.key)
            .field("text_len", &self.body_text.len())
            .field("bcc", &self.bcc.len())
            .field("files", &self.files)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ArchivedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchivedFile")
            .field("mime_type", &self.mime_type)
            .field("size", &self.content.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for PendingChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingChoice")
            .field("account_id", &self.account_id)
            .field("key", &self.key)
            .field("category", &self.category)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TemplateId;
    use crate::model::Security;
    use crate::testing::fixtures::{addr, mailbox};

    const PRIVATE: [&str; 6] = [
        "anna",
        "Anna",
        "secret",
        "salary",
        "corp.example",
        "root@pulse",
    ];

    fn assert_redacted(debug: &str) {
        for private in PRIVATE {
            assert!(!debug.contains(private), "{private} in {debug}");
        }
    }

    fn archive() -> Archive {
        let endpoint = Endpoint {
            host: "imap.corp.example".into(),
            port: 993,
            security: Security::Tls,
        };
        Archive {
            settings: Settings::default(),
            accounts: vec![ArchivedAccount {
                address: addr("anna@corp.example"),
                display_name: Some("Anna".into()),
                provider: ProviderKind::Generic,
                imap: endpoint.clone(),
                smtp: endpoint,
                login: Some("anna.secret".into()),
                sign_in: SignInKind::Password,
                history_days: None,
                encryption_key: Some(Secret::from("secret key".to_owned())),
                aliases: vec![addr("root@corp.example")],
                signature: Some("Anna".into()),
            }],
            contacts: vec![ArchivedContact {
                address: addr("anna@pulse.example"),
                name: Some("Anna".into()),
            }],
            conversations: vec![ArchivedConversation {
                account: addr("anna@corp.example"),
                key: ConversationKey::Thread {
                    root: "root@pulse.example".into(),
                },
                category: Some(Category::Newsletter),
                pinned: false,
                muted: false,
                reminder: None,
                lock: None,
            }],
            drafts: vec![ArchivedDraft {
                account: addr("anna@corp.example"),
                key: ConversationKey::Direct {
                    peer: addr("anna@pulse.example"),
                },
                title: Some("Anna".into()),
                body_text: "secret plans".into(),
                bcc: vec![mailbox("secret@pulse.example", Some("Anna"))],
                files: vec![ArchivedFile {
                    file_name: "salary.pdf".into(),
                    mime_type: "application/pdf".into(),
                    content: b"secret".to_vec(),
                }],
            }],
            blocked: vec![addr("secret@pulse.example")],
            confirmed: vec![addr("secret@pulse.example")],
            templates: vec![Template {
                id: TemplateId::new(),
                name: "secret name".into(),
                text: "secret text".into(),
            }],
            joined: vec![JoinedAddress {
                address: addr("secret@pulse.example"),
                main: addr("secret@work.example"),
            }],
        }
    }

    #[test]
    fn sign_in_kinds_match_auth_methods() {
        let secret = SecretRef::new("pulse-1");
        for kind in [SignInKind::Password, SignInKind::OAuth] {
            let auth = kind.with_secret(secret.clone());
            assert_eq!(SignInKind::of(&auth), kind);
            assert_eq!(auth.kind(), kind.as_str());
            assert_eq!(auth.secret(), &secret);
        }
    }

    #[test]
    fn archive_debug_shows_counts_only() {
        let debug = format!("{:?}", archive());
        assert_redacted(&debug);
        assert!(debug.contains("accounts: 1"), "{debug}");
        assert!(debug.contains("drafts: 1"), "{debug}");
    }

    #[test]
    fn archived_items_debug_hides_the_users_data() {
        let archive = archive();
        let debugs = [
            format!("{:?}", archive.accounts[0]),
            format!("{:?}", archive.contacts[0]),
            format!("{:?}", archive.conversations[0]),
            format!("{:?}", archive.drafts[0]),
            format!("{:?}", archive.drafts[0].files[0]),
            format!(
                "{:?}",
                PendingChoice {
                    account_id: AccountId::new(),
                    key: archive.conversations[0].key.clone(),
                    category: Some(Category::Chat),
                    pinned: false,
                    muted: false,
                    reminder: None,
                    lock: None,
                }
            ),
        ];
        for debug in &debugs {
            assert_redacted(debug);
        }
        assert!(debugs[4].contains("size: 6"), "{}", debugs[4]);
    }
}
