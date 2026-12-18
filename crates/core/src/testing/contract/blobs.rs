//! [`BlobStore`] contract.

use crate::ports::BlobStore;
use crate::{BlobId, CoreError};

/// Stored bytes come back unchanged.
pub async fn put_get_roundtrip(store: &dyn BlobStore) {
    let first = store.put(b"hello").await.unwrap();
    let second = store.put("привет".as_bytes()).await.unwrap();
    assert_ne!(first, second);
    assert_eq!(store.get(first).await.unwrap(), b"hello");
    assert_eq!(store.get(second).await.unwrap(), "привет".as_bytes());
    assert!(store.usage_bytes().await.unwrap() >= 5);
}

/// Unknown ids are `NotFound`.
pub async fn missing_blob_is_not_found(store: &dyn BlobStore) {
    assert!(matches!(
        store.get(BlobId::new()).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Deleting twice is fine and frees the space.
pub async fn delete_is_idempotent_and_frees_space(store: &dyn BlobStore) {
    let id = store.put(b"temporary").await.unwrap();
    store.delete(id).await.unwrap();
    store.delete(id).await.unwrap();
    assert!(matches!(store.get(id).await, Err(CoreError::NotFound(_))));
    assert_eq!(store.usage_bytes().await.unwrap(), 0);
}

/// `ids` lists exactly the stored blobs.
pub async fn ids_lists_what_is_stored(store: &dyn BlobStore) {
    let kept = store.put(b"kept").await.unwrap();
    let deleted = store.put(b"deleted").await.unwrap();
    store.delete(deleted).await.unwrap();

    assert_eq!(store.ids().await.unwrap(), vec![kept]);
}
