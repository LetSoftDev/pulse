//! Server work outside the sync loop, end to end through `PulseRuntime`
//! against GreenMail (M2.5): attachment downloads (the whole message
//! again, or the part alone for mail stored from its structure), the
//! original for "Save original (.eml)", read marks reaching the server
//! and deleting a message and a chat on the provider (to Trash). All of it
//! connects to the mail server only (spec AC-02). Run with
//! `cargo xtask test-integration`.
//!
//! Other tests use the same GreenMail users, so this one finds its
//! messages by a token in the text.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use pulse_core::model::SecretRef;
use pulse_core::ports::{BlobStore, SecretStore};
use pulse_core::services::SendRequest;
use pulse_core::views::MessageView;
use pulse_core::{BlobId, ConversationId};
use pulse_runtime::PulseRuntime;
use pulse_storage::{MasterKey, lock_data_dir, open_data_dir};
use pulse_support::{
    ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for, wait_or_explain,
};
use socket_watch::SocketWatch;
use support::{env, port, raw_imap};

#[path = "support/pulse.rs"]
mod pulse_support;
#[path = "support/sockets.rs"]
mod socket_watch;
mod support;

/// Above the runtime's whole-message limit (2 MiB) once encoded, so
/// Ben's sync stores the message from its structure only.
const LARGE: usize = 2_621_440;

/// Bytes that differ along the file, so a misplaced chunk shows.
fn file_of(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from(i * 7 % 251).unwrap())
        .collect()
}

fn send_file(runtime: &PulseRuntime, chat: ConversationId, text: String, content: Vec<u8>) {
    let pulse = runtime.pulse();
    runtime.handle().block_on(async {
        let file = pulse
            .attach_file(
                "data.bin".into(),
                "application/octet-stream".into(),
                content,
            )
            .await
            .unwrap();
        pulse
            .send_message(SendRequest {
                conversation: chat,
                body_text: text,
                bcc: Vec::new(),
                attachments: vec![file],
                reply_to: None,
                forward_of: None,
                encrypted: false,
                reveals_encrypted: false,
                draft_revision: None,
                send_at: None,
                from: None,
                to: None,
                unsigned: false,
            })
            .await
            .unwrap();
    });
}

/// The one message of Ben's chat with Anna holding `token`.
fn bens(runtime: &PulseRuntime, ben: pulse_core::AccountId, token: &str) -> MessageView {
    let mut found = tagged(runtime, ben, ANNA, token);
    assert_eq!(found.len(), 1);
    found.remove(0)
}

/// The UIDs `SEARCH` finds in `folder` of Ben's mailbox for `criteria`.
fn search_ben(host: &str, folder: &str, criteria: &str) -> Vec<String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let select = format!("SELECT {folder}");
    let search = format!("UID SEARCH {criteria}");
    let answer = runtime.block_on(raw_imap(host, BEN, "ben-pw", &[&select, &search]));
    answer
        .lines()
        .find_map(|line| line.strip_prefix("* SEARCH"))
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// How far each message (its token, how often Ben's Pulse has it) got: a
/// message on the server that Pulse lacks was missed by the sync, one
/// that is not there was never sent.
fn where_is_the_mail(runtime: &PulseRuntime, host: &str, mail: [(&String, usize); 2]) -> String {
    let accounts = runtime.handle().block_on(runtime.pulse().accounts());
    let activity: Vec<_> = accounts.unwrap().iter().map(|a| a.activity).collect();
    let mail = mail.map(|(token, in_pulse)| {
        let on_server = search_ben(host, "INBOX", &format!("BODY \"{token}\"")).len();
        format!("{token}: {on_server} on the server, {in_pulse} in Pulse")
    });
    format!("({activity:?}; {})", mail.join("; "))
}

