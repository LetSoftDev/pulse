//! Tests of what an import trusts in an export file: crafted archives
//! sealed with the shared `FakeArchiveCodec`, imported into an empty
//! core.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::facade::Pulse;
use crate::model::{ArchivedDraft, ConversationKey, Endpoint, ProviderKind, Settings};
use crate::ports::{AccountRepo, ArchiveRepo};
use crate::testing::FakeCore;
use crate::testing::fixtures::{account, addr};

const PASSPHRASE: &str = "correct horse";

/// An archive of `accounts` and `drafts`, imported into an empty core.
async fn import(
    accounts: Vec<ArchivedAccount>,
    drafts: Vec<ArchivedDraft>,
) -> (FakeCore, ImportReport) {
    let target = FakeCore::empty();
    let archive = Archive {
        settings: Settings::default(),
        accounts,
        contacts: Vec::new(),
        conversations: Vec::new(),
        drafts,
    };
    let passphrase = || Secret::from(PASSPHRASE.to_owned());
    let file = target.archives.seal(archive, passphrase()).await.unwrap();
    let report = target.core.import(file, passphrase()).await.unwrap();
    (target, report)
}

fn evil(host: &str) -> Endpoint {
    Endpoint {
        host: host.into(),
        ..account().imap
    }
}

/// A crafted file cannot point a Gmail account (whose password or token
/// the user then enters) at another server; a custom account keeps the
/// servers the user gave it.
#[tokio::test]
async fn a_known_provider_gets_its_own_servers_back() {
    let mut gmail = archived_account(account());
    gmail.address = addr("anna@gmail.example");
    gmail.provider = ProviderKind::Gmail;
    gmail.imap = evil("imap.evil.example");
    gmail.smtp = evil("smtp.evil.example");
    let custom = archived_account(account());

    let (target, _) = import(vec![gmail, custom.clone()], Vec::new()).await;

    let accounts = target.world.store.accounts().await.unwrap();
    let restored = |provider| {
        accounts
            .iter()
            .find(|account| account.provider == provider)
            .unwrap()
    };
    let preset = ProviderKind::Gmail.preset().unwrap();
    assert_eq!(restored(ProviderKind::Gmail).imap, preset.imap);
    assert_eq!(restored(ProviderKind::Gmail).smtp, preset.smtp);
    assert_eq!(restored(ProviderKind::Generic).imap, custom.imap);
    assert_eq!(restored(ProviderKind::Generic).smtp, custom.smtp);
}

/// The store skips an empty draft, so the report does not count it.
#[tokio::test]
async fn empty_drafts_are_not_counted() {
    let owner = archived_account(account());
    let draft = |peer: &str, text: &str| ArchivedDraft {
        account: owner.address.clone(),
        key: ConversationKey::Direct { peer: addr(peer) },
        title: None,
        body_text: text.into(),
        bcc: Vec::new(),
        files: Vec::new(),
    };
    let drafts = vec![
        draft("anna@pulse.example", "The plan"),
        draft("bob@pulse.example", "  \n"),
    ];

    let (target, report) = import(vec![owner.clone()], drafts).await;

    assert_eq!(report.drafts, 1);
    assert_eq!(
        target
            .world
            .store
            .archive_rows()
            .await
            .unwrap()
            .drafts
            .len(),
        1
    );
}

/// An import that fails half way leaves no key behind in the keychain.
#[tokio::test]
async fn a_refused_import_takes_its_keys_back() {
    let target = FakeCore::empty();
    let mut first = archived_account(account());
    first.encryption_key = Some(Secret::from("secret of key 1 anna".to_owned()));
    let mut second = archived_account(account());
    second.address = addr("second@pulse.example");
    second.encryption_key = Some(Secret::from("not a key".to_owned()));
    let archive = Archive {
        settings: Settings::default(),
        accounts: vec![first, second],
        contacts: Vec::new(),
        conversations: Vec::new(),
        drafts: Vec::new(),
    };
    let passphrase = || Secret::from(PASSPHRASE.to_owned());
    let file = target.archives.seal(archive, passphrase()).await.unwrap();

    let refused = target.core.import(file, passphrase()).await;

    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
    assert!(target.world.secrets.is_empty());
    assert!(target.world.store.accounts().await.unwrap().is_empty());
}
