//! [`PulseCore`]: the [`Pulse`] facade over the core's services.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;

use crate::events::{CoreEvent, EventBus, EventStream};
use crate::facade::{AccountChange, NewAccount, Pulse};
use crate::model::{
    AppLock, Attachment, AutoLock, BookAccess, Category, ConversationDeletion, Draft,
    DraftAttachment, EmbeddedImages, Encryption, FoundServers, ImageSender, Invitation,
    KeyDecision, Lock, OwnerAnswer, PeopleBook, PhotoPreview, ProviderKind, RemoteImages, Settings,
    Template, UnreadableMessage,
};
use crate::ports::{
    ArchiveCodec, BlobStore, Clock, MailSessions, MailTransport, MimeCodec, Notifier, SearchHit,
    SearchIndex, SearchQuery, ServerFinder, Store, Unsubscriber, WorkerControl,
};
use crate::rules::LockState;
use crate::services::{
    AccountPorts, AccountService, AddressBookService, AppLockService, AttachmentService,
    BlockService, ConversationService, CredentialService, DecryptService, DeleteService,
    DraftService, ExportService, JoinService, KeyService, MailReader, MailWriter, NoticeService,
    OriginalService, ReminderService, SendRequest, SendService, UnsubscribeService, contacts,
    find_servers, people, templates,
};
use crate::views::{
    AccountView, Addressing, ChatListItem, ChatListQuery, Correspondence, ExportFile, FileItem,
    FileQuery, ImportReport, LoadedKey, MessageView, OriginalView, PersonKeys, PersonView,
    SenderImages, UnfinishedSends, UnsubscribeOffer,
};
use crate::{
    AccountId, AttachmentId, ConversationId, CoreError, CoreResult, EmailAddress, Mailbox,
    MessageId, OutboxJobId, Secret, TemplateId, Timestamp,
};

/// Everything [`PulseCore`] is built from: the runtime fills it once.
pub struct CorePorts {
    /// Every store port.
    pub store: Arc<dyn Store>,
    /// Attachment and outbox files.
    pub blobs: Arc<dyn BlobStore>,
    /// Full-text search.
    pub search: Arc<dyn SearchIndex>,
    /// For the sign-in check of a new account.
    pub transport: Arc<dyn MailTransport>,
    /// Finds the servers of a new account.
    pub finder: Arc<dyn ServerFinder>,
    /// Asks a newsletter's sender to stop it.
    pub unsubscriber: Arc<dyn Unsubscriber>,
    /// Builds outgoing MIME.
    pub codec: Arc<dyn MimeCodec>,
    /// Seals and opens export files.
    pub archive: Arc<dyn ArchiveCodec>,
    /// Shared with the sync workers: one refresh lock per account.
    pub credentials: Arc<CredentialService>,
    /// The keys of encrypted mail.
    pub keys: Arc<KeyService>,
    /// Reads fetched mail, encrypted or not; shared with the sync workers.
    pub reader: Arc<MailReader>,
    /// Writes outgoing mail, encrypted or not.
    pub writer: Arc<MailWriter>,
    /// The workers (the runtime's `Supervisor`).
    pub workers: Arc<dyn WorkerControl>,
    /// IMAP work outside the sync loop (the runtime's `Supervisor` too).
    pub sessions: Arc<dyn MailSessions>,
    /// "Now".
    pub clock: Arc<dyn Clock>,
    /// Where changes are announced; shared with the workers.
    pub events: EventBus,
    /// The desktop notices; shared with the workers.
    pub notifier: Arc<dyn Notifier>,
    /// The names of the user's address book; shared with the workers.
    pub address_book: Arc<AddressBookService>,
    /// Whether Pulse is locked; shared with the workers.
    pub app_lock: Arc<AppLockService>,
}