/// Reads blobs of a data directory no runtime holds any more.
fn stored_blobs(machine: &Machine, dir: &Path, blobs: &[BlobId]) -> Vec<Vec<u8>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let secret = machine
            .secrets
            .get(&SecretRef::master_key())
            .await
            .unwrap()
            .unwrap();
        let key = MasterKey::from_bytes(secret.expose()).unwrap();
        let data = open_data_dir(lock_data_dir(dir).unwrap(), &key).unwrap();
        let mut contents = Vec::new();
        for blob in blobs {
            contents.push(data.blobs.get(*blob).await.unwrap());
        }
        contents
    })
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn server_work_on_demand_end_to_end() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &["CREATE Sent", "CREATE Trash"]);
    let dir = tempfile::tempdir().unwrap();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let small_token = format!("small{nanos}");
    let large_token = format!("large{nanos}");
    let small = file_of(3_000);
    let large = file_of(LARGE);

    let watch = SocketWatch::start();
    let runtime = machine.start(dir.path());
    let pulse = runtime.pulse();
    let handle = runtime.handle();
    let anna = handle
        .block_on(pulse.add_account(greenmail_account(ANNA, "Anna", "anna-pw", &host)))
        .unwrap();
    let ben = handle
        .block_on(pulse.add_account(greenmail_account(BEN, "Ben", "ben-pw", &host)))
        .unwrap();
    wait_for("both accounts idle", || all_idle(&runtime, &[anna, ben]));
    let chat = handle
        .block_on(pulse.start_chat(anna, BEN.into(), Some("Ben".into())))
        .unwrap();
    send_file(
        &runtime,
        chat,
        format!("{small_token} the small file"),
        small.clone(),
    );
    send_file(
        &runtime,
        chat,
        format!("{large_token} the large file"),
        large.clone(),
    );
    let has = |token: &str| tagged(&runtime, ben, ANNA, token).len();
    wait_or_explain(
        "Ben has both",
        || has(&small_token) == 1 && has(&large_token) == 1,
        || {
            where_is_the_mail(
                &runtime,
                &host,
                [&small_token, &large_token].map(|t| (t, has(t))),
            )
        },
    );
    let small_message = bens(&runtime, ben, &small_token);
    let large_message = bens(&runtime, ben, &large_token);
    assert!(large_message.message.partial, "stored from its structure");

    // Downloads: the whole message again, and the part alone.
    let mut downloaded = Vec::new();
    for view in [&small_message, &large_message] {
        let attachment = view.message.attachments[0].id;
        let first = handle
            .block_on(pulse.download_attachment(attachment))
            .unwrap();
        let again = handle
            .block_on(pulse.download_attachment(attachment))
            .unwrap();
        assert_eq!(first.blob, again.blob, "a second download reuses the file");
        downloaded.push(first.blob.unwrap());
    }

    // The original, for "Save original (.eml)".
    let source = handle
        .block_on(pulse.message_source(small_message.message.id))
        .unwrap();
    let source = String::from_utf8_lossy(&source);
    let message_id = small_message.message.message_id_header.clone();
    assert!(source.contains(&small_token));
    assert!(source.contains(message_id.trim_matches(['<', '>'])));

    // The files, read while no runtime holds the directory. Deleting the
    // message below deletes its download too.
    drop(pulse);
    runtime.shutdown();
    let contents = stored_blobs(&machine, dir.path(), &downloaded);
    assert!(contents[0] == small, "the small file, decoded");
    assert!(contents[1] == large, "the large file, decoded");

    let runtime = machine.start(dir.path());
    let pulse = runtime.pulse();
    let handle = runtime.handle();
    wait_for("both accounts idle again", || {
        all_idle(&runtime, &[anna, ben])
    });

    // A read mark reaches the server.
    let by_id = format!("HEADER Message-ID \"{message_id}\"");
    let ben_chat = small_message.message.conversation_id;
    handle.block_on(pulse.mark_read(ben_chat)).unwrap();
    wait_for("\\Seen on the server", || {
        search_ben(&host, "INBOX", &format!("SEEN {by_id}")).len() == 1
    });

    // So does an unread mark, on the chat's newest message only.
    let large_id = &large_message.message.message_id_header;
    let marked = |flag: &str| {
        let large = format!("{flag} HEADER Message-ID \"{large_id}\"");
        search_ben(&host, "INBOX", &format!("{flag} {by_id}")).len()
            + search_ben(&host, "INBOX", &large).len()
    };
    wait_for("both are seen", || marked("SEEN") == 2);
    handle.block_on(pulse.mark_unread(ben_chat)).unwrap();
    wait_for("\\Seen removed from one", || marked("UNSEEN") == 1);

    // And a star, put on and taken off.
    let small_id = small_message.message.id;
    handle.block_on(pulse.set_starred(small_id, true)).unwrap();
    wait_for("one star on the server", || marked("FLAGGED") == 1);
    handle.block_on(pulse.set_starred(small_id, false)).unwrap();
    wait_for("no star on the server", || marked("FLAGGED") == 0);

    // Deleting moves the message to Trash.
    handle
        .block_on(pulse.delete_on_provider(vec![small_message.message.id]))
        .unwrap();
    assert_eq!(search_ben(&host, "Trash", &by_id).len(), 1);
    assert!(search_ben(&host, "INBOX", &by_id).is_empty());
    assert!(tagged(&runtime, ben, ANNA, &small_token).is_empty());

    // Deleting the chat moves the rest of it and forgets the chat.
    let large_id = large_message.message.message_id_header.clone();
    let by_large_id = format!("HEADER Message-ID \"{large_id}\"");
    handle
        .block_on(pulse.delete_conversation_on_provider(ben_chat))
        .unwrap();
    assert_eq!(search_ben(&host, "Trash", &by_large_id).len(), 1);
    assert!(search_ben(&host, "INBOX", &by_large_id).is_empty());
    assert!(handle.block_on(pulse.chat(ben_chat)).is_err());
    drop(pulse);
    runtime.shutdown();
    if let Some(watch) = watch {
        check_peers(watch);
    }
}

/// All of the above, start to end, talked to the mail server only: its
/// IMAP and SMTP ports, and the plain one the test itself uses.
fn check_peers(watch: SocketWatch) {
    let [imaps, smtps, test] = [
        "PULSE_GREENMAIL_IMAPS",
        "PULSE_GREENMAIL_SMTPS",
        "PULSE_GREENMAIL_IMAP",
    ]
    .map(|name| format!(":{}", port(name)));
    let peers = watch.peers();
    let strange: Vec<&String> = peers
        .iter()
        .filter(|peer| {
            ![&imaps, &smtps, &test]
                .iter()
                .any(|port| peer.ends_with(*port))
        })
        .collect();
    assert!(strange.is_empty(), "{strange:?}");
    for port in [&imaps, &smtps] {
        assert!(
            peers.iter().any(|peer| peer.ends_with(port)),
            "the watch works: {peers:?}"
        );
    }
}
