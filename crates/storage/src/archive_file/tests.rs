#![allow(clippy::unwrap_used)]

use pulse_core::model::{
    Accent, Archive, ArchivedAccount, ArchivedContact, ArchivedConversation, ArchivedDraft,
    ArchivedFile, Category, ConversationKey, DarkTheme, Endpoint, JoinedAddress, LanguageSetting,
    LightTheme, Lock, NotificationContent, NotificationSettings, OwnMessages, ProviderKind,
    Reminder, Rgb, Security, Settings, SignInKind, SkinTone, Template, Theme,
};
use pulse_core::ports::{ArchiveCodec, ExportFileError};
use pulse_core::testing::fixtures::{addr, mailbox};
use pulse_core::{CoreError, Secret, Timestamp};
use pulse_crypto::{KdfParams, seal_with_passphrase};

use super::PassphraseArchiveCodec;

/// The cheapest accepted parameters keep the tests fast.
const FAST: KdfParams = KdfParams {
    memory_kib: KdfParams::MIN_MEMORY_KIB,
    iterations: KdfParams::MIN_ITERATIONS,
    parallelism: 1,
};
const PASSPHRASE: &str = "correct horse";

fn codec() -> PassphraseArchiveCodec {
    PassphraseArchiveCodec::new(FAST)
}

fn secret(text: &str) -> Secret {
    Secret::from(text.to_owned())
}

/// Every field set, none to its default, and a draft with a 1 MB file.
fn archive() -> Archive {
    let imap = Endpoint {
        host: "imap.corp.example".into(),
        port: 993,
        security: Security::Tls,
    };
    let smtp = Endpoint {
        host: "smtp.corp.example".into(),
        port: 587,
        security: Security::StartTls,
    };
    let file: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
    Archive {
        settings: Settings {
            notifications: NotificationSettings {
                content: NotificationContent::SenderOnly,
                chats: true,
                other_mail: false,
                newsletters: true,
            },
            attachment_cache_bytes: 5 * 1024 * 1024 * 1024,
            undo_send: false,
            theme: Theme::Dark,
            light_theme: LightTheme::Sky,
            dark_theme: DarkTheme::Midnight,
            accent: Accent::Own,
            own_accent: Rgb::new(0x24, 0x81, 0xCC),
            own_messages: OwnMessages::Plain(Rgb::new(0x3D, 0xF8, 0xF1)),
            language: LanguageSetting::Russian,
            open_at_login: false,
            show_contacts: false,
            skin_tone: SkinTone::Medium,
        },
        accounts: vec![ArchivedAccount {
            address: addr("anna@corp.example"),
            display_name: Some("Anna Petrova".into()),
            provider: ProviderKind::Generic,
            imap,
            smtp,
            login: Some("apetrova".into()),
            aliases: vec![addr("sales@corp.example")],
            signature: Some("Anna\nCorp Ltd".into()),
            sign_in: SignInKind::OAuth,
            history_days: Some(30),
            encryption_key: Some(Secret::new(b"\x00the key\xff".to_vec())),
        }],
        contacts: vec![
            ArchivedContact {
                address: addr("boris@pulse.example"),
                name: Some("Борис".into()),
            },
            ArchivedContact {
                address: addr("carol@pulse.example"),
                name: None,
            },
        ],
        conversations: vec![
            ArchivedConversation {
                account: addr("anna@corp.example"),
                key: ConversationKey::Thread {
                    root: "root@pulse.example".into(),
                },
                category: Some(Category::Newsletter),
                pinned: true,
                muted: true,
                reminder: Some(Reminder {
                    at: Timestamp::from_millis(7_000),
                    set_at: Timestamp::from_millis(2_000),
                    came_at: None,
                }),
                lock: Some(Lock::Closed),
            },
            ArchivedConversation {
                account: addr("anna@corp.example"),
                key: ConversationKey::Direct {
                    peer: addr("boris@pulse.example"),
                },
                category: None,
                pinned: true,
                muted: false,
                reminder: Some(Reminder {
                    at: Timestamp::from_millis(9_000),
                    set_at: Timestamp::from_millis(1_000),
                    came_at: Some(Timestamp::from_millis(9_500)),
                }),
                lock: Some(Lock::Open),
            },
        ],
        drafts: vec![ArchivedDraft {
            account: addr("anna@corp.example"),
            key: ConversationKey::Direct {
                peer: addr("boris@pulse.example"),
            },
            title: Some("Борис".into()),
            body_text: "the secret plan, \"quoted\"\nand a new line".into(),
            bcc: vec![mailbox("carol@pulse.example", Some("Carol"))],
            files: vec![ArchivedFile {
                file_name: "plan.bin".into(),
                mime_type: "application/octet-stream".into(),
                content: file,
            }],
        }],
        blocked: vec![addr("win@casino.example")],
        confirmed: vec![addr("anna@new.example")],
        templates: vec![Template {
            id: "00000000-0000-0000-0000-000000000001".parse().unwrap(),
            name: "Thanks".into(),
            text: "Thank you!\n".into(),
        }],
        joined: vec![JoinedAddress {
            address: addr("anna@home.example"),
            main: addr("anna@corp.example"),
        }],
    }
}