/// The [`Pulse`] facade over the core's services.
///
/// It holds no state of its own: each call goes to one service or port.
pub struct PulseCore {
    store: Arc<dyn Store>,
    search: Arc<dyn SearchIndex>,
    finder: Arc<dyn ServerFinder>,
    workers: Arc<dyn WorkerControl>,
    events: EventBus,
    accounts: AccountService,
    attachments: AttachmentService,
    address_book: Arc<AddressBookService>,
    app_lock: Arc<AppLockService>,
    keys: Arc<KeyService>,
    decrypts: DecryptService,
    originals: OriginalService,
    deletes: DeleteService,
    blocks: BlockService,
    joins: JoinService,
    conversations: ConversationService,
    notices: NoticeService,
    reminders: ReminderService,
    drafts: DraftService,
    exports: ExportService,
    send: SendService,
    unsubscribes: UnsubscribeService,
}

impl PulseCore {
    /// Finishes the account removals a quit or crash interrupted. The
    /// runtime runs it in the background at start; not on the facade, as
    /// the UI never needs it.
    ///
    /// # Errors
    ///
    /// The first error of a removal; the others are still tried, and the
    /// next start tries again.
    pub async fn resume_account_deletions(&self) -> CoreResult<()> {
        self.accounts.resume_deletions().await
    }

    fn account_changed(&self, account: AccountId) {
        self.events
            .publish(CoreEvent::AccountStateChanged { account });
    }

    /// The facade over `ports`.
    #[must_use]
    pub fn new(ports: CorePorts) -> Self {
        let CorePorts {
            store,
            blobs,
            search,
            transport,
            finder,
            unsubscriber,
            codec,
            archive,
            credentials,
            keys,
            reader,
            writer,
            workers,
            sessions,
            clock,
            events,
            notifier,
            address_book,
            app_lock,
        } = ports;
        Self {
            exports: ExportService::new(
                store.clone(),
                blobs.clone(),
                archive,
                keys.clone(),
                workers.clone(),
                clock.clone(),
                events.clone(),
            ),
            attachments: AttachmentService::new(
                store.clone(),
                blobs.clone(),
                codec.clone(),
                sessions.clone(),
                reader.clone(),
                clock.clone(),
                events.clone(),
            ),
            originals: OriginalService::new(
                store.clone(),
                blobs.clone(),
                sessions.clone(),
                codec.clone(),
                reader.clone(),
            ),
            decrypts: DecryptService::new(
                store.clone(),
                blobs.clone(),
                sessions.clone(),
                reader,
                events.clone(),
            ),
            unsubscribes: UnsubscribeService::new(
                store.clone(),
                sessions.clone(),
                codec.clone(),
                unsubscriber,
            ),
            deletes: DeleteService::new(store.clone(), blobs.clone(), sessions, events.clone()),
            blocks: BlockService::new(store.clone(), events.clone()),
            joins: JoinService::new(store.clone(), events.clone(), notifier.clone()),
            conversations: ConversationService::new(
                store.clone(),
                clock.clone(),
                events.clone(),
                address_book.clone(),
            ),
            notices: NoticeService::new(
                store.clone(),
                notifier.clone(),
                address_book.clone(),
                app_lock.clone(),
            ),
            reminders: ReminderService::new(store.clone(), clock.clone(), events.clone()),
            drafts: DraftService::new(store.clone(), blobs.clone(), codec.clone()),
            send: SendService::new(
                store.clone(),
                blobs.clone(),
                writer,
                workers.clone(),
                clock.clone(),
                events.clone(),
            ),
            accounts: AccountService::new(AccountPorts {
                store: store.clone(),
                blobs,
                transport,
                credentials,
                keys: keys.clone(),
                workers: workers.clone(),
                clock,
                events: events.clone(),
                notifier,
            }),
            address_book,
            app_lock,
            keys,
            store,
            search,
            finder,
            workers,
            events,
        }
    }
}

#[async_trait]
impl Pulse for PulseCore {
    async fn find_servers(&self, address: &str) -> CoreResult<Option<FoundServers>> {
        find_servers(self.finder.as_ref(), address).await
    }

