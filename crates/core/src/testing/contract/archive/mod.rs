//! [`ArchiveRepo`](crate::ports::ArchiveRepo) contract (ADR 0013,
//! decision U26): the rows an export reads, the restore of an import, and
//! pending choices taking effect when a conversation is created. Every
//! `pub` function is one case; the list lives in `archive_contract_tests!`.

use crate::model::{
    Account, ArchivedContact, Category, ConversationKey, DraftAttachment, JoinedAddress,
    LanguageSetting, PendingChoice, Settings, Template, Theme,
};
use crate::ports::{RestoreRows, RestoredDraft, Store};
use crate::testing::fixtures::{account, addr, mailbox};
use crate::views::ChatListQuery;
use crate::{AccountId, BlobId, ConversationId, TemplateId, Timestamp};

mod pending;
mod restore;
mod rows;

pub use pending::*;
pub use restore::*;
pub use rows::*;

/// When the cases restore.
const RESTORED_AT: Timestamp = Timestamp::from_millis(50_000);

/// The template of the import.
const THANKS: TemplateId = TemplateId::from_uuid(uuid::Uuid::from_u128(1));

/// The direct conversation with Anna.
fn anna() -> ConversationKey {
    ConversationKey::Direct {
        peer: addr("anna@pulse.example"),
    }
}

/// A thread about the quarterly plan.
fn plan() -> ConversationKey {
    ConversationKey::Thread {
        root: "plan@pulse.example".into(),
    }
}

/// Settings that differ from the defaults.
fn changed_settings() -> Settings {
    Settings {
        theme: Theme::Dark,
        language: LanguageSetting::Russian,
        ..Settings::default()
    }
}

fn choice(account: AccountId, key: ConversationKey, category: Category) -> PendingChoice {
    PendingChoice {
        account_id: account,
        key,
        category: Some(category),
        pinned: false,
        muted: false,
        reminder: None,
        lock: None,
    }
}

fn restored_draft(account: AccountId, key: ConversationKey, text: &str) -> RestoredDraft {
    RestoredDraft {
        account_id: account,
        key,
        title: Some("Quarterly plan".into()),
        body_text: text.into(),
        bcc: vec![mailbox("dana@pulse.example", Some("Dana"))],
        attachments: vec![DraftAttachment {
            file_name: "plan.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 3,
            blob: BlobId::new(),
        }],
    }
}

/// An import of one account: two contacts, a choice for Anna's chat
/// (which does not exist yet) and a draft in the plan thread, whose
/// choice moves it to *Chats*.
fn import_of(account: &Account) -> RestoreRows {
    RestoreRows {
        settings: changed_settings(),
        accounts: vec![account.clone()],
        contacts: vec![
            ArchivedContact {
                address: addr("anna@pulse.example"),
                name: Some("Anna".into()),
            },
            ArchivedContact {
                address: addr("marek@pulse.example"),
                name: None,
            },
        ],
        choices: vec![
            choice(account.id, anna(), Category::Newsletter),
            choice(account.id, plan(), Category::Chat),
        ],
        drafts: vec![restored_draft(account.id, plan(), "Draft of the plan")],
        keys: Vec::new(),
        blocked: vec![addr("win@casino.example")],
        confirmed: vec![addr("anna@new.example")],
        templates: vec![Template {
            id: THANKS,
            name: "Thanks".into(),
            text: "Thank you!".into(),
        }],
        joined: vec![JoinedAddress {
            address: addr("anna@home.example"),
            main: addr("anna@pulse.example"),
        }],
    }
}

/// Restores [`import_of`] a fresh account into an empty store.
async fn restored(store: &dyn Store) -> Account {
    let account = account();
    store
        .restore(&import_of(&account), RESTORED_AT)
        .await
        .unwrap();
    account
}

/// Every conversation in every list (main and archive, all categories).
async fn every_conversation(store: &dyn Store) -> Vec<ConversationId> {
    let mut all = Vec::new();
    for category in [Category::Chat, Category::OtherMail, Category::Newsletter] {
        for query in [
            ChatListQuery::new(category),
            ChatListQuery::new(category).archived(),
        ] {
            let rows = store.chat_list(&query).await.unwrap();
            all.extend(rows.into_iter().map(|row| row.conversation_id));
        }
    }
    all
}

/// The categories chosen in `archive_rows`, in a stable order for comparing.
async fn choices(store: &dyn Store) -> Vec<(ConversationKey, Category)> {
    let mut choices: Vec<_> = store
        .archive_rows()
        .await
        .unwrap()
        .choices
        .into_iter()
        .filter_map(|choice| Some((choice.key, choice.category?)))
        .collect();
    choices.sort_by(|a, b| a.0.value().cmp(b.0.value()));
    choices
}
