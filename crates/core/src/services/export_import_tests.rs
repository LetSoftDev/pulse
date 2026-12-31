//! Tests of what an import trusts in an export file: crafted archives
//! sealed with the shared `FakeArchiveCodec`, imported into an empty
//! core.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::TemplateId;
use crate::facade::Pulse;
use crate::model::{ArchivedDraft, ConversationKey, Endpoint, ProviderKind, Settings, Template};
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
        blocked: Vec::new(),
        confirmed: Vec::new(),
        templates: Vec::new(),
        joined: Vec::new(),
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

/// The list of other addresses never has the main one or a repeat, whatever
/// the file says.
#[tokio::test]
async fn other_addresses_are_tidied() {
    let mut owner = archived_account(account());
    let work = addr("me@work.example");
    owner.aliases = vec![work.clone(), owner.address.clone(), work.clone()];
    let (target, _) = import(vec![owner], Vec::new()).await;
    let accounts = target.world.store.accounts().await.unwrap();
    assert_eq!(accounts[0].aliases, [work]);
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
        blocked: Vec::new(),
        confirmed: Vec::new(),
        templates: Vec::new(),
        joined: Vec::new(),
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

/// The blocked senders come along; a crafted file cannot block the user's
/// own address, which would hide "Notes to self".
#[tokio::test]
async fn blocked_senders_come_along_except_the_users_own() {
    let target = FakeCore::empty();
    let owner = archived_account(account());
    let archive = Archive {
        settings: Settings::default(),
        blocked: vec![owner.address.clone(), addr("win@casino.example")],
        confirmed: Vec::new(),
        templates: Vec::new(),
        joined: Vec::new(),
        accounts: vec![owner],
        contacts: Vec::new(),
        conversations: Vec::new(),
        drafts: Vec::new(),
    };
    let passphrase = || Secret::from(PASSPHRASE.to_owned());
    let file = target.archives.seal(archive, passphrase()).await.unwrap();
    target.core.import(file, passphrase()).await.unwrap();
    let blocked = target.core.blocked_senders().await.unwrap();
    assert_eq!(blocked, [addr("win@casino.example")]);
}

/// A template that could not be saved here is left out; the rest come.
#[tokio::test]
async fn only_valid_templates_come_along() {
    let target = FakeCore::empty();
    let template = |name: &str, text: &str| Template {
        id: TemplateId::new(),
        name: name.into(),
        text: text.into(),
    };
    let archive = Archive {
        settings: Settings::default(),
        accounts: vec![archived_account(account())],
        contacts: Vec::new(),
        conversations: Vec::new(),
        drafts: Vec::new(),
        blocked: Vec::new(),
        confirmed: Vec::new(),
        templates: vec![
            template(" ", "Thank you!"),
            template("Thanks", "Thank you!"),
        ],
        joined: Vec::new(),
    };
    let passphrase = || Secret::from(PASSPHRASE.to_owned());
    let file = target.archives.seal(archive, passphrase()).await.unwrap();
    target.core.import(file, passphrase()).await.unwrap();
    let templates = target.core.templates().await.unwrap();
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].name, "Thanks");
}