    async fn add_account(&self, account: NewAccount) -> CoreResult<AccountId> {
        self.accounts.add(account).await
    }

    fn cancel_add_account(&self) {
        self.accounts.cancel_add();
    }

    fn signs_in_in_browser(&self, provider: ProviderKind) -> bool {
        self.accounts.signs_in_in_browser(provider)
    }

    async fn remove_account(&self, account: AccountId) -> CoreResult<()> {
        self.accounts.remove(account).await
    }

    async fn enable_encryption(&self, account: AccountId) -> CoreResult<()> {
        self.keys.enable(account).await?;
        self.account_changed(account);
        Ok(())
    }

    async fn replace_key(&self, account: AccountId) -> CoreResult<()> {
        self.keys.replace(account).await?;
        self.account_changed(account);
        Ok(())
    }

    async fn public_key_file(&self, account: AccountId) -> CoreResult<Vec<u8>> {
        self.keys.public_file(account).await
    }

    async fn person_keys(&self, address: EmailAddress) -> CoreResult<Vec<PersonKeys>> {
        self.keys.of_person(&address).await
    }

    async fn decide_key(
        &self,
        account: AccountId,
        address: EmailAddress,
        decision: KeyDecision,
    ) -> CoreResult<()> {
        self.keys.decide(account, &address, &decision).await?;
        self.account_changed(account);
        Ok(())
    }

    async fn load_key(
        &self,
        account: AccountId,
        address: EmailAddress,
        file: Vec<u8>,
    ) -> CoreResult<LoadedKey> {
        let loaded = self.keys.load(account, &address, file).await;
        // Even a file that brings no key may have revoked one.
        self.account_changed(account);
        loaded
    }

    async fn decrypt_message(&self, message: MessageId) -> CoreResult<Option<Encryption>> {
        self.decrypts.decrypt(message).await
    }

    async fn update_account(&self, change: AccountChange) -> CoreResult<()> {
        self.accounts.update(change).await
    }

    async fn set_password(&self, account: AccountId, password: Secret) -> CoreResult<()> {
        self.accounts.set_password(account, password).await
    }

    async fn start_oauth(&self, account: AccountId) -> CoreResult<()> {
        self.accounts.sign_in_again(account).await
    }

    fn sync_now(&self, account: Option<AccountId>) {
        self.workers.sync_now(account);
    }

    async fn accounts(&self) -> CoreResult<Vec<AccountView>> {
        self.accounts.views().await
    }

    async fn unreadable_messages(&self, account: AccountId) -> CoreResult<Vec<UnreadableMessage>> {
        self.store.unreadable_messages(account).await
    }

    async fn unfinished_sends(&self, account: AccountId) -> CoreResult<UnfinishedSends> {
        self.send.unfinished(account).await
    }

    async fn start_chat(
        &self,
        account: AccountId,
        address: String,
        name: Option<String>,
    ) -> CoreResult<ConversationId> {
        self.conversations.start_chat(account, &address, name).await
    }

    async fn chat_list(&self, query: ChatListQuery) -> CoreResult<Vec<ChatListItem>> {
        self.conversations.chat_list(&query).await
    }

    async fn unread_in_chats(&self) -> CoreResult<u32> {
        self.store.unread_in_chats().await
    }

    async fn chat(&self, conversation: ConversationId) -> CoreResult<ChatListItem> {
        self.conversations.chat(conversation).await
    }

    async fn chats(&self, conversations: Vec<ConversationId>) -> CoreResult<Vec<ChatListItem>> {
        self.conversations.chats(&conversations).await
    }

    async fn conversation_page(
        &self,
        conversation: ConversationId,
        before: Option<MessageId>,
        limit: u32,
    ) -> CoreResult<Vec<MessageView>> {
        self.conversations
            .messages_page(conversation, before, limit)
            .await
    }

