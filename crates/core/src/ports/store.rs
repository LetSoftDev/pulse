//! Persistence ports (spec §2.2). Implemented by `pulse-storage` (SQLCipher)
//! and by the in-memory store in `pulse_core::testing`; both pass the same
//! contract suite.

use async_trait::async_trait;

use crate::model::{
    Account, Attachment, AutoLock, Category, Contact, Conversation, ConversationKey, DeletionStep,
    DownloadedBlob, Draft, Folder, FolderCursor, ImageSender, IngestBatch, IngestOutcome, Lock,
    Message, MessageContent, MessageLocation, Reaction, Reminder, Settings, UnreadableMessage,
};
use crate::ports::{
    ArchiveRepo, BlockedSenderRepo, ConfirmedSenderRepo, JoinedAddressRepo, KeyRepo, MarkRepo,
    OutboxRepo, TemplateRepo,
};
use crate::views::{ChatListItem, ChatListQuery, Correspondence, FileItem, FileQuery};
use crate::{
    AccountId, AttachmentId, BlobId, ConversationId, CoreResult, EmailAddress, Mailbox, MessageId,
    Timestamp,
};

/// Accounts.
#[async_trait]
pub trait AccountRepo: Send + Sync {
    /// Stores a new account. `Validation` if its address is already connected.
    /// Its addresses are unblocked, as by
    /// [`BlockedSenderRepo::unblock_sender`](super::BlockedSenderRepo::unblock_sender),
    /// and separated, as by [`JoinedAddressRepo::separate_address`].
    async fn insert_account(&self, account: &Account) -> CoreResult<()>;
    /// The account; `NotFound` if missing.
    async fn account(&self, id: AccountId) -> CoreResult<Account>;
    /// All accounts, oldest first, except those being deleted.
    async fn accounts(&self) -> CoreResult<Vec<Account>>;
    /// Replaces the settings of the stored account `account.id`: display
    /// name, provider, servers, authentication, history window, login, other
    /// addresses and signature.
    /// If the history window grows, the account's folders backfill again
    /// ([`FolderCursor::reopen_backfill`]).
    /// The address and `created_at` identify the account and never change:
    /// `Validation` if `account.address` differs from the stored one.
    /// `NotFound` if missing.
    ///
    /// Its addresses are unblocked and separated, as in
    /// [`Self::insert_account`].
    ///
    /// If the other addresses change, every message from or to an address
    /// that came or went is filed again ([`refile`](crate::rules::refile)),
    /// in the same transaction (ADR 0031):
    /// - It moves to the conversation of its new key, which is made if there
    ///   is none, its outbox job with it. An encrypted message closes the
    ///   lock there as in [`MessageRepo::ingest`].
    /// - The conversations it left and came to are counted afresh
    ///   ([`Conversation::recount`](crate::model::Conversation::recount)).
    /// - One left without messages is deleted. Where its newest message
    ///   went takes over what the user set for it
    ///   ([`Conversation::absorb`](crate::model::Conversation::absorb)) and
    ///   its draft ([`Draft::merged_with`](crate::model::Draft::merged_with)).
    ///   So does "Notes to self" for an empty chat with an address that came.
    /// - A draft, or what was typed for a job, no longer answers a message
    ///   that is now in another conversation.
    async fn update_account(&self, account: &Account) -> CoreResult<()>;
    /// Starts deleting the account: from now on `accounts`, chat lists and
    /// search leave it out, and only `account` and the deletion methods
    /// see it. Returns how many messages it has. Calling it again (to
    /// resume) is fine. `Validation` while one of its outbox jobs is
    /// `Sending` (stop the account's workers first: the attempt's result
    /// must not be lost; nothing changes then); `NotFound` if missing.
    async fn begin_account_deletion(&self, id: AccountId) -> CoreResult<u32>;
    /// Deletes up to `limit` messages of an account being deleted, with
    /// everything that hangs off them, in one transaction. When none are
    /// left, the same call deletes the rest: conversations, drafts,
    /// folders, cursors, the account row, contacts no remaining
    /// conversation refers to, and with the last account the joined addresses and the
    /// confirmed senders. Returns the blobs of the deleted rows
    /// (downloaded attachments, outbox MIME, and with the last step draft
    /// files): the caller deletes them from the
    /// [`BlobStore`](crate::ports::BlobStore) after this call, so a crash
    /// in between leaves orphan files (collected at start), never rows
    /// pointing at deleted files. `Validation` if the deletion was not
    /// begun or `limit` is 0; `NotFound` if missing.
    async fn delete_account_batch(&self, id: AccountId, limit: u32) -> CoreResult<DeletionStep>;
    /// Accounts whose deletion was begun and not finished (Pulse quit or
    /// crashed in between), oldest first.
    async fn accounts_being_deleted(&self) -> CoreResult<Vec<AccountId>>;
}

