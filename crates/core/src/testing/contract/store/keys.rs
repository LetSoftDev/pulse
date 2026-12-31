//! End-to-end encryption, its keys and the messages decrypted late: cases
//! of the [`Store`] contract.

use super::messages::with_attachment;
use super::setup;
use crate::model::{
    Account, AttachmentMeta, ContentDigest, DownloadedBlob, Encryption, Fingerprint,
    MessageContent, OwnKey, PeerKey, PublicKey,
};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account_at, addr, batch, incoming};
use crate::views::ChatListQuery;
use crate::{AccountId, BlobId, CoreError, MessageId, Timestamp};

const ANNA: &str = "anna@pulse.example";

fn public(name: &str) -> PublicKey {
    PublicKey {
        bytes: name.as_bytes().to_vec(),
        fingerprint: Fingerprint::new(name.to_uppercase()),
    }
}

fn own(account_id: AccountId, name: &str) -> OwnKey {
    OwnKey {
        account_id,
        public: public(name),
        created_at: Timestamp::from_millis(7),
    }
}

fn anna(account_id: AccountId, name: &str) -> PeerKey {
    let times = (Timestamp::from_millis(9), Timestamp::from_millis(8));
    PeerKey::first(account_id, addr(ANNA), public(name), times)
}

/// Making a second key does not lose the first; only replacing it does.
pub async fn an_own_key_is_replaced_on_purpose(store: &dyn Store) {
    let account = setup(store).await;
    assert_eq!(store.own_key(account.id).await.unwrap(), None);
    let first = own(account.id, "aa");
    let nothing = store.replace_own_key(&first).await;
    assert!(
        matches!(nothing, Err(CoreError::NotFound(_))),
        "{nothing:?}"
    );
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let elsewhere = own(other.id, "cc");
    for key in [&first, &elsewhere] {
        store.add_own_key(key).await.unwrap();
    }

    let mut second = own(account.id, "bb");
    second.created_at = Timestamp::from_millis(70);
    let added = store.add_own_key(&second).await;
    assert!(matches!(added, Err(CoreError::Validation(_))), "{added:?}");
    assert_eq!(store.own_key(account.id).await.unwrap(), Some(first));
    store.replace_own_key(&second).await.unwrap();

    assert_eq!(store.own_key(account.id).await.unwrap(), Some(second));
    assert_eq!(store.own_key(other.id).await.unwrap(), Some(elsewhere));
}

/// All that is known about someone's key comes back, and another account
/// has its own.
pub async fn a_peer_key_is_stored_whole(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let mut key = anna(account.id, "aa");
    let known = async |id| store.peer_key(id, &addr(ANNA)).await.unwrap();
    assert_eq!(known(account.id).await, None);
    store.save_peer_key(&key).await.unwrap();
    assert_eq!(known(account.id).await.as_ref(), Some(&key));

    (key.asks, key.verified) = (true, true);
    key.offered = ["bb", "aa", "ff"].map(public).to_vec();
    key.declined = ["CC", "EE"].map(Fingerprint::new).to_vec();
    key.public = public("dd");
    (key.first_seen, key.since) = (Timestamp::from_millis(1), Timestamp::from_millis(2));
    store.save_peer_key(&key).await.unwrap();

    assert_eq!(known(account.id).await.as_ref(), Some(&key));
    key.offered.remove(0);
    store.save_peer_key(&key).await.unwrap();
    assert_eq!(known(account.id).await, Some(key));
    assert_eq!(known(other.id).await, None);
    let ben = addr("ben@pulse.example");
    assert_eq!(store.peer_key(account.id, &ben).await.unwrap(), None);
}

/// Keys go with their account; an unknown account takes none.
pub async fn keys_go_with_their_account(store: &dyn Store) {
    let account = setup(store).await;
    store.add_own_key(&own(account.id, "aa")).await.unwrap();
    store.save_peer_key(&anna(account.id, "bb")).await.unwrap();

    crate::testing::delete_whole(store, account.id, 100)
        .await
        .unwrap();

    assert_eq!(store.own_key(account.id).await.unwrap(), None);
    let peer = store.peer_key(account.id, &addr(ANNA)).await.unwrap();
    assert_eq!(peer, None);
    let late = store.add_own_key(&own(account.id, "aa")).await;
    assert!(matches!(late, Err(CoreError::NotFound(_))), "{late:?}");
    let late = store.save_peer_key(&anna(account.id, "bb")).await;
    assert!(matches!(late, Err(CoreError::NotFound(_))), "{late:?}");
}

/// The key of an account on its way out would stay in the keychain for good.
pub async fn an_account_being_deleted_takes_no_key(store: &dyn Store) {
    let account = setup(store).await;
    store.begin_account_deletion(account.id).await.unwrap();
    let late = store.add_own_key(&own(account.id, "aa")).await;
    assert!(matches!(late, Err(CoreError::NotFound(_))), "{late:?}");

    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    store.add_own_key(&own(other.id, "aa")).await.unwrap();
    store.begin_account_deletion(other.id).await.unwrap();
    let late = store.replace_own_key(&own(other.id, "bb")).await;
    assert!(matches!(late, Err(CoreError::NotFound(_))), "{late:?}");
}

