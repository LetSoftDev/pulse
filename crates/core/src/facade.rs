//! The [`Pulse`] facade: the core as the UI sees it (spec §2.3).

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;

use crate::events::EventStream;
use crate::model::{
    AppLock, Attachment, AutoLock, BookAccess, Category, ConversationDeletion, Draft,
    DraftAttachment, EmbeddedImages, Encryption, Endpoint, FoundServers, ImageSender, Invitation,
    KeyDecision, Lock, OwnerAnswer, PeopleBook, PhotoPreview, ProviderKind, RemoteImages, Settings,
    Template, UnreadableMessage,
};
use crate::ports::{SearchHit, SearchQuery};
use crate::rules::LockState;
use crate::services::SendRequest;
use crate::views::{
    AccountView, Addressing, ChatListItem, ChatListQuery, Correspondence, ExportFile, FileItem,
    FileQuery, ImportReport, LoadedKey, MessageView, OriginalView, PersonKeys, PersonView,
    SenderImages, UnfinishedSends, UnsubscribeOffer,
};
use crate::{
    AccountId, AttachmentId, ConversationId, CoreResult, EmailAddress, Mailbox, MessageId,
    OutboxJobId, Secret, TemplateId, Timestamp,
};

/// How a new account signs in.
pub enum SignIn {
    /// A password or app password.
    Password(Secret),
    /// OAuth in the system browser (Gmail, Outlook).
    OAuth,
}

/// What the "Add account" screen sends.
///
/// `Debug` hides the address, the hosts and the password.
pub struct NewAccount {
    /// The mailbox address, as typed.
    pub address: String,
    /// The name shown on sent mail.
    pub display_name: Option<String>,
    /// The provider; `Generic` for any other IMAP server.
    pub provider: ProviderKind,
    /// The IMAP server; `None` takes the provider's preset. Required for
    /// `Generic`.
    pub imap: Option<Endpoint>,
    /// The SMTP server; `None` takes the provider's preset. Required for
    /// `Generic`.
    pub smtp: Option<Endpoint>,
    /// The login, when it is not the address.
    pub login: Option<String>,
    /// Days of history to download; `None` for all of it.
    pub history_days: Option<u32>,
    /// How it signs in.
    pub sign_in: SignIn,
}

impl fmt::Debug for NewAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let method = match self.sign_in {
            SignIn::Password(_) => "password",
            SignIn::OAuth => "oauth",
        };
        f.debug_struct("NewAccount")
            .field("provider", &self.provider)
            .field("imap", &self.imap)
            .field("smtp", &self.smtp)
            .field("history_days", &self.history_days)
            .field("sign_in", &method)
            .finish_non_exhaustive()
    }
}

/// What an account is to be from now on
/// ([`Pulse::update_account`]): every field replaces the stored one,
/// except the password. `Debug` hides the name, the addresses, the
/// signature, the login and the hosts.
#[derive(Clone)]
pub struct AccountChange {
    /// The account.
    pub account: AccountId,
    /// Name on sent mail.
    pub display_name: Option<String>,
    /// The IMAP server.
    pub imap: Endpoint,
    /// The SMTP server.
    pub smtp: Endpoint,
    /// The login, when it is not the address.
    pub login: Option<String>,
    /// Days of history to download; `None` for all of it.
    pub history_days: Option<u32>,
    /// Other addresses of the user in this mailbox (ADR 0031).
    pub aliases: Vec<EmailAddress>,
    /// Put under the user's first message in a chat.
    pub signature: Option<String>,
    /// A new password; `None` keeps the stored one.
    pub password: Option<Secret>,
}

impl fmt::Debug for AccountChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountChange")
            .field("account", &self.account)
            .field("imap", &self.imap)
            .field("smtp", &self.smtp)
            .field("history_days", &self.history_days)
            .field("new_password", &self.password.is_some())
            .finish_non_exhaustive()
    }
}