/// Contacts (people with a direct conversation).
#[async_trait]
pub trait ContactRepo: Send + Sync {
    /// Contacts for which [`Contact::matches`] is true, ordered by
    /// [`Contact::sort_key`], at most `limit`. Matching is Unicode-aware
    /// (`Анна` matches `АННА`); SQL `lower()`/`LIKE` are ASCII-only, so
    /// adapters filter with [`Contact::matches`] in Rust.
    async fn contacts(&self, query: &str, limit: u32) -> CoreResult<Vec<Contact>>;
    /// The oldest message and the newest `files` files of the direct
    /// conversations with the person who has `address`, on every account not
    /// being deleted.
    /// Empty for an unknown address.
    async fn correspondence(
        &self,
        address: &EmailAddress,
        files: u32,
    ) -> CoreResult<Correspondence>;
}

/// Conversations and the chat list.
#[async_trait]
pub trait ConversationRepo: Send + Sync {
    /// The direct conversation with `peer`, or with the person it was joined
    /// to ([`JoinedAddressRepo`]), created (with its contact) if
    /// needed — "New chat" (P11). The title is refreshed from the peer's
    /// name. `NotFound` if the account is missing.
    async fn open_direct(
        &self,
        account: AccountId,
        peer: &Mailbox,
        now: Timestamp,
    ) -> CoreResult<Conversation>;
    /// The conversation; `NotFound` if missing.
    async fn conversation(&self, id: ConversationId) -> CoreResult<Conversation>;
    /// Every direct conversation, archived ones too, except those of
    /// accounts being deleted; in no particular order.
    async fn direct_conversations(&self) -> CoreResult<Vec<Conversation>>;
    /// Rows matching `query`, pinned ones first, then newest activity first:
    /// `last_message_at`, or `created_at` for empty conversations, or the
    /// time of its reminder if that is later. Rows with equal
    /// activity time are in unspecified order: callers and contract tests must
    /// not rely on tie order.
    async fn chat_list(&self, query: &ChatListQuery) -> CoreResult<Vec<ChatListItem>>;
    /// The row of one conversation, whichever list it is in. `NotFound` if it
    /// is missing, or its account is being deleted.
    async fn chat_row(&self, id: ConversationId) -> CoreResult<ChatListItem>;
    /// How many unread messages the chats have: conversations of category
    /// `Chat` that are neither archived nor muted, of accounts not being
    /// deleted. Messages from blocked senders and reactions do not count.
    async fn unread_in_chats(&self) -> CoreResult<u32>;
    /// Applies [`Conversation::set_archived`] (local only). `NotFound` if
    /// missing.
    async fn set_archived(&self, id: ConversationId, archived: bool) -> CoreResult<()>;
    /// Applies [`Conversation::set_pinned`]. `NotFound` if missing.
    async fn set_pinned(&self, id: ConversationId, pinned: bool) -> CoreResult<()>;
    /// Sets whether it is muted. `NotFound` if missing.
    async fn set_muted(&self, id: ConversationId, muted: bool) -> CoreResult<()>;
    /// Sets the lock of its mail. `NotFound` if missing. An encrypted
    /// message closes it too, as soon as it is stored, if the account has a
    /// key of its own and the user did not choose.
    async fn set_lock(&self, id: ConversationId, lock: Lock) -> CoreResult<()>;
    /// The lock of the conversation of `account` with `key`, or the one that
    /// waits for it ([`PendingChoice`](crate::model::PendingChoice)) if it does not exist.
    async fn lock_of(&self, account: AccountId, key: &ConversationKey) -> CoreResult<Option<Lock>>;
    /// Applies [`Conversation::set_reminder`]. `NotFound` if missing.
    async fn set_reminder(&self, id: ConversationId, reminder: Reminder) -> CoreResult<()>;
    /// Applies [`Conversation::bring_back`] to every archived conversation
    /// whose reminder is due at `now`, except those of accounts being
    /// deleted, and returns them, the longest due first.
    async fn bring_back_due(&self, now: Timestamp) -> CoreResult<Vec<Conversation>>;
    /// Applies [`Conversation::set_manual_category`]. `NotFound` if missing.
    async fn set_category(&self, id: ConversationId, category: Option<Category>) -> CoreResult<()>;
    /// Deletes the conversation if it has no messages, in one transaction:
    /// a closed lock stays for the next one with its key
    /// ([`PendingChoice::left_by`](crate::model::PendingChoice::left_by));
    /// with its draft, and with its contact if no other direct chat has
    /// that person. Returns the draft's attachment blobs for the caller to
    /// delete. `None`, changing nothing, while it has messages (one may
    /// arrive while the caller deletes the others). `NotFound` if missing.
    async fn delete_empty_conversation(
        &self,
        id: ConversationId,
    ) -> CoreResult<Option<Vec<BlobId>>>;
}