/// What a message turned out to say once it was decrypted.
fn plan() -> MessageContent {
    MessageContent {
        subject: Some("The plan".into()),
        body_text: "At noon".into(),
        quoted_text: Some("> When?".into()),
        reaction: None,
        body_html: Some("<p>At noon</p>".into()),
        html_omitted: false,
        encryption: Some(Encryption::Signed),
        digest: Some(ContentDigest::of(b"At noon")),
        quotable: true,
        attachments: vec![AttachmentMeta {
            part_path: "1.2".into(),
            file_name: "map.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 9,
        }],
    }
}

/// Everything read from a message changes; its place, date and people
/// stay. The blobs of the files it had are returned.
pub async fn a_decrypted_message_gets_its_content(store: &dyn Store) {
    let account = setup(store).await;
    let file = with_attachment(store, &account, "e1@pulse.example").await;
    let id = store.attachment(file).await.unwrap().message_id;
    let blob = BlobId::new();
    let downloaded = Some(DownloadedBlob { blob, bytes: 3 });
    store
        .set_attachment_blob(file, downloaded, Timestamp::from_millis(5))
        .await
        .unwrap();
    let before = store.message(id).await.unwrap();
    let content = plan();

    let replaced = store.set_message_content(id, &content).await.unwrap();

    assert_eq!(replaced, [blob]);
    let after = store.message(id).await.unwrap();
    assert_eq!(after.attachments.len(), 1);
    assert_eq!(after.attachments[0].meta.part_path, "1.2");
    assert_eq!(after.attachments[0].blob, None);
    let mut expected = before;
    expected.subject.clone_from(&content.subject);
    expected.body_text.clone_from(&content.body_text);
    expected.quoted_text.clone_from(&content.quoted_text);
    expected.body_html.clone_from(&content.body_html);
    expected.encryption = content.encryption;
    expected.content_digest = content.digest;
    expected.quotable = content.quotable;
    expected.attachments.clone_from(&after.attachments);
    assert_eq!(after, expected);
    let missing = store.set_message_content(MessageId::new(), &content).await;
    assert!(
        matches!(missing, Err(CoreError::NotFound(_))),
        "{missing:?}"
    );
}

/// A locked message with the subject `...` to two people, so a thread.
async fn locked_thread(store: &dyn Store, account: &Account, message_id: &str) -> MessageId {
    let ben = "ben@pulse.example";
    let mut message = incoming(message_id, ANNA, &[OWNER, ben], 1_000);
    message.subject = Some("...".into());
    message.encryption = Some(Encryption::NotLoaded);
    message.partial = true;
    let stored = store.ingest(&batch(account, vec![message], None)).await;
    stored.unwrap().inserted[0]
}

/// The title of a thread is its first message's subject: the one hidden by
/// the encryption takes the place of the one that stood in for it, and of no
/// other.
pub async fn a_decrypted_thread_gets_its_title(store: &dyn Store) {
    let account = setup(store).await;
    let id = locked_thread(store, &account, "t1@pulse.example").await;
    let before = store.message(id).await.unwrap();
    assert_eq!(before.encryption, Some(Encryption::NotLoaded));
    let title = || async {
        let thread = store.conversation(before.conversation_id).await;
        thread.unwrap().title
    };
    assert_eq!(title().await.as_deref(), Some("..."));

    store.set_message_content(id, &plan()).await.unwrap();

    assert!(!store.message(id).await.unwrap().partial);
    assert_eq!(title().await.as_deref(), Some("The plan"));
    let mut later = plan();
    later.subject = Some("Lunch".into());
    (later.body_html, later.html_omitted) = (None, true);
    let mut second = incoming(
        "t2@pulse.example",
        ANNA,
        &[OWNER, "ben@pulse.example"],
        2_000,
    );
    second.subject = Some("...".into());
    second.references = vec!["t1@pulse.example".into()];
    let stored = store.ingest(&batch(&account, vec![second], None)).await;
    let second = stored.unwrap().inserted[0];
    store.set_message_content(second, &later).await.unwrap();
    assert!(store.message(second).await.unwrap().html_omitted);
    assert_eq!(title().await.as_deref(), Some("The plan"));
}

/// The chat list says a chat ends in an encrypted message: one that is
/// locked has no text for the preview.
pub async fn the_chat_list_knows_an_encrypted_message(store: &dyn Store) {
    let account = setup(store).await;
    let id = locked_thread(store, &account, "t1@pulse.example").await;
    let chat = store.message(id).await.unwrap().conversation_id;
    let category = store.conversation(chat).await.unwrap().category;
    let rows = store.chat_list(&ChatListQuery::new(category)).await;
    assert_eq!(
        rows.unwrap()[0].last_encryption,
        Some(Encryption::NotLoaded)
    );
}