    async fn mark_read(&self, conversation: ConversationId) -> CoreResult<()> {
        let marked = self.conversations.mark_read(conversation).await?;
        if !marked.is_empty() {
            // The store queued \Seen; the account's next pass pushes it.
            let account = self.store.conversation(conversation).await?.account_id;
            self.workers.sync_now(Some(account));
        }
        Ok(())
    }

    async fn mark_unread(&self, conversation: ConversationId) -> CoreResult<()> {
        if self
            .conversations
            .mark_unread(conversation)
            .await?
            .is_some()
        {
            let account = self.store.conversation(conversation).await?.account_id;
            self.workers.sync_now(Some(account));
        }
        Ok(())
    }

    async fn set_starred(&self, message: MessageId, starred: bool) -> CoreResult<()> {
        if self.conversations.set_starred(message, starred).await? {
            let account = self.store.message(message).await?.account_id;
            self.workers.sync_now(Some(account));
        }
        Ok(())
    }

    async fn archive(&self, conversation: ConversationId) -> CoreResult<()> {
        self.conversations.archive(conversation).await
    }

    async fn unarchive(&self, conversation: ConversationId) -> CoreResult<()> {
        self.conversations.unarchive(conversation).await
    }

    async fn remind(&self, conversation: ConversationId, at: Timestamp) -> CoreResult<()> {
        self.reminders.remind(conversation, at).await
    }

    async fn set_pinned(&self, conversation: ConversationId, pinned: bool) -> CoreResult<()> {
        self.conversations.set_pinned(conversation, pinned).await
    }

    async fn set_muted(&self, conversation: ConversationId, muted: bool) -> CoreResult<()> {
        self.conversations.set_muted(conversation, muted).await
    }

    async fn classify(
        &self,
        conversation: ConversationId,
        category: Option<Category>,
    ) -> CoreResult<()> {
        self.conversations.classify(conversation, category).await
    }

    async fn contacts(&self, query: String) -> CoreResult<Vec<Mailbox>> {
        let book = self.address_book.book();
        contacts(&*self.store, &book, &query, CONTACTS_LIMIT).await
    }

    fn address_book(&self) -> Arc<PeopleBook> {
        self.address_book.book()
    }

    async fn read_address_book(&self) -> CoreResult<BookAccess> {
        self.address_book.read().await
    }

    async fn people(&self, query: String) -> CoreResult<Vec<PersonView>> {
        people(&*self.store, &self.address_book.book(), &query).await
    }

    async fn correspondence(&self, address: EmailAddress) -> CoreResult<Correspondence> {
        self.store.correspondence(&address, SHARED_FILES).await
    }

    async fn files(&self, query: FileQuery) -> CoreResult<Vec<FileItem>> {
        self.store.files(&query).await
    }

    async fn search(&self, query: SearchQuery) -> CoreResult<Vec<SearchHit>> {
        self.search.search(&query).await
    }

    async fn search_senders(&self, query: SearchQuery) -> CoreResult<Vec<Mailbox>> {
        self.search.senders(&query, SEARCH_SENDERS).await
    }

    async fn draft(&self, conversation: ConversationId) -> CoreResult<Option<Draft>> {
        self.drafts.draft(conversation).await
    }

    async fn attach_file(
        &self,
        file_name: String,
        mime_type: String,
        content: Vec<u8>,
    ) -> CoreResult<DraftAttachment> {
        self.drafts.attach(file_name, mime_type, &content).await
    }

    async fn save_draft(&self, draft: Draft) -> CoreResult<()> {
        self.drafts.save(&draft).await
    }

    async fn discard_draft(&self, conversation: ConversationId) -> CoreResult<()> {
        self.drafts.discard(conversation).await
    }

    async fn send_message(&self, request: SendRequest) -> CoreResult<OutboxJobId> {
        // A forward carries the original's files, downloaded first.
        let files = match request.forward_of {
            Some(original) => self.attachments.contents_of(original).await?,
            None => Vec::new(),
        };
        self.send.forward(request, files).await
    }