/// The core as the UI sees it (spec §2.3): commands, queries returning
/// view models, and the [`CoreEvent`](crate::events::CoreEvent) stream.
///
/// Share it as `Arc<dyn Pulse>`. Errors are [`CoreError`](crate::CoreError)
/// categories, so the UI can show a message and an action. The futures
/// need a tokio runtime (the UI's, or `PulseRuntime::handle()`); they do
/// short work there (storage on that runtime's blocking pool, and one
/// IMAP and one SMTP login when an account is added). Background mail work runs on the
/// runtime that owns the workers.
#[async_trait]
pub trait Pulse: Send + Sync {
    /// Adds an account: checks the address, signs in (the browser for
    /// OAuth), checks one IMAP and one SMTP login, then stores it and starts
    /// its sync.
    /// A failed sign-in stores nothing. `Validation` for a known address
    /// or missing servers; `Auth` for refused credentials; `Network` if
    /// the server cannot be reached; `is_from_outgoing_server` tells which of
    /// the two it was.
    async fn add_account(&self, account: NewAccount) -> CoreResult<AccountId>;
    /// The mail servers for a new account's `address`: known ones for the
    /// large services, else what its domain announces or answers with
    /// (ADR 0018), which takes up to a few seconds. `None` if there are
    /// none or the network is down. `Validation` for a bad address.
    async fn find_servers(&self, address: &str) -> CoreResult<Option<FoundServers>>;
    /// Changes an account's name, servers, login, password and history.
    /// New servers, a new login or a new password are checked with one
    /// IMAP and one SMTP login first; if that fails, nothing changes
    /// (errors as [`add_account`](Self::add_account)). A longer history is
    /// downloaded from where the shorter one ended; after a shorter one,
    /// the mail already here stays. `Validation` for other servers on an
    /// account that signs in in the browser.
    async fn update_account(&self, change: AccountChange) -> CoreResult<()>;
    /// Gives up every [`add_account`](Self::add_account) and
    /// [`update_account`](Self::update_account) under way (the user went
    /// back, or opens the browser again): it stops waiting for the browser
    /// or the server, leaves nothing stored and fails with `Auth`. One that
    /// already stored its account is not undone.
    fn cancel_add_account(&self);
    /// Whether this build can sign in to `provider` in the browser. If
    /// not, Gmail still takes an app password; Outlook takes none (ADR
    /// 0008).
    fn signs_in_in_browser(&self, provider: ProviderKind) -> bool;
    /// Stops the account and deletes its mail, files and keychain
    /// secret. The account leaves [`accounts`](Self::accounts) and the
    /// chat lists at once; its mail is deleted in batches, each reported
    /// with [`CoreEvent::AccountDeletion`](crate::events::CoreEvent::AccountDeletion).
    /// If the call fails or its future is dropped part-way, the account
    /// stays hidden and the removal is finished at the next start.
    /// `Validation` while a message of it is being sent (try again in a
    /// moment); `Uncertain` sends do not block it (warn first with
    /// [`unfinished_sends`](Self::unfinished_sends)).
    async fn remove_account(&self, account: AccountId) -> CoreResult<()>;
    /// Switches end-to-end encryption on for the account (experimental, ADR
    /// 0025): makes the user's key, whose secret half stays in the keychain.
    /// From now on Pulse reads mail encrypted for it and remembers the keys
    /// senders send along. Nothing happens if it is on. Offer to
    /// [`export`](Self::export) at once: without the key nobody can read that
    /// mail again.
    async fn enable_encryption(&self, account: AccountId) -> CoreResult<()>;
    /// Makes a new key for the account (ADR 0028). The old one is revoked
    /// and stays in the keychain, to read the mail written to it. Others
    /// learn the new one from the next message, or from
    /// [`public_key_file`](Self::public_key_file). `Validation`
    /// ([`EncryptionError::UnsentMail`](crate::EncryptionError::UnsentMail))
    /// while a message of the account is not sent yet; `NotFound` if
    /// encryption is switched off.
    async fn replace_key(&self, account: AccountId) -> CoreResult<()>;
    /// The public half of the account's key as text, for an `.asc` file: the
    /// user gives it to others. With the revoked ones it replaced.
    async fn public_key_file(&self, account: AccountId) -> CoreResult<Vec<u8>>;
    /// What each account with encryption knows about the key of `address`;
    /// empty if none has it switched on.
    async fn person_keys(&self, address: EmailAddress) -> CoreResult<Vec<PersonKeys>>;
    /// Stores what the user says about someone's key. `Validation`
    /// ([`EncryptionError::KeyChanged`](crate::EncryptionError::KeyChanged))
    /// if it is not the one they saw any more; `NotFound` if none is known.
    async fn decide_key(
        &self,
        account: AccountId,
        address: EmailAddress,
        decision: KeyDecision,
    ) -> CoreResult<()>;
    /// Takes the key of `address` from an `.asc` file the user picked. It
    /// must name that address. `Validation`
    /// ([`EncryptionError`](crate::EncryptionError)) if it does not, cannot
    /// be used, or is no key.
    async fn load_key(
        &self,
        account: AccountId,
        address: EmailAddress,
        file: Vec<u8>,
    ) -> CoreResult<LoadedKey>;
    /// Tries again to read an encrypted message that could not be read when
    /// it came, and returns how far it got: fetches all of it (over 2 MB it
    /// did not come with the rest) and decrypts it. Without a key nothing is
    /// fetched. `None` if it turns out not to be encrypted after all.
    /// `Validation` if the message is not marked as encrypted; `NotFound` if
    /// it is no longer on the server; `Protocol` if the server sent another
    /// message in its place; `Network`, `Auth` or `Validation` (the
    /// account is not running) as for
    /// [`download_attachment`](Self::download_attachment).
    async fn decrypt_message(&self, message: MessageId) -> CoreResult<Option<Encryption>>;
    /// Stores a new password for a password account and syncs it now.
    async fn set_password(&self, account: AccountId, password: Secret) -> CoreResult<()>;
    /// Signs an OAuth account in again (the browser) and syncs it now.
    async fn start_oauth(&self, account: AccountId) -> CoreResult<()>;
    /// Syncs one account, or every account, now.
    fn sync_now(&self, account: Option<AccountId>);
    /// Every account with what its sync is doing.
    async fn accounts(&self) -> CoreResult<Vec<AccountView>>;
    /// The account's messages sync could not read, for "open elsewhere".
    async fn unreadable_messages(&self, account: AccountId) -> CoreResult<Vec<UnreadableMessage>>;
    /// How many of the account's sends may or may not have gone out, or
    /// wait for their time: the warning before
    /// [`remove_account`](Self::remove_account).
    async fn unfinished_sends(&self, account: AccountId) -> CoreResult<UnfinishedSends>;

