//! The *Files* tab's reads: cases of the [`Store`] contract.

use super::outbox::{send, start};
use super::people::with_files;
use super::setup;
use crate::Timestamp;
use crate::model::{Direction, OutboxState, ProviderKind, SendOutcome};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account_at, addr, batch, incoming};
use crate::views::{FileItem, FileKind, FileQuery};

fn query(text: &str, kind: Option<FileKind>, limit: u32) -> FileQuery {
    FileQuery {
        text: text.into(),
        kind,
        limit,
    }
}

async fn found(store: &dyn Store, query: FileQuery) -> Vec<FileItem> {
    store.files(&query).await.unwrap()
}

fn names(files: &[FileItem]) -> Vec<&str> {
    let names = files.iter().map(|item| item.file.meta.file_name.as_str());
    names.collect()
}

/// Of every account and chat, threads too, each with its message; not
/// those of an account being deleted.
pub async fn files_of_every_chat_come_newest_first(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let anna = "anna@pulse.example";
    let two = incoming("a1@pulse.example", anna, &[OWNER], 3_000);
    let group = [OWNER, "marek@pulse.example"];
    let thread = incoming("t1@pulse.example", anna, &group, 1_000);
    let mail = vec![
        with_files(thread, &["group.pdf"]),
        with_files(two, &["one.pdf", "two.pdf"]),
        incoming("a2@pulse.example", anna, &[OWNER], 4_000),
    ];
    store.ingest(&batch(&account, mail, None)).await.unwrap();
    let mine = incoming("o1@pulse.example", "other@pulse.example", &[anna], 2_000);
    let mine = vec![with_files(mine, &["mine.pdf"])];
    store.ingest(&batch(&other, mine, None)).await.unwrap();

    let all = found(store, query("", None, 10)).await;
    assert_eq!(names(&all), ["one.pdf", "two.pdf", "mine.pdf", "group.pdf"]);
    assert_eq!(all[2].direction, Direction::Outgoing);
    assert_eq!(all[2].from.address, addr("other@pulse.example"));
    for item in &all {
        let message = store.message(item.message_id).await.unwrap();
        assert_eq!(message.conversation_id, item.conversation_id);
        assert_eq!(message.date, item.file.date);
        assert_eq!(
            (message.direction, &message.from),
            (item.direction, &item.from)
        );
        let file = store.attachment(item.file.id).await.unwrap();
        assert_eq!(
            (file.meta, file.message_id),
            (item.file.meta.clone(), message.id)
        );
    }
    let few = found(store, query("", None, 2)).await;
    assert_eq!(names(&few), ["one.pdf", "two.pdf"]);

    store.begin_account_deletion(other.id).await.unwrap();
    let left = found(store, query("", None, 10)).await;
    assert_eq!(names(&left), ["one.pdf", "two.pdf", "group.pdf"]);
}

/// The limit counts the files found, not those looked at.
pub async fn files_are_found_by_name_sender_and_kind(store: &dyn Store) {
    let account = setup(store).await;
    let mut anna = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    anna.from.name = Some("Анна".into());
    let mut anna = with_files(anna, &["Отчёт.pdf", "sofa.jpg"]);
    anna.attachments[1].mime_type = "image/jpeg".into();
    let marek = incoming("m1@pulse.example", "marek@pulse.example", &[OWNER], 2_000);
    let marek = with_files(marek, &["plan.pdf"]);
    let mail = vec![anna, marek];
    store.ingest(&batch(&account, mail, None)).await.unwrap();

    let cases = [
        ("отчет", None, vec!["Отчёт.pdf"]),
        ("АННА", None, vec!["Отчёт.pdf", "sofa.jpg"]),
        ("marek@", None, vec!["plan.pdf"]),
        ("", Some(FileKind::Photos), vec!["sofa.jpg"]),
        ("", Some(FileKind::Documents), vec!["plan.pdf", "Отчёт.pdf"]),
        ("plan", Some(FileKind::Photos), vec![]),
    ];
    for (text, kind, expected) in cases {
        let files = found(store, query(text, kind, 10)).await;
        assert_eq!(names(&files), expected, "{text} {kind:?}");
    }
    let first = found(store, query("анна", None, 1)).await;
    assert_eq!(names(&first), ["Отчёт.pdf"]);
}

/// A file is there once its message has gone out.
pub async fn files_not_sent_yet_are_not_listed(store: &dyn Store) {
    let account = setup(store).await;
    let mut queued = send(&account, "out@pulse.example", 5_000);
    queued.message.incoming = with_files(queued.message.incoming, &["mine.pdf"]);
    let mut job = store.enqueue(&queued).await.unwrap();
    assert!(found(store, query("", None, 10)).await.is_empty());
    start(store, &mut job).await;
    assert!(found(store, query("", None, 10)).await.is_empty());
    let now = Timestamp::from_millis(6_000);
    job.record_outcome(SendOutcome::Accepted, now, ProviderKind::Generic)
        .unwrap();
    store.save_job(&job, OutboxState::Sending).await.unwrap();
    assert_eq!(
        names(&found(store, query("", None, 10)).await),
        ["mine.pdf"]
    );
}
