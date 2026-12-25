//! Leaving a newsletter (ADR 0020): how its newest mail says to do it, and
//! the request, once the user agreed.

use std::sync::Arc;

use crate::model::{Direction, Message, MessageLocation, UnsubscribeHeaders};
use crate::ports::{MailSession, MailSessions, MimeCodec, Store, Unsubscriber, on_session};
use crate::services::server_fetch::fetch_header;
use crate::views::{UnsubscribeOffer, UnsubscribeWay};
use crate::{ConversationId, CoreError, CoreResult};

/// The messages looked through for received ones.
const NEWEST_PAGE: u32 = 50;
/// The received messages whose header is asked for. A newsletter says how
/// to unsubscribe in nearly every issue.
const MESSAGES_ASKED: usize = 5;

/// Finds out how to leave a newsletter, and leaves it. Stores nothing: the
/// address carries a code that stands for the reader.
pub struct UnsubscribeService {
    store: Arc<dyn Store>,
    sessions: Arc<dyn MailSessions>,
    codec: Arc<dyn MimeCodec>,
    unsubscriber: Arc<dyn Unsubscriber>,
}

impl UnsubscribeService {
    /// The service over these ports.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        sessions: Arc<dyn MailSessions>,
        codec: Arc<dyn MimeCodec>,
        unsubscriber: Arc<dyn Unsubscriber>,
    ) -> Self {
        Self {
            store,
            sessions,
            codec,
            unsubscriber,
        }
    }

    /// See [`Pulse::unsubscribe_offer`](crate::facade::Pulse::unsubscribe_offer).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn offer(&self, conversation: ConversationId) -> CoreResult<UnsubscribeOffer> {
        let mut messages = self.newest_received(conversation).await?;
        let Some(account) = messages.first().map(|message| message.account_id) else {
            return Err(CoreError::NotFound("the chat has no received mail".into()));
        };
        let mut places = Vec::new();
        for message in &messages {
            places.push(self.store.message_locations(message.id).await?);
        }
        let codec = self.codec.clone();
        let found = on_session(&*self.sessions, account, move |session| {
            Box::pin(async move { find_headers(session, &*codec, &places).await })
        })
        .await?;
        let (index, way) = match found {
            Some((index, headers)) => (index, self.way(&headers)),
            None => (0, UnsubscribeWay::NotOffered),
        };
        let message = messages.swap_remove(index);
        Ok(UnsubscribeOffer {
            message: message.id,
            subject: message.subject,
            date: message.date,
            way,
        })
    }

    /// See [`Pulse::unsubscribe`](crate::facade::Pulse::unsubscribe).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn unsubscribe(&self, offer: &UnsubscribeOffer) -> CoreResult<()> {
        match &offer.way {
            UnsubscribeWay::OneClick(link) => self.unsubscriber.unsubscribe(link).await,
            UnsubscribeWay::Page(_) | UnsubscribeWay::NotOffered => Err(CoreError::Validation(
                "the newsletter takes no one-click request".into(),
            )),
        }
    }

    /// The newest received messages, newest first.
    async fn newest_received(&self, conversation: ConversationId) -> CoreResult<Vec<Message>> {
        let page = self
            .store
            .messages_page(conversation, None, NEWEST_PAGE)
            .await?;
        Ok(page
            .into_iter()
            .rev()
            .filter(|message| message.direction == Direction::Incoming)
            .take(MESSAGES_ASKED)
            .collect())
    }

    /// The first of the sender's addresses that Pulse may contact.
    fn way(&self, headers: &UnsubscribeHeaders) -> UnsubscribeWay {
        let link = headers
            .links
            .iter()
            .find_map(|link| self.unsubscriber.check(link));
        match link {
            Some(link) if headers.one_click => UnsubscribeWay::OneClick(link),
            Some(link) => UnsubscribeWay::Page(link),
            None => UnsubscribeWay::NotOffered,
        }
    }
}

/// The unsubscribe headers of the first message that has them, with its
/// index in `messages` (each given by where it is on the server). `None`
/// if none of those still there has them; `NotFound` if all are gone.
async fn find_headers(
    session: &mut dyn MailSession,
    codec: &dyn MimeCodec,
    messages: &[Vec<MessageLocation>],
) -> CoreResult<Option<(usize, UnsubscribeHeaders)>> {
    let mut gone = None;
    let mut any_there = false;
    for (index, locations) in messages.iter().enumerate() {
        let header = match fetch_header(session, locations).await {
            Ok(header) => header,
            Err(CoreError::NotFound(detail)) => {
                gone = Some(CoreError::NotFound(detail));
                continue;
            }
            Err(error) => return Err(error),
        };
        any_there = true;
        match codec.unsubscribe_headers(header).await {
            Ok(Some(headers)) => return Ok(Some((index, headers))),
            // An unreadable one says nothing either.
            Ok(None) | Err(CoreError::Protocol(_)) => {}
            Err(error) => return Err(error),
        }
    }
    gone.filter(|_| !any_there).map_or(Ok(None), Err)
}

#[cfg(test)]
#[path = "unsubscribe_tests.rs"]
mod tests;