/// Messages.
#[async_trait]
pub trait MessageRepo: Send + Sync {
    /// Stores a batch **atomically** (all or nothing):
    ///
    /// 1. Unknown account → `NotFound`.
    /// 2. A message whose `(account, message_id_header)` is already stored —
    ///    earlier or earlier in this batch — is a duplicate: only its
    ///    location is added. Mail that only reuses the id is stored on its
    ///    own: [`apart_from`](crate::rules::apart_from) tells.
    /// 3. Otherwise: the peer's contact is upserted (direct conversations),
    ///    the conversation is found by key or created with
    ///    [`conversation_title`](crate::rules::conversation_title), its title
    ///    is refreshed from the peer, [`Conversation::record_message`] is
    ///    applied ([`Conversation::record_reaction`] for a reaction), and [`Message::from_filed`] is inserted. Mail from a
    ///    blocked sender: see [`BlockedSenderRepo`].
    /// 4. Locations already known are ignored. A stored message's
    ///    location also ends any unreadable record there: it was read.
    ///    new location of a duplicate brings its read state and star: see
    ///    [`MarkRepo`].
    /// 5. The unreadable messages are recorded, replacing a record at the
    ///    same location (a retry that failed again) unless the stored one
    ///    has more tries. The record keeps the earliest `found_at` and
    ///    stays `arrived` once it was.
    /// 6. The cursor, if any, is saved (insert or replace).
    async fn ingest(&self, batch: &IngestBatch) -> CoreResult<IngestOutcome>;
    /// Up to `limit` messages of `conversation` that come before message
    /// `before` in conversation order (date, then storage order), or the
    /// newest ones when `None`, returned **oldest first**. Pass the first
    /// (oldest) message of the previous page to get the next page. Unknown
    /// conversation or unknown `before` → empty. Messages sharing a date are
    /// never skipped. A reaction is left out while the message it is about is
    /// in the conversation ([`Self::reactions_to`]).
    async fn messages_page(
        &self,
        conversation: ConversationId,
        before: Option<MessageId>,
        limit: u32,
    ) -> CoreResult<Vec<Message>>;
    /// The reactions to the messages `ids`, in conversation order: those in
    /// the same conversation whose `in_reply_to` is the message's
    /// `message_id_header`. There is none to a reaction. They have their
    /// attachments and recipients like any message.
    async fn reactions_to(&self, ids: &[MessageId]) -> CoreResult<Vec<Message>>;
    /// The reactions the user put last, on anything, the newest first: up to
    /// `limit` different ones.
    async fn own_reactions(&self, limit: u32) -> CoreResult<Vec<Reaction>>;
    /// Whether the conversation holds a message of the user's, sent or not.
    /// A reaction is none.
    async fn has_outgoing(&self, conversation: ConversationId) -> CoreResult<bool>;
    /// The ids of all the conversation's messages, oldest first; empty for
    /// an unknown conversation.
    async fn message_ids(&self, conversation: ConversationId) -> CoreResult<Vec<MessageId>>;
    /// The message with attachments and recipients; `NotFound` if missing.
    async fn message(&self, id: MessageId) -> CoreResult<Message>;
    /// The messages with `ids` that exist, with attachments and
    /// recipients, in no particular order: one call for callers that
    /// would otherwise read them one by one.
    async fn messages(&self, ids: &[MessageId]) -> CoreResult<Vec<Message>>;
    /// Gives the message another content, now whole (`partial` is false), and
    /// other attachments: it was encrypted and has been decrypted. A thread
    /// whose title is the old subject takes the new one. An unread one that
    /// turns out to be a reaction no longer counts as unread. Returns the blobs of
    /// the old attachments for the caller to delete. `NotFound` if missing.
    async fn set_message_content(
        &self,
        id: MessageId,
        content: &MessageContent,
    ) -> CoreResult<Vec<BlobId>>;
    /// Where the message lives on the server, ordered by folder, then
    /// UIDVALIDITY, then UID; empty for local mail never seen on the server.
    /// Used to set flags such as `\Seen` there. `NotFound` if the message is
    /// missing.
    async fn message_locations(&self, id: MessageId) -> CoreResult<Vec<MessageLocation>>;
    /// The attachment; `NotFound` if missing.
    async fn attachment(&self, id: AttachmentId) -> CoreResult<Attachment>;
    /// Records the attachment's downloaded content (`Some`), used at
    /// `now`, or that it is gone (`None`). Returns the blob it replaces,
    /// which the caller deletes from the
    /// [`BlobStore`](crate::ports::BlobStore). `NotFound` if missing.
    async fn set_attachment_blob(
        &self,
        id: AttachmentId,
        blob: Option<DownloadedBlob>,
        now: Timestamp,
    ) -> CoreResult<Option<BlobId>>;
    /// Records that the downloaded attachment was used at `now` (the cache
    /// order). Nothing happens if it is not downloaded. `NotFound` if
    /// missing.
    async fn touch_attachment(&self, id: AttachmentId, now: Timestamp) -> CoreResult<()>;
    /// Deletes the messages with their recipients, attachments, locations,
    /// queued read marks and outbox jobs, in one transaction, and returns
    /// the blobs those referred to (downloaded attachments, outbox MIME)
    /// for the caller to delete. Their conversations get their message
    /// count, unread count and last activity recomputed and stay, even
    /// when empty; drafts that replied to them no longer do. Unknown ids
    /// are ignored. `Validation`, deleting nothing, if a message's job is
    /// `Sending` or `Uncertain`: the job is the only record that the mail
    /// may be out.
    async fn delete_messages(&self, ids: &[MessageId]) -> CoreResult<Vec<BlobId>>;
}