    /// Opens (or creates) the chat with `address`, or with the person it was
    /// joined to.
    async fn start_chat(
        &self,
        account: AccountId,
        address: String,
        name: Option<String>,
    ) -> CoreResult<ConversationId>;
    /// Rows of a chat list.
    async fn chat_list(&self, query: ChatListQuery) -> CoreResult<Vec<ChatListItem>>;
    /// How many unread messages the chats have (category `Chat`, neither
    /// archived nor muted), however long the list is.
    async fn unread_in_chats(&self) -> CoreResult<u32>;
    /// The chat-list row of one conversation: the conversation header.
    /// `NotFound` if it is missing or its account is being removed.
    async fn chat(&self, conversation: ConversationId) -> CoreResult<ChatListItem>;
    /// The rows of several conversations, in the order asked for: the chats
    /// search found. Those that [`Self::chat`] does not find are left out.
    async fn chats(&self, conversations: Vec<ConversationId>) -> CoreResult<Vec<ChatListItem>>;
    /// Up to `limit` messages (never more than
    /// [`ConversationService::MAX_PAGE`](crate::services::ConversationService::MAX_PAGE))
    /// before `before` (newest page when `None`), oldest first, each with its outbox job while it has one.
    async fn conversation_page(
        &self,
        conversation: ConversationId,
        before: Option<MessageId>,
        limit: u32,
    ) -> CoreResult<Vec<MessageView>>;
    /// Marks the conversation read here and, through the account's next
    /// sync pass, on the server (`\Seen`), also if that pass comes after
    /// a restart.
    async fn mark_read(&self, conversation: ConversationId) -> CoreResult<()>;
    /// Marks the conversation's newest incoming message unread, here and
    /// on the server like [`Self::mark_read`]. Nothing happens if it is
    /// unread already or there is no incoming message.
    async fn mark_unread(&self, conversation: ConversationId) -> CoreResult<()>;
    /// Puts a star on the message, or takes it off, here and on the server
    /// (`\Flagged`) like [`Self::mark_read`]. `NotFound` if it is gone.
    async fn set_starred(&self, message: MessageId, starred: bool) -> CoreResult<()>;
    /// Moves the conversation to the archive.
    async fn archive(&self, conversation: ConversationId) -> CoreResult<()>;
    /// Brings the conversation back from the archive, and ends its
    /// reminder, waiting or already come.
    async fn unarchive(&self, conversation: ConversationId) -> CoreResult<()>;
    /// Moves the conversation to the archive until `at`, or until new mail
    /// comes in it. Then it is back in its list, marked
    /// ([`ChatListItem::remind_at`]) until something happens in it; the
    /// user is notified at `at`. This works only while Pulse runs: what
    /// was missed comes back at the next start. Replaces a reminder.
    /// `Validation` if `at` is not in the future.
    async fn remind(&self, conversation: ConversationId, at: Timestamp) -> CoreResult<()>;
    /// Lists the conversation before the others of its category, or no
    /// longer. Pinning brings it back from the archive; archiving unpins.
    async fn set_pinned(&self, conversation: ConversationId, pinned: bool) -> CoreResult<()>;
    /// Stops the notices about the conversation's new mail, or shows them
    /// again.
    async fn set_muted(&self, conversation: ConversationId, muted: bool) -> CoreResult<()>;
    /// Moves the conversation to `category`, or back to the automatic one
    /// with `None`.
    async fn classify(
        &self,
        conversation: ConversationId,
        category: Option<Category>,
    ) -> CoreResult<()>;
    /// Whom the user can write to: contacts and the people in their address
    /// book whose name or address contains `query`, by the name to show. Each
    /// has only the name seen in mail: the one in the address book is for the
    /// user's eyes ([`address_book`](Self::address_book)).
    async fn contacts(&self, query: String) -> CoreResult<Vec<Mailbox>>;
    /// The names and photos of the user's address book, as read last; empty
    /// while they do not want them (`Settings::show_contacts`). They are only
    /// for the screen: what goes into a message, a chat or a draft has the
    /// names seen in mail (ADR 0037).
    fn address_book(&self) -> Arc<PeopleBook>;
    /// Reads the address book again. If the user wants it, the system may ask
    /// them first, and the call takes until they answer. A difference is
    /// announced ([`CoreEvent::AddressBookChanged`](crate::events::CoreEvent::AddressBookChanged)).
    async fn read_address_book(&self) -> CoreResult<BookAccess>;
    /// Everyone the user has a direct conversation with whose name (in mail or
    /// in the address book) or address contains `query`, by the name to show; programs that send mail are
    /// marked ([`PersonView::kind`]).
    async fn people(&self, query: String) -> CoreResult<Vec<PersonView>>;
    /// Since when Pulse has mail with the person who has `address`, and the newest files in
    /// it.
    async fn correspondence(&self, address: EmailAddress) -> CoreResult<Correspondence>;
    /// The files of every chat, sent and received ([`FileQuery`]).
    async fn files(&self, query: FileQuery) -> CoreResult<Vec<FileItem>>;
    /// Full-text search.
    async fn search(&self, query: SearchQuery) -> CoreResult<Vec<SearchHit>>;
    /// Who sent the messages `query` matches, whoever it asks for
    /// ([`SearchIndex::senders`](crate::ports::SearchIndex::senders)): the
    /// twenty with the most messages.
    async fn search_senders(&self, query: SearchQuery) -> CoreResult<Vec<Mailbox>>;

