//! Finds the chats in which somebody writes from a new address under the name
//! of a person the user knows (ADR 0039). Worked out whenever it is shown, so
//! it holds for mail received long ago and ends as soon as the user answers.

use crate::model::{Category, PeopleBook};
use crate::ports::Store;
use crate::rules::KnownPeople;
use crate::views::ChatListItem;
use crate::{CoreResult, EmailAddress};

/// Everybody the user knows now, with the names in the `book`.
///
/// # Errors
///
/// `Storage` if the store cannot be read.
pub(crate) async fn known_people(store: &dyn Store, book: &PeopleBook) -> CoreResult<KnownPeople> {
    Ok(KnownPeople::new(
        store.direct_conversations().await?,
        book,
        store.confirmed_senders().await?,
        &store.accounts().await?,
    ))
}

/// Fills in [`ChatListItem::namesake`] of the `chats`.
///
/// # Errors
///
/// `Storage` if the store cannot be read.
pub(crate) async fn fill_namesakes(
    store: &dyn Store,
    book: &PeopleBook,
    chats: &mut [ChatListItem],
) -> CoreResult<()> {
    if !chats.iter().any(|chat| asks(chat).is_some()) {
        return Ok(());
    }
    let known = known_people(store, book).await?;
    for chat in chats {
        let found = asks(chat).and_then(|(peer, name)| known.namesake(peer, name));
        chat.namesake = found.cloned();
    }
    Ok(())
}

/// Who writes in `chat` and what they call themselves, if it is one where that
/// matters: personal mail of one person who is not blocked.
fn asks(chat: &ChatListItem) -> Option<(&EmailAddress, &str)> {
    let has_mail = chat.last_message_at.is_some();
    let personal = has_mail && !chat.blocked && chat.category != Category::Newsletter;
    chat.peer
        .as_ref()
        .zip(chat.title.as_deref().filter(|_| personal))
}