/// Which blobs rows refer to: the attachment cache (spec §6).
#[async_trait]
pub trait BlobRefRepo: Send + Sync {
    /// Forgets downloaded attachments, least recently used first (ties by
    /// id), until the rest take at most `max_bytes`, in one transaction.
    /// Returns their blobs for the caller to delete; they show *Download*
    /// again. The attachments in `keep` (downloads in flight, whose file
    /// the caller is about to open) are never evicted; they count first,
    /// as if used most recently. Outbox MIME and draft files are not
    /// attachments: they never count and are never evicted.
    async fn evict_attachments(
        &self,
        max_bytes: u64,
        keep: &[AttachmentId],
    ) -> CoreResult<Vec<BlobId>>;
    /// Every blob a row refers to: downloaded attachments, outbox MIME and
    /// draft files, of every account (also those being deleted). The
    /// orphan collection at start keeps exactly these.
    async fn blobs_in_use(&self) -> CoreResult<Vec<BlobId>>;
}

/// Sync progress.
#[async_trait]
pub trait SyncStateRepo: Send + Sync {
    /// The cursor of `folder`, if it was ever synced.
    async fn cursor(&self, account: AccountId, folder: &str) -> CoreResult<Option<FolderCursor>>;
    /// Forgets a folder after its UIDVALIDITY changed: deletes its cursor,
    /// message locations and unreadable records. Messages themselves stay.
    async fn reset_folder(&self, account: AccountId, folder: &str) -> CoreResult<()>;
    /// The messages stored from `folder` as `uidvalidity` numbers it, with
    /// their UIDs, lowest first.
    async fn located_in(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
    ) -> CoreResult<Vec<(u32, MessageId)>>;
    /// The message at `from` is now at `to`, or (`None`) no longer there;
    /// a mark waiting for the server goes along. Nothing happens if no
    /// message is known at `from`; if one is known at `to`, `from` is only
    /// dropped.
    async fn move_location(
        &self,
        account: AccountId,
        from: &MessageLocation,
        to: Option<&MessageLocation>,
    ) -> CoreResult<()>;
    /// Replaces the folder list of `account` with the one just discovered
    /// on the server. Cursors and locations are not touched: a folder that
    /// disappeared is reset by sync, which knows why. `Validation` if
    /// [`Folder::check_list`] rejects the list (the stored list is kept);
    /// `NotFound` if the account is missing.
    async fn save_folders(&self, account: AccountId, folders: &[Folder]) -> CoreResult<()>;
    /// The folders of `account` by name (byte order); empty if never saved.
    async fn folders(&self, account: AccountId) -> CoreResult<Vec<Folder>>;
    /// The messages of `account` that sync could not read, by folder, then
    /// UIDVALIDITY, then UID.
    async fn unreadable_messages(&self, account: AccountId) -> CoreResult<Vec<UnreadableMessage>>;
    /// The unreadable records of `folder` to fetch again at `now`
    /// ([`UnreadableMessage::is_due`]), lowest UID first.
    async fn unreadable_due(
        &self,
        account: AccountId,
        folder: &str,
        now: Timestamp,
    ) -> CoreResult<Vec<UnreadableMessage>>;
    /// The earliest `next_retry_at` of the unreadable records of `folder`
    /// (any UIDVALIDITY) that is later than `after`; `None` if there is
    /// none. The sync worker wakes up for it; records due at `after` were
    /// retried by the pass that ended, so they do not count.
    async fn next_unreadable_retry(
        &self,
        account: AccountId,
        folder: &str,
        after: Timestamp,
    ) -> CoreResult<Option<Timestamp>>;
    /// Drops the unreadable record at `location`: the message is gone from
    /// the server. Nothing happens if there is none.
    async fn forget_unreadable(
        &self,
        account: AccountId,
        location: &MessageLocation,
    ) -> CoreResult<()>;
}