fn validation(error: ExportFileError) -> CoreError {
    CoreError::from(error)
}

#[tokio::test]
async fn an_archive_round_trips() {
    let sealed = codec().seal(archive(), secret(PASSPHRASE)).await.unwrap();
    let opened = codec().open(sealed, secret(PASSPHRASE)).await.unwrap();
    assert!(opened == archive(), "{opened:?}");
}

#[tokio::test]
async fn a_wrong_passphrase_fails() {
    let sealed = codec().seal(archive(), secret(PASSPHRASE)).await.unwrap();
    let error = codec()
        .open(sealed, secret("battery staple"))
        .await
        .unwrap_err();
    assert_eq!(error, validation(ExportFileError::WrongPassphrase));
}

#[tokio::test]
async fn a_tampered_file_fails() {
    let empty = Archive {
        settings: Settings::default(),
        accounts: Vec::new(),
        contacts: Vec::new(),
        conversations: Vec::new(),
        drafts: Vec::new(),
        blocked: Vec::new(),
        confirmed: Vec::new(),
        templates: Vec::new(),
        joined: Vec::new(),
    };
    let sealed = codec().seal(empty, secret(PASSPHRASE)).await.unwrap();
    // Magic, version, a cost parameter, the salt, the nonce, the
    // ciphertext and the tag.
    let last = sealed.len() - 1;
    for position in [0, 4, 9, 20, 40, 60, last - 20, last] {
        let mut tampered = sealed.clone();
        tampered[position] ^= 1;
        let error = codec()
            .open(tampered, secret(PASSPHRASE))
            .await
            .unwrap_err();
        assert!(
            error == validation(ExportFileError::WrongPassphrase)
                || error == validation(ExportFileError::NotAnExport),
            "byte {position}: {error:?}"
        );
    }
}

#[tokio::test]
async fn a_truncated_file_fails() {
    let sealed = codec().seal(archive(), secret(PASSPHRASE)).await.unwrap();
    for length in [0, 10, 60, sealed.len() - 1] {
        let error = codec()
            .open(sealed[..length].to_vec(), secret(PASSPHRASE))
            .await
            .unwrap_err();
        assert!(
            matches!(error, CoreError::Validation(_)),
            "{length}: {error:?}"
        );
    }
}

