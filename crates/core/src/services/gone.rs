//! Mail that another program deleted from the mailbox (ADR 0019).

use crate::events::{CoreEvent, EventBus};
use crate::ports::{BlobStore, Store};
use crate::{AccountId, CoreError, CoreResult, MessageId};

/// Deletes the messages `ids` of `account` here: the server has them no
/// more, or only in Trash or Junk. A conversation left empty goes too,
/// unless the user is writing in it.
///
/// # Errors
///
/// `Validation`, deleting nothing, if a send of one may be out
/// (`MessageRepo::delete_messages`); `Storage`.
pub async fn forget_gone_messages(
    store: &dyn Store,
    blobs: &dyn BlobStore,
    events: &EventBus,
    account: AccountId,
    ids: &[MessageId],
) -> CoreResult<()> {
    let messages = store.messages(ids).await?;
    let mut conversations: Vec<_> = messages.iter().map(|m| m.conversation_id).collect();
    conversations.sort_unstable();
    conversations.dedup();
    let mut files = store.delete_messages(ids).await?;
    for id in &conversations {
        if store.draft(*id).await?.is_some() {
            continue;
        }
        match store.delete_empty_conversation(*id).await {
            Ok(left) => files.extend(left.unwrap_or_default()),
            // The user deleted the conversation at the same time.
            Err(CoreError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
    }
    for file in files {
        // One left behind is collected at the next start.
        let _ = blobs.delete(file).await;
    }
    if !conversations.is_empty() {
        events.publish(CoreEvent::ConversationsChanged { account });
    }
    for conversation in conversations {
        events.publish(CoreEvent::MessagesChanged { conversation });
    }
    Ok(())
}