/// The user's settings.
#[async_trait]
pub trait SettingsRepo: Send + Sync {
    /// The stored settings; [`Settings::default`] for everything never
    /// saved.
    async fn settings(&self) -> CoreResult<Settings>;
    /// Stores every value of `settings`. The caller validates them
    /// ([`Settings::validate`]).
    async fn save_settings(&self, settings: &Settings) -> CoreResult<()>;
    /// When Pulse locks; off if never saved. Not one of the [`Settings`]:
    /// only the owner of the computer may change it
    /// ([`AppLockService`](crate::services::AppLockService)), and an export
    /// file neither has nor changes it.
    async fn auto_lock(&self) -> CoreResult<AutoLock>;
    /// Stores when Pulse locks; the other settings stay.
    async fn save_auto_lock(&self, auto: AutoLock) -> CoreResult<()>;
}

/// Drafts, one per conversation (ADR 0009).
#[async_trait]
pub trait DraftRepo: Send + Sync {
    /// The conversation's draft, if it has one.
    async fn draft(&self, conversation: ConversationId) -> CoreResult<Option<Draft>>;
    /// Stores `draft` as its conversation's draft, replacing the one there;
    /// an [empty](Draft::is_empty) draft deletes it instead. Returns the
    /// blobs of attachments the old draft had and the new one does not,
    /// for the caller to delete. `NotFound` if the conversation is
    /// missing; `Validation` if it belongs to another account than
    /// `draft.account_id`, or `reply_to` is not a message of it.
    async fn save_draft(&self, draft: &Draft) -> CoreResult<Vec<BlobId>>;
    /// Deletes the conversation's draft, if any; returns its attachment
    /// blobs for the caller to delete.
    async fn delete_draft(&self, conversation: ConversationId) -> CoreResult<Vec<BlobId>>;
}

