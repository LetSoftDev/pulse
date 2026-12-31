//! Tests of [`ExportService`](super::ExportService): two cores over the
//! fakes, sharing one `FakeArchiveCodec`, export from one and import
//! into the other.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::events::CoreEvent;
use crate::facade::Pulse;
use crate::model::{
    Archive, ArchivedDraft, AuthMethod, Category, ConversationKey, Draft, Lock, SecretRef,
    Settings, Template, Theme,
};
use crate::ports::{
    AccountRepo, ArchiveRepo, ConversationRepo, DraftRepo, ExportFileError, JoinedAddressRepo,
    KeyRepo, SettingsRepo,
};
use crate::testing::fixtures::{account, addr};
use crate::testing::server_fixture::PASSWORD;
use crate::testing::{FakeCore, WorkerCall};
use crate::{ConversationId, CoreError, TemplateId, Timestamp};

const PASSPHRASE: &str = "correct horse";

fn secret(text: &str) -> Secret {
    Secret::from(text.to_owned())
}

fn refused(error: ExportFileError) -> CoreError {
    CoreError::from(error)
}

/// A core with changed settings, a chat with Anna holding a draft with
/// a file, and Bob's conversation put in Newsletters by hand.
async fn source() -> (FakeCore, ConversationId) {
    let fake = FakeCore::new().await;
    let settings = Settings {
        theme: Theme::Dark,
        ..Settings::default()
    };
    fake.core.update_settings(settings).await.unwrap();
    let anna = fake
        .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
        .await;
    let bob = fake
        .seed_incoming("m2@pulse.example", "bob@pulse.example", "News", 2_000)
        .await;
    fake.core
        .classify(bob, Some(Category::Newsletter))
        .await
        .unwrap();
    let file = fake
        .core
        .attach_file(
            "plan.pdf".into(),
            "application/pdf".into(),
            b"%PDF plan".to_vec(),
        )
        .await
        .unwrap();
    let draft = Draft {
        conversation_id: anna,
        account_id: fake.world.account.id,
        body_text: "The plan".into(),
        reply_to: None,
        bcc: Vec::new(),
        attachments: vec![file],
        updated_at: Timestamp::from_millis(3_000),
        from: None,
        to: None,
        unsigned: false,
    };
    fake.core.save_draft(draft).await.unwrap();
    let spam = addr("win@casino.example");
    fake.core.block_sender(spam).await.unwrap();
    let thanks = Template {
        id: TemplateId::new(),
        name: "Thanks".into(),
        text: "Thank you!".into(),
    };
    fake.core.save_template(thanks).await.unwrap();
    (fake, anna)
}

/// `source`'s export imported into an empty core sharing its codec.
async fn imported(source: &FakeCore) -> (FakeCore, ImportReport) {
    let file = source.core.export(secret(PASSPHRASE)).await.unwrap().bytes;
    let target = FakeCore::empty_with_archives(source.archives.clone());
    let mut events = target.core.subscribe();
    let report = target.core.import(file, secret(PASSPHRASE)).await.unwrap();
    assert_eq!(events.try_recv(), Some(CoreEvent::SettingsChanged));
    (target, report)
}