    /// The conversation's draft, if any.
    async fn draft(&self, conversation: ConversationId) -> CoreResult<Option<Draft>>;
    /// Stores a file for a draft; the draft refers to it once saved.
    async fn attach_file(
        &self,
        file_name: String,
        mime_type: String,
        content: Vec<u8>,
    ) -> CoreResult<DraftAttachment>;
    /// Saves the draft (an empty one is deleted).
    async fn save_draft(&self, draft: Draft) -> CoreResult<()>;
    /// Deletes the conversation's draft and its files.
    async fn discard_draft(&self, conversation: ConversationId) -> CoreResult<()>;
    /// Queues a message; the outbox sends it. A forward
    /// ([`SendRequest::forward_of`]) carries the original's files; those
    /// not downloaded yet are downloaded first, so it can fail with
    /// `Network` before anything is queued.
    async fn send_message(&self, request: SendRequest) -> CoreResult<OutboxJobId>;
    /// Puts one `emoji` on `message` and tells the people it is between with a
    /// mail of its own (ADR 0038), encrypted if the lock of the conversation
    /// is closed. It waits as long as a message would before it goes out;
    /// [`cancel_outbox`](Self::cancel_outbox) takes it off again until then.
    /// Another one the user put on it, which did not go out yet, goes.
    /// `Validation` unless [`MessageView::can_react`] and the user has not put
    /// this emoji on it yet.
    async fn react(&self, message: MessageId, emoji: String) -> CoreResult<OutboxJobId>;
    /// The emoji the user put on messages last, each once, the newest first.
    async fn used_emoji(&self) -> CoreResult<Vec<String>>;
    /// *Reply* in a notification: sends `text` as if it had been typed in the
    /// conversation, encrypted if its lock is closed, and marks the
    /// conversation read. Its draft stays. On an error nothing goes out and
    /// the user is notified; `text` is the caller's to keep. While Pulse is
    /// locked that is so for every reply.
    async fn reply(&self, conversation: ConversationId, text: String) -> CoreResult<()>;
    /// Whom [`send_message`](Self::send_message) would send `request` to, for
    /// the composer: in a thread that is everyone in the message it answers.
    /// With its lock, which decides
    /// [`SendRequest::encrypted`](crate::services::SendRequest::encrypted).
    async fn recipients(&self, request: SendRequest) -> CoreResult<Addressing>;
    /// The lock of a message to `address` alone, for a forward: there may be
    /// no chat with them yet. `None` while the account has encryption
    /// switched off; `Validation` if it is no address.
    async fn lock_to(
        &self,
        account: AccountId,
        from: EmailAddress,
        address: String,
    ) -> CoreResult<Option<LockState>>;
    /// Closes the conversation's lock, or opens it. Ask before opening one:
    /// the mail providers can read what follows.
    async fn set_lock(&self, conversation: ConversationId, lock: Lock) -> CoreResult<()>;
    /// "Try again" (`Failed`) or "Send again" (`Uncertain`).
    async fn resend_outbox(&self, job: OutboxJobId) -> CoreResult<()>;
    /// "It arrived" (`Uncertain`): the message counts as sent. Nothing goes
    /// out again.
    async fn confirm_outbox(&self, job: OutboxJobId) -> CoreResult<()>;
    /// Takes a message back into the draft: one that waits, failed, or is
    /// being sent and is not complete yet. `Validation` once the server may
    /// have it. A reaction is only taken off.
    async fn cancel_outbox(&self, job: OutboxJobId) -> CoreResult<()>;