/// The files of every chat (the *Files* tab).
#[async_trait]
pub trait FileRepo: Send + Sync {
    /// The files `query` matches ([`FileQuery::matches`]), newest message
    /// first, a message's own in their order. Not those of accounts being
    /// deleted, nor of messages that have not been sent.
    async fn files(&self, query: &FileQuery) -> CoreResult<Vec<FileItem>>;
}

/// The senders whose remote images load without asking (*Show original*).
#[async_trait]
pub trait ImageSenderRepo: Send + Sync {
    /// Every remembered sender, by address; not those of an account being
    /// deleted.
    async fn image_senders(&self) -> CoreResult<Vec<ImageSender>>;
    /// Whether the user chose to load `sender`'s remote images. Sees every
    /// [`set_loads_images_from`](Self::set_loads_images_from) called before
    /// it, also one still being written: a choice just taken back must not
    /// load anything.
    async fn loads_images_from(&self, sender: &ImageSender) -> CoreResult<bool>;
    /// Remembers the choice, or forgets it (`load` is false). It goes with
    /// its account. `NotFound` if the account is not stored.
    async fn set_loads_images_from(&self, sender: &ImageSender, load: bool) -> CoreResult<()>;
}

/// Every persistence port as one trait object (`Arc<dyn Store>`). An
/// `Arc<dyn Store>` coerces to any single repo trait object (trait
/// upcasting), so one handle is enough.
pub trait Store:
    AccountRepo
    + ArchiveRepo
    + BlobRefRepo
    + BlockedSenderRepo
    + ConfirmedSenderRepo
    + ContactRepo
    + ConversationRepo
    + DraftRepo
    + FileRepo
    + ImageSenderRepo
    + JoinedAddressRepo
    + KeyRepo
    + MessageRepo
    + OutboxRepo
    + MarkRepo
    + SettingsRepo
    + SyncStateRepo
    + TemplateRepo
{
}

impl<T> Store for T where
    T: AccountRepo
        + ArchiveRepo
        + BlobRefRepo
        + BlockedSenderRepo
        + ConfirmedSenderRepo
        + ContactRepo
        + ConversationRepo
        + DraftRepo
        + FileRepo
        + ImageSenderRepo
        + JoinedAddressRepo
        + KeyRepo
        + MessageRepo
        + OutboxRepo
        + MarkRepo
        + SettingsRepo
        + SyncStateRepo
        + TemplateRepo
{
}
