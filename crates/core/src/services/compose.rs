//! Turning a [`SendRequest`] into the [`OutgoingMessage`] the codec
//! builds: reply or forward, subject, recipients and files.

use crate::model::{
    Account, Composition, Conversation, ConversationKey, Message, OutgoingAttachment,
    OutgoingMessage,
};
use crate::ports::{BlobStore, Store};
use crate::rules::{
    Recipients, forward_subject, new_message_id, opening_subject, recipients, reply_subject,
};
use crate::services::SendRequest;
use crate::{ConversationId, CoreError, CoreResult, Mailbox, Timestamp};

/// The message `request` becomes, dated `now`. In a thread, a message
/// without `reply_to` replies to the newest message, so it stays in the
/// thread for every mail client. In a chat it carries on from the newest
/// message without quoting it: the peer's mail program keeps the chat
/// together, and nobody reads the same text twice.
///
/// `forwarded_files` are the files of the message `forward_of` names, after
/// the user's own.
///
/// `Validation` if both `reply_to` and `forward_of` are set, they name a
/// message the conversation (the account) does not hold, or the forwarded
/// message has files `forwarded_files` lacks: they must not get lost.
pub(super) async fn outgoing(
    store: &dyn Store,
    blobs: &dyn BlobStore,
    request: &SendRequest,
    conversation: &Conversation,
    account: &Account,
    now: Timestamp,
    forwarded_files: Vec<OutgoingAttachment>,
) -> CoreResult<OutgoingMessage> {
    let (composition, subject, latest) = composition(store, request, conversation).await?;
    let to = addressees(conversation, account, latest.as_ref(), &request.bcc)?;
    if let Some(id) = request.forward_of
        && store.message(id).await?.attachments.len() != forwarded_files.len()
    {
        return Err(CoreError::Validation(
            "the forwarded message's files are missing".into(),
        ));
    }
    let mut attachments = Vec::with_capacity(request.attachments.len() + forwarded_files.len());
    for attachment in &request.attachments {
        attachments.push(OutgoingAttachment {
            file_name: attachment.file_name.clone(),
            mime_type: attachment.mime_type.clone(),
            content: blobs.get(attachment.blob).await?,
        });
    }
    attachments.extend(forwarded_files);
    Ok(OutgoingMessage {
        message_id: new_message_id(&account.address),
        from: Mailbox::new(account.address.clone(), account.display_name.clone()),
        to: to.to,
        cc: to.cc,
        bcc: to.bcc,
        date: now,
        subject,
        body_text: request.body_text.clone(),
        composition,
        attachments,
    })
}

/// Whom a message in `conversation` goes to when it answers `latest`.
fn addressees(
    conversation: &Conversation,
    account: &Account,
    latest: Option<&Message>,
    bcc: &[Mailbox],
) -> CoreResult<Recipients> {
    recipients(
        &conversation.key,
        conversation.title.as_deref(),
        latest,
        &account.address,
        bcc,
    )
    .ok_or_else(|| CoreError::Validation("the thread has no messages".into()))
}

/// Whom [`outgoing`] would send `request` to: the composer shows it before
/// the user presses *Send*.
pub(super) async fn recipients_of(
    store: &dyn Store,
    request: &SendRequest,
) -> CoreResult<Recipients> {
    let conversation = store.conversation(request.conversation).await?;
    let account = store.account(conversation.account_id).await?;
    let (_, _, latest) = composition(store, request, &conversation).await?;
    addressees(&conversation, &account, latest.as_ref(), &request.bcc)
}

/// The composition, subject and the message recipients are taken from.
async fn composition(
    store: &dyn Store,
    request: &SendRequest,
    conversation: &Conversation,
) -> CoreResult<(Composition, Option<String>, Option<Message>)> {
    match (request.reply_to, request.forward_of) {
        (Some(_), Some(_)) => Err(CoreError::Validation(
            "a message replies or forwards, not both".into(),
        )),
        (Some(id), None) => {
            let original = store.message(id).await?;
            if original.conversation_id != conversation.id {
                return Err(CoreError::Validation(
                    "the reply is in another conversation".into(),
                ));
            }
            let subject = Some(reply_subject(original.subject.as_deref()));
            Ok((Composition::reply_to(&original), subject, Some(original)))
        }
        (None, Some(id)) => {
            let original = store.message(id).await?;
            if original.account_id != conversation.account_id {
                return Err(CoreError::Validation(
                    "the forwarded message is in another account".into(),
                ));
            }
            let subject = Some(forward_subject(original.subject.as_deref()));
            let latest = latest(store, conversation.id).await?;
            Ok((Composition::forward(&original), subject, latest))
        }
        (None, None) => {
            let latest = latest(store, conversation.id).await?;
            match (&conversation.key, &latest) {
                (ConversationKey::Thread { .. }, Some(newest)) => Ok((
                    Composition::reply_to(newest),
                    Some(reply_subject(newest.subject.as_deref())),
                    latest,
                )),
                (ConversationKey::Direct { .. }, Some(newest)) => Ok((
                    Composition::continuation_of(newest),
                    continued_subject(newest, &request.body_text),
                    latest,
                )),
                (_, None) => Ok((
                    Composition::New,
                    opening_subject(&request.body_text),
                    latest,
                )),
            }
        }
    }
}

/// The subject of a message that carries on a chat without answering one
/// message. A chat that never had one gets it from the text.
fn continued_subject(newest: &Message, text: &str) -> Option<String> {
    match newest.subject.as_deref().map(str::trim) {
        Some(subject) if !subject.is_empty() => Some(reply_subject(Some(subject))),
        _ => opening_subject(text),
    }
}

async fn latest(store: &dyn Store, conversation: ConversationId) -> CoreResult<Option<Message>> {
    Ok(store.messages_page(conversation, None, 1).await?.pop())
}

#[cfg(test)]
#[path = "compose_tests.rs"]
mod tests;
