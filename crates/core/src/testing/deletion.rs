//! Deleting a whole account in one call, for tests and fixtures.

use crate::ports::AccountRepo;
use crate::{AccountId, BlobId, CoreResult};

/// Begins deleting `id` and runs batches of `limit` messages until it is
/// gone; returns every blob the steps returned. Errors as
/// [`AccountRepo::begin_account_deletion`] and
/// [`AccountRepo::delete_account_batch`].
///
/// # Errors
///
/// The first error of a step; the account then stays half deleted, as
/// after a crash.
pub async fn delete_whole(
    store: &(impl AccountRepo + ?Sized),
    id: AccountId,
    limit: u32,
) -> CoreResult<Vec<BlobId>> {
    store.begin_account_deletion(id).await?;
    let mut blobs = Vec::new();
    loop {
        let step = store.delete_account_batch(id, limit).await?;
        blobs.extend(step.blobs);
        if step.done {
            return Ok(blobs);
        }
    }
}