#[tokio::test]
async fn another_file_is_not_an_export() {
    for file in [b"%PDF-1.7 not an export".to_vec(), vec![0u8; 4096]] {
        let error = codec().open(file, secret(PASSPHRASE)).await.unwrap_err();
        assert_eq!(error, validation(ExportFileError::NotAnExport));
    }
    let other_json =
        seal_with_passphrase(PASSPHRASE, br#"{"format":"notes","version":1}"#, FAST).unwrap();
    let error = codec()
        .open(other_json, secret(PASSPHRASE))
        .await
        .unwrap_err();
    assert_eq!(error, validation(ExportFileError::NotAnExport));
}

#[tokio::test]
async fn a_newer_version_is_refused() {
    let newer = seal_with_passphrase(
        PASSPHRASE,
        br#"{"format":"pulse-export","version":3,"anything":"new"}"#,
        FAST,
    )
    .unwrap();
    let error = codec().open(newer, secret(PASSPHRASE)).await.unwrap_err();
    assert_eq!(error, validation(ExportFileError::Newer));
}

/// An older Pulse reads version 1 only: it takes the file of an account
/// without a key, and refuses one whose key it would lose.
#[tokio::test]
async fn only_a_file_with_a_key_is_of_the_second_version() {
    let version = |json: Vec<u8>| {
        let json: serde_json::Value = serde_json::from_slice(&json).unwrap();
        (json["version"].as_u64(), json["accounts"][0].clone())
    };
    let (with_key, account) = version(sealed_json(archive()).await);
    assert_eq!(with_key, Some(2));
    assert_eq!(account["encryption_key"], "AHRoZSBrZXn/");

    let mut without = archive();
    without.accounts[0].encryption_key = None;
    let (without_key, account) = version(sealed_json(without.clone()).await);

    assert_eq!(without_key, Some(1));
    assert!(account.get("encryption_key").is_none());
    let sealed = codec()
        .seal(without.clone(), secret(PASSPHRASE))
        .await
        .unwrap();
    let opened = codec().open(sealed, secret(PASSPHRASE)).await.unwrap();
    assert!(opened == without);
}

#[tokio::test]
async fn nfc_and_nfd_passphrases_open_the_same_file() {
    let composed = "caf\u{e9} au lait";
    let decomposed = "cafe\u{301} au lait";
    let sealed = codec().seal(archive(), secret(composed)).await.unwrap();
    let opened = codec().open(sealed, secret(decomposed)).await.unwrap();
    assert!(opened == archive());
}

#[tokio::test]
async fn short_passphrases_are_refused() {
    let short = validation(ExportFileError::ShortPassphrase);
    for passphrase in ["", "1234567", "e\u{301}e\u{301}e\u{301}e\u{301}"] {
        let error = codec()
            .seal(archive(), secret(passphrase))
            .await
            .unwrap_err();
        assert_eq!(error, short, "{passphrase:?}");
    }
    // Eight characters after NFC are enough, whatever their bytes.
    codec().seal(archive(), secret("пароль12")).await.unwrap();
}

#[tokio::test]
async fn the_file_holds_no_plaintext() {
    let sealed = codec().seal(archive(), secret(PASSPHRASE)).await.unwrap();
    for plain in [
        &b"anna@corp.example"[..],
        b"the secret plan",
        b"pulse-export",
        PASSPHRASE.as_bytes(),
    ] {
        assert!(
            !sealed.windows(plain.len()).any(|window| window == plain),
            "{}",
            String::from_utf8_lossy(plain)
        );
    }
}

#[tokio::test]
async fn damaged_json_is_validation_not_a_panic() {
    let damaged = [
        &br#"{"format":"pulse-export","version":1"#[..],
        b"\xff\xfe not json",
        br#"{"format":"pulse-export","version":1,"settings":{}}"#,
    ];
    for plaintext in damaged {
        let file = seal_with_passphrase(PASSPHRASE, plaintext, FAST).unwrap();
        let error = codec().open(file, secret(PASSPHRASE)).await.unwrap_err();
        assert_eq!(error, validation(ExportFileError::Damaged));
    }
}

#[tokio::test]
async fn a_bad_address_or_enum_value_is_damage() {
    let json = String::from_utf8(sealed_json(archive()).await).unwrap();
    for (from, to) in [
        ("\"anna@corp.example\"", "\"not an address\""),
        ("\"oauth2\"", "\"carrier-pigeon\""),
        ("\"newsletter\"", "\"spam\""),
    ] {
        let changed = json.replacen(from, to, 1);
        assert_ne!(changed, json, "{from}");
        let file = seal_with_passphrase(PASSPHRASE, changed.as_bytes(), FAST).unwrap();
        let error = codec().open(file, secret(PASSPHRASE)).await.unwrap_err();
        assert_eq!(error, validation(ExportFileError::Damaged), "{from}");
    }
}

/// A Pulse from before pins and mutes requires a category in every
/// conversation and skips lists it does not know.
#[tokio::test]
async fn a_mark_without_a_category_does_not_break_an_older_pulse() {
    let json = sealed_json(archive()).await;
    let file: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let listed = file["conversations"].as_array().unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed.iter().all(|chat| chat["category"].is_string()));
    assert_eq!(file["marked"].as_array().unwrap().len(), 1);
}

