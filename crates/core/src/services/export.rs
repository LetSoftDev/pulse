//! Export and import of the user's data (ADR 0013, U26–U28): the store's
//! rows and the draft files become an [`Archive`], which the
//! [`ArchiveCodec`] seals; an import opens one and restores it in one
//! store transaction.

use std::collections::HashMap;
use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::{
    Account, Archive, ArchivedAccount, ArchivedContact, ArchivedConversation, ArchivedDraft,
    ArchivedFile, DraftAttachment, PendingChoice, SecretRef,
};
use crate::ports::{
    ArchiveCodec, ArchiveRows, BlobStore, Clock, DraftRow, ExportFileError, MAX_EXPORT_FILE_BYTES,
    RestoreRows, RestoredDraft, Store, WorkerControl,
};
use crate::services::KeyService;
use crate::services::accounts::other_addresses;
use crate::views::{ExportFile, ImportReport};
use crate::{AccountId, CoreError, CoreResult, EmailAddress, Secret, Timestamp};

/// What the JSON of an export adds to its draft files (settings,
/// accounts, contacts, texts), for the estimate made before any file is
/// read. The codec checks the exact length before sealing.
const JSON_MARGIN_BYTES: u64 = 64 * 1024;

/// Writes the user's data into an export file and restores it from one.
pub struct ExportService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    archives: Arc<dyn ArchiveCodec>,
    keys: Arc<KeyService>,
    workers: Arc<dyn WorkerControl>,
    clock: Arc<dyn Clock>,
    events: EventBus,
    limit: u64,
}