    async fn reply(&self, conversation: ConversationId, text: String) -> CoreResult<()> {
        let sent = if self.app_lock.current().locked {
            Err(CoreError::Validation("Pulse is locked".into()))
        } else {
            self.send.reply(conversation, text).await
        };
        if let Err(error) = sent {
            // The caller is told anyway.
            let _ = self.notices.reply_failed(conversation).await;
            return Err(error);
        }
        // It is on its way: an error now would have the text kept, and sent
        // once more.
        let _ = self.mark_read(conversation).await;
        Ok(())
    }

    async fn recipients(&self, request: SendRequest) -> CoreResult<Addressing> {
        self.send.recipients(&request).await
    }

    async fn lock_to(
        &self,
        account: AccountId,
        from: EmailAddress,
        address: String,
    ) -> CoreResult<Option<LockState>> {
        self.send.lock_to(account, &from, &address).await
    }

    async fn set_lock(&self, conversation: ConversationId, lock: Lock) -> CoreResult<()> {
        self.send.set_lock(conversation, lock).await
    }

    async fn react(&self, message: MessageId, emoji: String) -> CoreResult<OutboxJobId> {
        self.send.react(message, &emoji).await
    }

    async fn used_emoji(&self) -> CoreResult<Vec<String>> {
        self.send.used_emoji().await
    }

    async fn resend_outbox(&self, job: OutboxJobId) -> CoreResult<()> {
        self.send.retry(job).await
    }

    async fn confirm_outbox(&self, job: OutboxJobId) -> CoreResult<()> {
        self.send.confirm(job).await
    }

    async fn cancel_outbox(&self, job: OutboxJobId) -> CoreResult<()> {
        self.send.cancel(job).await
    }

    async fn settings(&self) -> CoreResult<Settings> {
        self.store.settings().await
    }

    async fn update_settings(&self, settings: Settings) -> CoreResult<()> {
        settings.validate()?;
        self.store.save_settings(&settings).await?;
        self.events.publish(CoreEvent::SettingsChanged);
        // A lower limit applies at once, not at the next download.
        self.attachments.fit_cache().await
    }

    fn app_lock(&self) -> AppLock {
        self.app_lock.current()
    }

    async fn set_auto_lock(&self, auto: AutoLock, reason: String) -> CoreResult<OwnerAnswer> {
        self.app_lock.set_auto(auto, &reason).await
    }

    async fn lock_app(&self) -> CoreResult<()> {
        self.app_lock.lock().await
    }

    async fn unlock_app(&self, reason: String) -> CoreResult<OwnerAnswer> {
        self.app_lock.unlock(&reason).await
    }

    async fn app_used(&self) -> CoreResult<()> {
        self.app_lock.used().await
    }

    async fn lock_if_unused(&self) -> CoreResult<()> {
        self.app_lock.lock_if_unused().await
    }

    async fn export(&self, passphrase: Secret) -> CoreResult<ExportFile> {
        self.exports.export(passphrase).await
    }

    async fn import(&self, file: Vec<u8>, passphrase: Secret) -> CoreResult<ImportReport> {
        let report = self.exports.import(file, passphrase).await?;
        // The file may join addresses. As in `join_addresses`.
        let _ = self.address_book.follow_joins().await;
        Ok(report)
    }

    async fn download_attachment(&self, attachment: AttachmentId) -> CoreResult<Attachment> {
        self.attachments.download(attachment).await
    }

    async fn attachment_content(&self, attachment: AttachmentId) -> CoreResult<Vec<u8>> {
        self.attachments.content(attachment).await
    }

    async fn photo_previews(
        &self,
        message: MessageId,
    ) -> CoreResult<HashMap<AttachmentId, PhotoPreview>> {
        self.attachments.photo_previews(message).await
    }

    async fn invitations(
        &self,
        message: MessageId,
    ) -> CoreResult<HashMap<AttachmentId, Invitation>> {
        self.attachments.invitations(message).await
    }

