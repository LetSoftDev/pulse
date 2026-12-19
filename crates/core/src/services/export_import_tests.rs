//! Tests of what an import trusts in an export file: crafted archives
//! sealed with the shared `FakeArchiveCodec`, imported into an empty
//! core.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::facade::Pulse;
use crate::model::{ArchivedDraft, Endpoint, ProviderKind, Settings};
use crate::ports::AccountRepo;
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