#[tokio::test]
async fn export_then_import_into_an_empty_core_restores_everything() {
    let (source, _) = source().await;
    let (target, report) = imported(&source).await;

    assert_eq!(
        report,
        ImportReport {
            accounts: 1,
            conversations: 1,
            drafts: 1,
        }
    );
    let store = &target.world.store;
    let before = source.world.store.archive_rows().await.unwrap();
    let after = store.archive_rows().await.unwrap();
    assert_eq!(after.settings.theme, Theme::Dark);
    assert_eq!(after.settings, before.settings);
    let (old, new) = (&before.accounts[0], &after.accounts[0]);
    assert_ne!(new.id, old.id, "imported accounts get new ids");
    assert_eq!(new.address, old.address);
    assert_eq!(new.imap, old.imap);
    assert_eq!(new.login, old.login);
    assert_eq!(new.created_at, target.world.clock.now());
    assert_eq!(after.contacts.len(), 2);
    for (restored, original) in after.contacts.iter().zip(&before.contacts) {
        assert_eq!(restored.address, original.address);
        assert_eq!(restored.name, original.name);
    }
    assert_eq!(after.choices.len(), 1);
    assert_eq!(after.choices[0].key, before.choices[0].key);
    assert_eq!(after.choices[0].category, Some(Category::Newsletter));
    assert_eq!(after.drafts.len(), 1);
    assert_eq!(after.drafts[0].key, before.drafts[0].key);
    assert_eq!(after.drafts[0].draft.body_text, "The plan");
    assert_eq!(after.drafts[0].draft.reply_to, None);
    assert_eq!(after.templates.len(), 1);
    assert_eq!(after.templates, before.templates);
    assert_eq!(after.blocked.len(), 1);
    assert_eq!(after.blocked, before.blocked);
}

#[tokio::test]
async fn an_import_with_accounts_present_is_refused() {
    let (source, _) = source().await;
    let file = source.core.export(secret(PASSPHRASE)).await.unwrap().bytes;

    let error = source
        .core
        .import(file, secret(PASSPHRASE))
        .await
        .unwrap_err();

    assert!(matches!(error, CoreError::Validation(_)), "{error:?}");
    assert_eq!(source.world.store.accounts().await.unwrap().len(), 1);
}

#[tokio::test]
async fn imported_accounts_have_no_secret_and_need_sign_in() {
    let (source, _) = source().await;
    let file = source.core.export(secret(PASSPHRASE)).await.unwrap().bytes;
    let target = FakeCore::empty_with_archives(source.archives.clone());
    let mut events = target.core.subscribe();

    target.core.import(file, secret(PASSPHRASE)).await.unwrap();

    let account = target.world.store.accounts().await.unwrap().remove(0);
    assert_eq!(
        account.auth,
        AuthMethod::Password(SecretRef::for_account(account.id))
    );
    assert!(target.world.secrets.is_empty(), "no secret is stored");
    assert_eq!(target.workers.calls(), [WorkerCall::Start(account.id)]);
    let mut seen = Vec::new();
    while let Some(event) = events.try_recv() {
        seen.push(event);
    }
    assert!(seen.contains(&CoreEvent::AccountStateChanged {
        account: account.id
    }));
    assert!(seen.contains(&CoreEvent::ConversationsChanged {
        account: account.id
    }));
}