/// Else the next Mac would ask about the contacts though nobody turned it on.
#[tokio::test]
async fn the_address_book_is_not_turned_on_by_a_file() {
    let mut archive = archive();
    archive.settings.show_contacts = true;
    let json = sealed_json(archive).await;
    let file = seal_with_passphrase(PASSPHRASE, &json, FAST).unwrap();
    let opened = codec().open(file, secret(PASSPHRASE)).await.unwrap();
    assert!(!opened.settings.show_contacts);
}

/// Files written before undo send, pins, mutes, reminders, colours,
/// locks, blocked senders and joined addresses open with the defaults.
#[tokio::test]
async fn a_file_without_the_later_fields_opens() {
    let mut json = String::from_utf8(sealed_json(archive()).await).unwrap();
    for later in [
        r#""undo_send":false,"#,
        r#""light_theme":"sky","#,
        r#""dark_theme":"midnight","#,
        r#""accent":"own","#,
        r##""own_accent":"#2481CC","##,
        r##""own_messages":"#3DF8F1","##,
        r#","open_at_login":false"#,
        r#","skin_tone":"medium""#,
        r#","aliases":["sales@corp.example"]"#,
        r#","signature":"Anna\nCorp Ltd""#,
        r#","pinned":true"#,
        r#","muted":true"#,
        r#","reminder":{"at":7000,"set_at":2000}"#,
        r#","lock":"closed""#,
    ] {
        assert!(json.contains(later), "{later}");
        json = json.replace(later, "");
    }
    let marked = json.find(r#","marked":"#).unwrap();
    json.replace_range(marked.., "}");
    let file = seal_with_passphrase(PASSPHRASE, json.as_bytes(), FAST).unwrap();
    let opened = codec().open(file, secret(PASSPHRASE)).await.unwrap();
    assert!(opened.settings.undo_send);
    assert_eq!(opened.settings.light_theme, LightTheme::Classic);
    assert_eq!(opened.settings.dark_theme, DarkTheme::Graphite);
    assert_eq!(opened.settings.accent, Accent::Blue);
    assert_eq!(opened.settings.own_accent, Settings::DEFAULT_OWN_ACCENT);
    assert_eq!(opened.settings.own_messages, OwnMessages::Accent);
    assert!(opened.settings.open_at_login);
    assert_eq!(opened.settings.skin_tone, SkinTone::Unset);
    assert!(opened.accounts[0].aliases.is_empty());
    assert_eq!(opened.accounts[0].signature, None);
    let [conversation] = &opened.conversations[..] else {
        panic!("one conversation");
    };
    assert_eq!(conversation.category, Some(Category::Newsletter));
    assert!(!conversation.pinned && !conversation.muted);
    assert_eq!((conversation.reminder, conversation.lock), (None, None));
    assert!(opened.blocked.is_empty() && opened.joined.is_empty());
    assert!(opened.confirmed.is_empty() && opened.templates.is_empty());
}

#[tokio::test]
async fn files_over_the_limit_are_neither_sealed_nor_opened() {
    let small = codec().with_limit(64 * 1024);
    let error = small.seal(archive(), secret(PASSPHRASE)).await.unwrap_err();
    assert_eq!(error, validation(ExportFileError::TooLarge));

    let sealed = codec().seal(archive(), secret(PASSPHRASE)).await.unwrap();
    let error = small.open(sealed, secret(PASSPHRASE)).await.unwrap_err();
    assert_eq!(error, validation(ExportFileError::TooLarge));
}

/// The JSON the codec writes for `archive`, read back from a sealed file.
async fn sealed_json(archive: Archive) -> Vec<u8> {
    let sealed = codec().seal(archive, secret(PASSPHRASE)).await.unwrap();
    pulse_crypto::open_with_passphrase(PASSPHRASE, &sealed)
        .unwrap()
        .to_vec()
}
