//! The *People* tab's reads: cases of the [`Store`] contract.

use super::setup;
use crate::Timestamp;
use crate::model::{AttachmentMeta, IncomingMessage};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account_at, addr, batch, incoming};
use crate::views::Correspondence;

/// `message` with a PDF file for each of `names`.
pub(super) fn with_files(mut message: IncomingMessage, names: &[&str]) -> IncomingMessage {
    message.attachments = names
        .iter()
        .enumerate()
        .map(|(index, name)| AttachmentMeta {
            part_path: (index + 2).to_string(),
            file_name: (*name).to_owned(),
            mime_type: "application/pdf".into(),
            size: 10,
        })
        .collect();
    message
}

/// One per account and peer, archived ones too.
pub async fn direct_conversations_leave_out_threads_and_leaving_accounts(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let anna = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let to_other = ["other@pulse.example"];
    let there = incoming("a2@pulse.example", "anna@pulse.example", &to_other, 1_500);
    let group = [OWNER, "marek@pulse.example"];
    let thread = incoming("t1@pulse.example", "anna@pulse.example", &group, 2_000);
    store
        .ingest(&batch(&account, vec![anna, thread], None))
        .await
        .unwrap();
    store
        .ingest(&batch(&other, vec![there], None))
        .await
        .unwrap();

    let found = store.direct_conversations().await.unwrap();
    assert_eq!(found.len(), 2);
    let peer = addr("anna@pulse.example");
    assert!(found.iter().all(|c| c.key.peer() == Some(&peer)));
    store.set_archived(found[0].id, true).await.unwrap();
    assert_eq!(store.direct_conversations().await.unwrap().len(), 2);

    store.begin_account_deletion(other.id).await.unwrap();
    let left = store.direct_conversations().await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].account_id, account.id);
}

/// The oldest date and the newest files, over all accounts; not those of
/// other people or of threads.
pub async fn correspondence_is_with_one_address(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let from_anna = |id, to: &[&str], date| incoming(id, "anna@pulse.example", to, date);
    let old = with_files(from_anna("a1@pulse.example", &[OWNER], 2_000), &["old.pdf"]);
    let new = with_files(
        from_anna("a2@pulse.example", &[OWNER], 5_000),
        &["one.pdf", "two.pdf"],
    );
    let group = [OWNER, "marek@pulse.example"];
    let thread = with_files(from_anna("t1@pulse.example", &group, 500), &["group.pdf"]);
    let marek = incoming("m1@pulse.example", "marek@pulse.example", &[OWNER], 700);
    let marek = with_files(marek, &["marek.pdf"]);
    store
        .ingest(&batch(&account, vec![new, old, thread, marek], None))
        .await
        .unwrap();
    let there = from_anna("a3@pulse.example", &["other@pulse.example"], 1_000);
    let there = with_files(there, &["there.pdf"]);
    store
        .ingest(&batch(&other, vec![there], None))
        .await
        .unwrap();

    let anna = addr("anna@pulse.example");
    let all = store.correspondence(&anna, 10).await.unwrap();
    assert_eq!(all.first_message_at, Some(Timestamp::from_millis(1_000)));
    let names = |found: &Correspondence| -> Vec<String> {
        let files = found.files.iter();
        files.map(|file| file.meta.file_name.clone()).collect()
    };
    assert_eq!(names(&all), ["one.pdf", "two.pdf", "old.pdf", "there.pdf"]);
    assert_eq!(all.files[2].date, Timestamp::from_millis(2_000));
    let file = store.attachment(all.files[0].id).await.unwrap();
    assert_eq!(file.meta, all.files[0].meta);
    let few = store.correspondence(&anna, 2).await.unwrap();
    assert_eq!(names(&few), ["one.pdf", "two.pdf"]);

    store.begin_account_deletion(other.id).await.unwrap();
    let left = store.correspondence(&anna, 10).await.unwrap();
    assert_eq!(left.first_message_at, Some(Timestamp::from_millis(2_000)));
    assert_eq!(left.files.len(), 3);
    let nobody = store
        .correspondence(&addr("nobody@pulse.example"), 10)
        .await;
    assert_eq!(nobody.unwrap(), Correspondence::default());
}