#[tokio::test]
async fn draft_files_come_back() {
    let (source, _) = source().await;
    let (target, _) = imported(&source).await;

    let rows = target.world.store.archive_rows().await.unwrap();
    let draft = target
        .world
        .store
        .draft(rows.drafts[0].draft.conversation_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(draft.attachments.len(), 1);
    let file = &draft.attachments[0];
    assert_eq!(file.file_name, "plan.pdf");
    assert_eq!(file.mime_type, "application/pdf");
    assert_eq!(file.size, 9);
    assert_eq!(
        target.world.blobs.get(file.blob).await.unwrap(),
        b"%PDF plan"
    );
    let conversation = target
        .world
        .store
        .conversation(draft.conversation_id)
        .await
        .unwrap();
    assert_eq!(conversation.account_id, draft.account_id);
}

#[tokio::test]
async fn the_export_holds_no_secret() {
    let (source, _) = source().await;
    source.core.export(secret(PASSPHRASE)).await.unwrap();

    let archive = source.archives.sealed().remove(0);
    assert!(!format!("{archive:?}").contains(PASSWORD));
    let account = &archive.accounts[0];
    let texts = [
        Some(account.address.as_str()),
        account.display_name.as_deref(),
        account.login.as_deref(),
        Some(account.imap.host.as_str()),
        Some(account.smtp.host.as_str()),
    ];
    for text in texts.into_iter().flatten() {
        assert!(!text.contains(PASSWORD), "{text}");
    }
}

/// The one secret an export holds: without it the encrypted mail could not
/// be read by the new Pulse.
#[tokio::test]
async fn the_key_of_encrypted_mail_comes_along() {
    let (source, _) = source().await;
    let id = source.world.account.id;
    source.core.enable_encryption(id).await.unwrap();
    let own = source.world.store.own_key(id).await.unwrap().unwrap();

    let (target, _) = imported(&source).await;

    let account = target.world.store.accounts().await.unwrap().remove(0);
    let restored = target.world.store.own_key(account.id).await.unwrap();
    assert_eq!(restored.unwrap().public, own.public);
    let secret = target.world.keys.secret(account.id).await.unwrap();
    assert_eq!(secret, source.world.keys.secret(id).await.unwrap());
}

/// The new Pulse must not write in the clear where the old one did not.
#[tokio::test]
async fn a_closed_lock_comes_along() {
    let (source, anna) = source().await;
    source.core.set_lock(anna, Lock::Closed).await.unwrap();

    let (target, _) = imported(&source).await;

    let chats = target.world.store.direct_conversations().await.unwrap();
    let anna = chats.iter().find(|chat| {
        let peer = chat.key.peer();
        peer.is_some_and(|peer| peer.as_str() == "anna@pulse.example")
    });
    assert_eq!(anna.unwrap().lock, Some(Lock::Closed));
}

/// An export that leaves the key out without a word would be a trap.
#[tokio::test]
async fn an_export_without_access_to_the_key_fails() {
    let (source, _) = source().await;
    let id = source.world.account.id;
    source.core.enable_encryption(id).await.unwrap();
    source.world.secrets.set_denied(true);

    let refused = source.core.export(secret(PASSPHRASE)).await;

    assert!(matches!(refused, Err(CoreError::Storage(_))), "{refused:?}");
}

/// Nothing can bring the key back, so the export goes on, and says so.
#[tokio::test]
async fn an_export_says_that_the_key_is_lost() {
    let (source, _) = source().await;
    let id = source.world.account.id;
    source.core.enable_encryption(id).await.unwrap();
    let whole = source.core.export(secret(PASSPHRASE)).await.unwrap();
    assert!(!whole.key_missing);
    source.world.keys.forget(id).await.unwrap();

    let without = source.core.export(secret(PASSPHRASE)).await.unwrap();

    assert!(without.key_missing);
}

#[tokio::test]
async fn export_of_an_empty_pulse_works() {
    let empty = FakeCore::empty();
    let file = empty.core.export(secret(PASSPHRASE)).await.unwrap().bytes;
    let target = FakeCore::empty_with_archives(empty.archives.clone());

    let report = target.core.import(file, secret(PASSPHRASE)).await.unwrap();

    assert_eq!(report, ImportReport::default());
    assert!(target.world.store.accounts().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_wrong_passphrase_is_validation() {
    let (source, _) = source().await;
    let file = source.core.export(secret(PASSPHRASE)).await.unwrap().bytes;
    let target = FakeCore::empty_with_archives(source.archives.clone());

    let error = target
        .core
        .import(file, secret("battery staple"))
        .await
        .unwrap_err();

    assert_eq!(error, refused(ExportFileError::WrongPassphrase));
    assert!(target.world.store.accounts().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_short_passphrase_is_refused() {
    let (source, _) = source().await;
    let error = source.core.export(secret("1234567")).await.unwrap_err();
    assert_eq!(error, refused(ExportFileError::ShortPassphrase));
}

#[tokio::test]
async fn an_export_with_bad_settings_is_not_imported() {
    let target = FakeCore::empty();
    let archive = Archive {
        settings: Settings {
            attachment_cache_bytes: 1,
            ..Settings::default()
        },
        accounts: Vec::new(),
        contacts: Vec::new(),
        conversations: Vec::new(),
        drafts: Vec::new(),
        blocked: Vec::new(),
        confirmed: Vec::new(),
        templates: Vec::new(),
        joined: Vec::new(),
    };
    let file = target
        .archives
        .seal(archive, secret(PASSPHRASE))
        .await
        .unwrap();

    let error = target
        .core
        .import(file, secret(PASSPHRASE))
        .await
        .unwrap_err();

    assert!(matches!(error, CoreError::Validation(_)), "{error:?}");
    assert_eq!(
        target.world.store.settings().await.unwrap(),
        Settings::default()
    );
}

#[tokio::test]
async fn an_export_over_the_import_limit_is_refused() {
    let (source, anna) = source().await;
    let world = &source.world;
    let service = |limit: u64| {
        ExportService::new(
            world.store.clone(),
            world.blobs.clone(),
            source.archives.clone(),
            world.keys.clone(),
            source.workers.clone(),
            world.clock.clone(),
            world.events.clone(),
        )
        .with_limit(limit)
    };
    const LIMIT: u64 = 100 * 1024;
    service(LIMIT).export(secret(PASSPHRASE)).await.unwrap();

    let file = source
        .core
        .attach_file(
            "big.bin".into(),
            "application/octet-stream".into(),
            vec![7; 60 * 1024],
        )
        .await
        .unwrap();
    let mut draft = world.store.draft(anna).await.unwrap().unwrap();
    draft.attachments.push(file);
    source.core.save_draft(draft).await.unwrap();

    let error = service(LIMIT).export(secret(PASSPHRASE)).await.unwrap_err();
    assert_eq!(error, refused(ExportFileError::TooLarge));
    assert_eq!(source.archives.sealed().len(), 1, "nothing was sealed");
}

#[tokio::test]
async fn a_refused_import_stores_no_file() {
    let target = FakeCore::empty();
    let owner = archived_account(account());
    let draft = ArchivedDraft {
        account: owner.address.clone(),
        key: ConversationKey::Direct {
            peer: addr("anna@pulse.example"),
        },
        title: None,
        body_text: "The plan".into(),
        bcc: Vec::new(),
        files: vec![ArchivedFile {
            file_name: "plan.pdf".into(),
            mime_type: "application/pdf".into(),
            content: b"%PDF".to_vec(),
        }],
    };
    let archive = Archive {
        settings: Settings::default(),
        // Two accounts with one address: `RestoreRows::check` refuses.
        accounts: vec![owner.clone(), owner],
        contacts: Vec::new(),
        conversations: Vec::new(),
        drafts: vec![draft],
        blocked: Vec::new(),
        confirmed: Vec::new(),
        templates: Vec::new(),
        joined: Vec::new(),
    };
    let file = target
        .archives
        .seal(archive, secret(PASSPHRASE))
        .await
        .unwrap();

    let error = target
        .core
        .import(file, secret(PASSPHRASE))
        .await
        .unwrap_err();

    assert!(matches!(error, CoreError::Validation(_)), "{error:?}");
    assert_eq!(target.world.blobs.count(), 0);
    assert!(target.world.store.accounts().await.unwrap().is_empty());
}

/// The permission to read the contacts belongs to this Mac, not to the file.
#[tokio::test]
async fn an_import_leaves_the_address_book_as_it_is_here() {
    let (source, _) = source().await;
    source.show_contacts().await;
    let (target, _) = imported(&source).await;
    assert!(!target.core.settings().await.unwrap().show_contacts);

    let (home, work) = (addr("mum@home.example"), addr("mum@work.example"));
    let (source, _) = self::source().await;
    source
        .world
        .store
        .join_addresses(&work, &home)
        .await
        .unwrap();
    let file = source.core.export(secret(PASSPHRASE)).await.unwrap().bytes;
    let target = FakeCore::empty_with_archives(source.archives.clone());
    target.address_book.add("Mum", &[home.as_str()]);
    target.show_contacts().await;
    target.core.import(file, secret(PASSPHRASE)).await.unwrap();
    assert!(target.core.settings().await.unwrap().show_contacts);
    let book = target.core.address_book();
    assert_eq!(book.name(&work), Some("Mum"), "joined by the file");
}