impl ExportService {
    /// Creates the service.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        archives: Arc<dyn ArchiveCodec>,
        keys: Arc<KeyService>,
        workers: Arc<dyn WorkerControl>,
        clock: Arc<dyn Clock>,
        events: EventBus,
    ) -> Self {
        Self {
            store,
            blobs,
            archives,
            keys,
            workers,
            clock,
            events,
            limit: MAX_EXPORT_FILE_BYTES,
        }
    }

    /// The same service refusing exports over `limit` bytes, so the size
    /// check is tested without a 256 MiB draft.
    #[cfg(test)]
    fn with_limit(self, limit: u64) -> Self {
        Self { limit, ..self }
    }

    /// See [`Pulse::export`](crate::facade::Pulse::export).
    pub async fn export(&self, passphrase: Secret) -> CoreResult<ExportFile> {
        let rows = self.store.archive_rows().await?;
        self.check_size(&rows)?;
        let ids: Vec<_> = rows.accounts.iter().map(|account| account.id).collect();
        let archive = self.archive(rows).await?;
        let mut key_missing = false;
        for (id, account) in ids.into_iter().zip(&archive.accounts) {
            key_missing |=
                account.encryption_key.is_none() && self.store.own_key(id).await?.is_some();
        }
        Ok(ExportFile {
            bytes: self.archives.seal(archive, passphrase).await?,
            key_missing,
        })
    }

    /// See [`Pulse::import`](crate::facade::Pulse::import).
    pub async fn import(&self, file: Vec<u8>, passphrase: Secret) -> CoreResult<ImportReport> {
        // Before the slow key derivation; `restore` checks it again.
        if !self.store.accounts().await?.is_empty()
            || !self.store.accounts_being_deleted().await?.is_empty()
        {
            return Err(CoreError::Validation(
                "an export can only be imported while Pulse has no account".into(),
            ));
        }
        let mut archive = self.archives.open(file, passphrase).await?;
        // Whether Pulse may read the contacts is a matter of this Mac
        // (ADR 0037).
        archive.settings.show_contacts = self.store.settings().await?.show_contacts;
        archive.settings.validate()?;
        let now = self.clock.now();
        let Restored {
            mut rows,
            files,
            keys,
        } = restore_rows(archive, now)?;
        rows.check()?;
        let mut restored = self.put_keys(&mut rows, keys).await;
        if restored.is_ok() {
            restored = self.put_files(&mut rows.drafts, files).await;
        }
        if restored.is_ok() {
            restored = self.store.restore(&rows, now).await;
        }
        if let Err(error) = restored {
            // Files of a restore that did not happen; one that cannot be
            // deleted is an orphan the next start collects.
            for attachment in rows.drafts.iter().flat_map(|draft| &draft.attachments) {
                let _ = self.blobs.delete(attachment.blob).await;
            }
            for key in &rows.keys {
                let _ = self.keys.forget(key.account_id).await;
            }
            return Err(error);
        }
        let report = ImportReport {
            accounts: count(rows.accounts.len()),
            conversations: count(rows.choices.len()),
            // The store skipped the empty ones.
            drafts: count(rows.drafts.iter().filter(|draft| !draft.is_empty()).count()),
        };
        self.events.publish(CoreEvent::SettingsChanged);
        for account in &rows.accounts {
            // No secret is stored: the worker shows *needs sign-in*. One
            // that does not start now (Pulse shutting down) starts with
            // the next start.
            let _ = self.workers.start_account(account.id).await;
            self.events.publish(CoreEvent::AccountStateChanged {
                account: account.id,
            });
            self.events.publish(CoreEvent::ConversationsChanged {
                account: account.id,
            });
        }
        Ok(report)
    }

    /// Refuses an export whose draft files alone (as base64) would pass
    /// the limit, before any of them is read.
    fn check_size(&self, rows: &ArchiveRows) -> CoreResult<()> {
        let files = rows
            .drafts
            .iter()
            .flat_map(|row| &row.draft.attachments)
            .fold(0u64, |total, file| total.saturating_add(file.size));
        let estimate = files
            .div_ceil(3)
            .saturating_mul(4)
            .saturating_add(JSON_MARGIN_BYTES);
        if estimate > self.limit {
            return Err(ExportFileError::TooLarge.into());
        }
        Ok(())
    }

    /// The archive of `rows`, with the draft files read.
    async fn archive(&self, rows: ArchiveRows) -> CoreResult<Archive> {
        let addresses: HashMap<AccountId, EmailAddress> = rows
            .accounts
            .iter()
            .map(|account| (account.id, account.address.clone()))
            .collect();
        let address_of = |id: AccountId| {
            addresses
                .get(&id)
                .cloned()
                .ok_or_else(|| CoreError::Storage("a stored draft or choice has no account".into()))
        };
        let mut drafts = Vec::with_capacity(rows.drafts.len());
        for row in rows.drafts {
            let account = address_of(row.draft.account_id)?;
            drafts.push(self.archived_draft(row, account).await?);
        }
        let conversations = rows
            .choices
            .into_iter()
            .map(|choice| {
                Ok(ArchivedConversation {
                    account: address_of(choice.account_id)?,
                    key: choice.key,
                    category: choice.category,
                    pinned: choice.pinned,
                    muted: choice.muted,
                    reminder: choice.reminder,
                    lock: choice.lock,
                })
            })
            .collect::<CoreResult<_>>()?;
        let mut accounts = Vec::with_capacity(rows.accounts.len());
        for account in rows.accounts {
            let encryption_key = self.keys.secret(account.id).await?;
            accounts.push(ArchivedAccount {
                encryption_key,
                ..archived_account(account)
            });
        }
        Ok(Archive {
            settings: rows.settings,
            accounts,
            contacts: rows
                .contacts
                .into_iter()
                .map(|contact| ArchivedContact {
                    address: contact.address,
                    name: contact.name,
                })
                .collect(),
            conversations,
            drafts,
            blocked: rows.blocked,
            confirmed: rows.confirmed,
            templates: rows.templates,
            joined: rows.joined,
        })
    }

    async fn archived_draft(
        &self,
        row: DraftRow,
        account: EmailAddress,
    ) -> CoreResult<ArchivedDraft> {
        let mut files = Vec::with_capacity(row.draft.attachments.len());
        for attachment in row.draft.attachments {
            files.push(ArchivedFile {
                content: self.blobs.get(attachment.blob).await?,
                file_name: attachment.file_name,
                mime_type: attachment.mime_type,
            });
        }
        Ok(ArchivedDraft {
            account,
            key: row.key,
            title: row.title,
            body_text: row.draft.body_text,
            bcc: row.draft.bcc,
            files,
        })
    }

    /// Puts each key into the keychain and lists its public half in `rows`.
    /// On an error, those done so far are listed for the caller to undo.
    async fn put_keys(
        &self,
        rows: &mut RestoreRows,
        keys: Vec<(AccountId, Secret)>,
    ) -> CoreResult<()> {
        for (account, secret) in keys {
            let key = self.keys.restore(account, secret).await?;
            rows.keys.push(key);
        }
        Ok(())
    }

    /// Stores each draft's files and lists them on the draft. On an
    /// error, the files stored so far are listed for the caller to
    /// delete.
    async fn put_files(
        &self,
        drafts: &mut [RestoredDraft],
        files: Vec<Vec<ArchivedFile>>,
    ) -> CoreResult<()> {
        for (draft, files) in drafts.iter_mut().zip(files) {
            for file in files {
                let blob = self.blobs.put(&file.content).await?;
                draft.attachments.push(DraftAttachment {
                    file_name: file.file_name,
                    mime_type: file.mime_type,
                    size: file.content.len() as u64,
                    blob,
                });
            }
        }
        Ok(())
    }
}