    /// The user's settings.
    async fn settings(&self) -> CoreResult<Settings>;
    /// Checks and stores the settings. `Validation` if a value is out of
    /// range; nothing is stored then. A lower attachment cache limit
    /// forgets the least recently used downloads at once.
    async fn update_settings(&self, settings: Settings) -> CoreResult<()>;

    /// Whether Pulse is locked, and when it locks (ADR 0041). While it is
    /// locked the UI shows nothing of the mail and starts nothing; the other
    /// calls work on, for the mail that comes and goes meanwhile. A difference
    /// is announced ([`CoreEvent::AppLockChanged`](crate::events::CoreEvent::AppLockChanged)).
    fn app_lock(&self) -> AppLock;
    /// Changes when Pulse locks, if the user proves to the system that the
    /// computer is theirs, which takes until they answer. `reason` is what the
    /// system says it is for, in their language. Only
    /// [`OwnerAnswer::Confirmed`] changed it, or `Unavailable` if it was to be
    /// turned off.
    async fn set_auto_lock(&self, auto: AutoLock, reason: String) -> CoreResult<OwnerAnswer>;
    /// Locks Pulse now and takes back the notices shown so far. Does nothing
    /// if the user wants no lock.
    async fn lock_app(&self) -> CoreResult<()>;
    /// Unlocks Pulse if the user proves to the system that the computer is
    /// theirs; `reason` as in [`set_auto_lock`](Self::set_auto_lock).
    /// [`OwnerAnswer::Unavailable`] unlocks it too: the computer has no
    /// password any more, which the user should hear.
    async fn unlock_app(&self, reason: String) -> CoreResult<OwnerAnswer>;
    /// The user did something in Pulse, as the client sees it. It keeps the
    /// lock open, unless the time without use had run out before: then this
    /// locks.
    async fn app_used(&self) -> CoreResult<()>;
    /// Locks Pulse if it was not used for as long as the user chose; the
    /// client asks again and again. It is locked before the first `await`, so
    /// a window about to show can ask without waiting.
    async fn lock_if_unused(&self) -> CoreResult<()>;