    async fn draft_photo_preview(&self, file: DraftAttachment) -> CoreResult<Option<PhotoPreview>> {
        self.drafts.photo_preview(&file).await
    }

    async fn message_source(&self, message: MessageId) -> CoreResult<Vec<u8>> {
        self.originals.source(message).await
    }

    async fn original_message(
        &self,
        message: MessageId,
        remote: RemoteImages,
        embedded: EmbeddedImages,
    ) -> CoreResult<OriginalView> {
        self.originals.view(message, remote, embedded).await
    }

    async fn sender_images(&self, message: MessageId) -> CoreResult<Option<SenderImages>> {
        self.originals.sender_images(message).await
    }

    async fn remember_sender_images(
        &self,
        message: MessageId,
        images: RemoteImages,
    ) -> CoreResult<()> {
        self.originals.remember_sender_images(message, images).await
    }

    async fn image_senders(&self) -> CoreResult<Vec<ImageSender>> {
        self.originals.image_senders().await
    }

    async fn forget_image_sender(&self, sender: ImageSender) -> CoreResult<()> {
        self.originals.forget_image_sender(&sender).await
    }

    async fn blocked_senders(&self) -> CoreResult<Vec<EmailAddress>> {
        self.blocks.blocked().await
    }

    async fn block_sender(&self, address: EmailAddress) -> CoreResult<()> {
        self.blocks.block(&address).await
    }

    async fn unblock_sender(&self, address: EmailAddress) -> CoreResult<()> {
        self.blocks.unblock(&address).await
    }

    async fn confirm_sender(&self, address: EmailAddress) -> CoreResult<()> {
        self.conversations.confirm_sender(&address).await
    }

    async fn templates(&self) -> CoreResult<Vec<Template>> {
        templates::templates(&*self.store).await
    }

    async fn save_template(&self, template: Template) -> CoreResult<()> {
        templates::save_template(&*self.store, template).await
    }

    async fn delete_template(&self, id: TemplateId) -> CoreResult<()> {
        self.store.delete_template(id).await
    }

    async fn join_addresses(&self, address: EmailAddress, other: EmailAddress) -> CoreResult<()> {
        self.joins.join(&address, &other).await?;
        // It is done; if this fails, the next read of the book follows it.
        let _ = self.address_book.follow_joins().await;
        Ok(())
    }

    async fn separate_address(&self, address: EmailAddress) -> CoreResult<()> {
        self.joins.separate(&address).await?;
        // It is done; if this fails, the next read of the book follows it.
        let _ = self.address_book.follow_joins().await;
        Ok(())
    }

    async fn embedded_images(&self, message: MessageId) -> CoreResult<EmbeddedImages> {
        self.originals.embedded_images(message).await
    }

    async fn unsubscribe_offer(
        &self,
        conversation: ConversationId,
    ) -> CoreResult<UnsubscribeOffer> {
        self.unsubscribes.offer(conversation).await
    }

    async fn unsubscribe(&self, offer: UnsubscribeOffer) -> CoreResult<()> {
        self.unsubscribes.unsubscribe(&offer).await
    }

    async fn delete_on_provider(&self, messages: Vec<MessageId>) -> CoreResult<()> {
        self.deletes.delete_on_provider(&messages).await
    }

    async fn delete_conversation_on_provider(
        &self,
        conversation: ConversationId,
    ) -> CoreResult<ConversationDeletion> {
        self.deletes.delete_conversation(conversation).await
    }

    fn subscribe(&self) -> EventStream {
        self.events.subscribe()
    }
}

/// The most contacts one query returns (the composer's suggestions).
const CONTACTS_LIMIT: u32 = 50;

/// The files a person's card lists.
const SHARED_FILES: u32 = 10;

/// The senders a search offers to choose from.
const SEARCH_SENDERS: u32 = 20;

#[cfg(test)]
#[path = "pulse_core_forward_tests.rs"]
mod forward_tests;
#[cfg(test)]
#[path = "pulse_core_tests.rs"]
mod tests;