/// The exported form of `account`: everything but its id, secrets and
/// creation time.
fn archived_account(account: Account) -> ArchivedAccount {
    ArchivedAccount {
        sign_in: crate::model::SignInKind::of(&account.auth),
        address: account.address,
        display_name: account.display_name,
        provider: account.provider,
        imap: account.imap,
        smtp: account.smtp,
        login: account.login,
        aliases: account.aliases,
        signature: account.signature,
        history_days: account.history_days,
        encryption_key: None,
    }
}

/// What an archive becomes.
struct Restored {
    /// For the store; its keys are listed once the keychain has them.
    rows: RestoreRows,
    /// The files of each of its drafts, for the blob store.
    files: Vec<Vec<ArchivedFile>>,
    /// The secret keys of its accounts, for the keychain.
    keys: Vec<(AccountId, Secret)>,
}

/// The rows restoring `archive`, with new account ids and no secrets
/// (added `now`), a known provider's own servers, and apart from them what
/// goes elsewhere.
fn restore_rows(archive: Archive, now: Timestamp) -> CoreResult<Restored> {
    let mut keys = Vec::new();
    let accounts: Vec<Account> = archive
        .accounts
        .into_iter()
        .map(|account| {
            let id = AccountId::new();
            keys.extend(account.encryption_key.map(|key| (id, key)));
            // A known provider's servers are Pulse's own, never the
            // file's: a crafted export could otherwise send the password
            // or token the user enters next to another host.
            let (imap, smtp) = match account.provider.preset() {
                Some(preset) => (preset.imap, preset.smtp),
                None => (account.imap, account.smtp),
            };
            Account {
                id,
                auth: account.sign_in.with_secret(SecretRef::for_account(id)),
                aliases: other_addresses(&account.address, account.aliases),
                address: account.address,
                display_name: account.display_name,
                provider: account.provider,
                imap,
                smtp,
                history_days: account.history_days,
                created_at: now,
                login: account.login,
                signature: account.signature,
            }
        })
        .collect();
    let id_of = |address: &EmailAddress| {
        accounts
            .iter()
            .find(|account| &account.address == address)
            .map(|account| account.id)
            .ok_or(ExportFileError::Damaged)
    };
    let choices = archive
        .conversations
        .into_iter()
        .map(|choice| {
            Ok(PendingChoice {
                account_id: id_of(&choice.account)?,
                key: choice.key,
                category: choice.category,
                pinned: choice.pinned,
                muted: choice.muted,
                reminder: choice.reminder,
                lock: choice.lock,
            })
        })
        .collect::<Result<_, ExportFileError>>()?;
    let mut drafts = Vec::with_capacity(archive.drafts.len());
    let mut files = Vec::with_capacity(archive.drafts.len());
    for draft in archive.drafts {
        drafts.push(RestoredDraft {
            account_id: id_of(&draft.account)?,
            key: draft.key,
            title: draft.title,
            body_text: draft.body_text,
            bcc: draft.bcc,
            attachments: Vec::new(),
        });
        files.push(draft.files);
    }
    let rows = RestoreRows {
        settings: archive.settings,
        accounts,
        contacts: archive.contacts,
        choices,
        drafts,
        keys: Vec::new(),
        blocked: archive.blocked,
        confirmed: archive.confirmed,
        // Pulse itself exports only valid ones.
        templates: (archive.templates.into_iter())
            .filter_map(|template| template.checked().ok())
            .collect(),
        joined: archive.joined,
    };
    Ok(Restored { rows, files, keys })
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "export_import_tests.rs"]
mod import_tests;