    /// The user's settings, accounts (without passwords or tokens),
    /// contacts, conversation choices and drafts with their files, as an
    /// export file encrypted under `passphrase` (ADR 0013). Mail is not
    /// in it: it syncs again. The UI writes the file. `Validation` for a
    /// passphrase under 8 characters or an export over 256 MB.
    async fn export(&self, passphrase: Secret) -> CoreResult<ExportFile>;
    /// Restores an export file into a Pulse without accounts, in one go.
    /// Imported accounts need their password or OAuth sign-in again
    /// (they show *needs sign-in*); their mail syncs after that. A known
    /// provider's account gets Pulse's servers for it, whatever the file
    /// says. `Validation`, restoring nothing, if Pulse has an account, or the
    /// file is not an export, is too large, is damaged, or the
    /// passphrase is wrong.
    async fn import(&self, file: Vec<u8>, passphrase: Secret) -> CoreResult<ImportReport>;

    /// Downloads the attachment if it is not here yet (or just marks it
    /// used), and returns it with its blob. Older downloads beyond the
    /// cache limit are forgotten (they show *Download* again). A message
    /// not sent yet gives the file from its outbox copy. `NotFound` if the
    /// message is no longer on the server; `Validation` if it is larger
    /// than 64 MB or the account is not running; `Network`/`Auth` as for
    /// sync.
    async fn download_attachment(&self, attachment: AttachmentId) -> CoreResult<Attachment>;
    /// Like [`download_attachment`](Self::download_attachment), and
    /// returns the file's bytes, for saving it. The file is read before
    /// any other download can evict it. Errors as for
    /// `download_attachment`.
    async fn attachment_content(&self, attachment: AttachmentId) -> CoreResult<Vec<u8>>;
    /// Small copies of the message's photos
    /// ([`AttachmentMeta::is_photo`](crate::model::AttachmentMeta::is_photo))
    /// for the chat to show (ADR 0017). Photos not here yet are downloaded
    /// as by [`download_attachment`](Self::download_attachment), from the
    /// user's own mail server, without an event. A photo missing from the
    /// result cannot be shown: offer it as a file. `Network`, `Auth` or
    /// `Storage` if trying again later may work; `NotFound` if the message
    /// is missing.
    async fn photo_previews(
        &self,
        message: MessageId,
    ) -> CoreResult<HashMap<AttachmentId, PhotoPreview>>;
    /// The meetings that calendar files of the message
    /// ([`AttachmentMeta::is_invitation`](crate::model::AttachmentMeta::is_invitation))
    /// invite to, change or cancel, by file (ADR 0035). Fetched, and with the
    /// errors, as [`photo_previews`](Self::photo_previews). A file missing
    /// from the result is a file like any other.
    async fn invitations(
        &self,
        message: MessageId,
    ) -> CoreResult<HashMap<AttachmentId, Invitation>>;
    /// The same small copy as in [`photo_previews`](Self::photo_previews)
    /// for a file of a draft; `None` if it is no photo
    /// Pulse can show.
    async fn draft_photo_preview(&self, file: DraftAttachment) -> CoreResult<Option<PhotoPreview>>;
    /// The message as the server holds it (RFC 5322 bytes), for "Save
    /// original (.eml)"; a message not sent yet gives the bytes Pulse will
    /// send. The UI writes the file. Errors as for
    /// [`download_attachment`](Self::download_attachment).
    async fn message_source(&self, message: MessageId) -> CoreResult<Vec<u8>>;
    /// The message as its sender wrote it, for "Show original" (spec
    /// §3.2): its stored HTML cleaned by the codec, its text when it has
    /// no HTML, or [`OriginalView::Omitted`] when the HTML was too large
    /// to keep. Nothing is fetched from the server. Remote images stay
    /// only with [`RemoteImages::Allowed`], and the message's own pictures
    /// only when they are in `embedded`
    /// ([`embedded_images`](Self::embedded_images); empty before that).
    /// `NotFound` if the message is missing; `Validation` if the HTML is
    /// too complex to clean (offer *Save original*).
    async fn original_message(
        &self,
        message: MessageId,
        remote: RemoteImages,
        embedded: EmbeddedImages,
    ) -> CoreResult<OriginalView>;
    /// Whether the message's remote images load without asking, because
    /// the user chose so for its sender: pass the answer to
    /// [`original_message`](Self::original_message). `None` if there is
    /// nobody to choose for: mail from the account's own address, which
    /// only the user (or somebody posing as them) sends. `NotFound` if the
    /// message is missing.
    async fn sender_images(&self, message: MessageId) -> CoreResult<Option<SenderImages>>;
    /// Remembers whether remote images load in all mail this account
    /// receives from the sender of `message`. The sender's address is not
    /// proven: whoever forges it learns when the mail is read, so call it
    /// only when the user asks. `Validation` for mail from the account's
    /// own address; `NotFound` if the message is missing.
    async fn remember_sender_images(
        &self,
        message: MessageId,
        images: RemoteImages,
    ) -> CoreResult<()>;
    /// Every sender whose remote images load without asking, by address:
    /// the list in Settings.
    async fn image_senders(&self) -> CoreResult<Vec<ImageSender>>;
    /// Asks again before loading this sender's remote images; does nothing
    /// if it was not remembered. `NotFound` if its account is gone.
    async fn forget_image_sender(&self, sender: ImageSender) -> CoreResult<()>;
    /// Every blocked sender, by address: the list in Settings.
    async fn blocked_senders(&self) -> CoreResult<Vec<EmailAddress>>;
    /// Blocks `address`, and every other the same person has (ADR 0036), on
    /// every account (ADR 0034): their mail goes straight to
    /// the archive, without notices, and so do its conversations. Nothing
    /// changes on the server, and the sender learns nothing. A thread stays
    /// where it is while the user or somebody else writes in it. `Validation`
    /// for an address of the user's own.
    async fn block_sender(&self, address: EmailAddress) -> CoreResult<()>;
    /// Takes it back: the conversations return from the archive. Does nothing
    /// if the address is not blocked.
    async fn unblock_sender(&self, address: EmailAddress) -> CoreResult<()>;
    /// Notes that `address` may write under the name of somebody the user
    /// knows ([`ChatListItem::namesake`], ADR 0039): no warning of it any
    /// more, on any account.
    async fn confirm_sender(&self, address: EmailAddress) -> CoreResult<()>;
    /// The texts the user keeps to insert into messages, by name.
    async fn templates(&self) -> CoreResult<Vec<Template>>;
    /// Adds `template`, or changes the one with its id. `Validation` if its
    /// name or its text is blank or too long.
    async fn save_template(&self, template: Template) -> CoreResult<()>;
    /// Deletes the template; does nothing if there is none.
    async fn delete_template(&self, id: TemplateId) -> CoreResult<()>;
    /// Makes the person with `other` the one with `address` (ADR 0036): on
    /// every account their mail is in one chat, which has the name of
    /// `address`. New mail from either goes there. Nothing changes on the
    /// server. If only one of them is blocked, both are unblocked.
    /// `Validation` for an address of the user's own.
    async fn join_addresses(&self, address: EmailAddress, other: EmailAddress) -> CoreResult<()>;
    /// Takes it back for `address`: its mail goes to a chat of its own. Does
    /// nothing if it is not joined.
    async fn separate_address(&self, address: EmailAddress) -> CoreResult<()>;
    /// The pictures inside the message that its HTML shows, fetched from
    /// the user's own mail server: the sender learns nothing. Call it when
    /// an original has
    /// [`embedded_images_missing`](crate::model::CleanHtml::embedded_images_missing),
    /// and clean the original again with the result. Empty for a message
    /// too large to be fetched whole (its pictures are listed as
    /// attachments). Nothing is stored. Errors as for
    /// [`download_attachment`](Self::download_attachment), and `Protocol`
    /// if the server's copy cannot be read as a message.
    async fn embedded_images(&self, message: MessageId) -> CoreResult<EmbeddedImages>;
    /// How the newsletter in `conversation` lets its reader leave (ADR
    /// 0020), as the headers of its newest mail say, fetched from the
    /// user's own mail server: its sender learns nothing. Nothing is
    /// stored. `NotFound` if that mail is no longer on the server;
    /// `Network`, `Auth` or `Validation` (the account is not running) as
    /// for [`download_attachment`](Self::download_attachment).
    async fn unsubscribe_offer(&self, conversation: ConversationId)
    -> CoreResult<UnsubscribeOffer>;
    /// Asks the sender to stop the newsletter: one request to the host in
    /// [`UnsubscribeWay::OneClick`](crate::views::UnsubscribeWay::OneClick).
    /// Call it only after the user saw that host and agreed: the sender
    /// learns that the address is read. It is not repeated. `Network` if
    /// the host did not answer (it may have got the request); `Protocol`
    /// if it refused; `Validation` for an offer without one-click.
    async fn unsubscribe(&self, offer: UnsubscribeOffer) -> CoreResult<()>;
    /// Moves the messages to the provider's Trash and deletes them here.
    /// Call it only after the user confirmed (spec §2.3). `Validation`,
    /// changing nothing, if one is being sent or may have been (`Sending`,
    /// `Uncertain`), is not on the server yet (cancel its send instead),
    /// the messages belong to two accounts, or the account has no Trash
    /// folder. If the server fails part-way, the messages it moved are
    /// deleted here and the error is returned. Their conversations stay.
    async fn delete_on_provider(&self, messages: Vec<MessageId>) -> CoreResult<()>;
    /// Deletes a whole conversation: moves its messages to the provider's
    /// Trash, then deletes them, the conversation and its draft here, and
    /// its contact if no other direct chat has that person. Call it only
    /// after the user confirmed (spec §2.3).
    ///
    /// Only what Pulse has stored is moved: mail it has not synced yet
    /// stays on the server and brings the conversation back, and so does
    /// later mail. Mail that arrives meanwhile keeps the conversation and
    /// its draft ([`ConversationDeletion::KeptNewMail`]). A copy whose
    /// place on the server is unknown (just sent, or its folder was
    /// numbered anew) is looked up by Message-ID in the synced folders. A
    /// message not found there (or without a Message-ID to look for) is
    /// deleted only here: for good, unless sync finds it again.
    ///
    /// `Validation`, changing nothing, if a message has an outbox job (it
    /// is not sent, or not filed in Sent yet), the account has no Trash
    /// folder, or it is not running. `Network` if the server cannot be
    /// reached. If the server fails part-way, the messages it moved are
    /// deleted here, except those of a last batch it did not answer for;
    /// the conversation stays with the rest, and the error is returned:
    /// call it again to finish. `NotFound` if missing.
    async fn delete_conversation_on_provider(
        &self,
        conversation: ConversationId,
    ) -> CoreResult<ConversationDeletion>;

    /// Changes to show: a new stream that gets every event from now on.
    fn subscribe(&self) -> EventStream;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_debug_new_account_hides_address_hosts_and_password() {
        let account = NewAccount {
            address: "anna@pulse.example".into(),
            display_name: Some("Anna Secret".into()),
            provider: ProviderKind::Generic,
            imap: Some(Endpoint {
                host: "imap.pulse.example".into(),
                port: 993,
                security: crate::model::Security::Tls,
            }),
            smtp: None,
            login: Some("anna-login".into()),
            history_days: Some(30),
            sign_in: SignIn::Password(Secret::from("hunter2".to_owned())),
        };
        let shown = format!("{account:?}");
        for hidden in ["anna", "pulse.example", "Secret", "hunter2"] {
            assert!(!shown.contains(hidden), "{hidden} in {shown}");
        }
        assert!(shown.contains("password"), "{shown}");
    }
}
