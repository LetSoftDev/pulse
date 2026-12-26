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
/// message the conversation (the account) does not hold, the forwarded
/// message has files `forwarded_files` lacks (they must not get lost), or it
/// was encrypted and the user has not agreed to pass it on in the open.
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
    if let Some(id) = request.forward_of {
        let original = store.message(id).await?;
        check_forward(&original, request, forwarded_files.len())?;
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
        key: None,
    })
}

fn check_forward(original: &Message, request: &SendRequest, files: usize) -> CoreResult<()> {
    let refused = match original.encryption {
        Some(encryption) if !encryption.is_read() => "the forwarded message was not decrypted",
        Some(_) if !request.reveals_encrypted && !request.encrypted => {
            "the forwarded message was encrypted"
        }
        _ if original.attachments.len() != files => "the forwarded message's files are missing",
        _ => return Ok(()),
    };
    Err(CoreError::Validation(refused.into()))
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

/// The conversation and account of `request`, and whom [`outgoing`] would
/// send it to: the composer shows it before the user presses *Send*.
pub(super) async fn recipients_of(
    store: &dyn Store,
    request: &SendRequest,
) -> CoreResult<(Conversation, Account, Recipients)> {
    let conversation = store.conversation(request.conversation).await?;
    let account = store.account(conversation.account_id).await?;
    let (_, _, latest) = composition(store, request, &conversation).await?;
    let to = addressees(&conversation, &account, latest.as_ref(), &request.bcc)?;
    Ok((conversation, account, to))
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
            let subject = subject_after(&original, request);
            Ok((
                Composition::reply_to(&original, request.encrypted),
                subject,
                Some(original),
            ))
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
                    Composition::reply_to(newest, request.encrypted),
                    subject_after(newest, request),
                    latest,
                )),
                (ConversationKey::Direct { .. }, Some(newest)) => Ok((
                    Composition::continuation_of(newest),
                    continued_subject(newest, request),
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

/// How many messages [`latest`] reads at once: more than one only when
/// several wait to be sent.
const LOOK_BACK: u32 = 10;

/// The subject of a reply to `original`. The one of an encrypted message was
/// hidden too, so it does not get into mail that is not encrypted.
fn subject_after(original: &Message, request: &SendRequest) -> Option<String> {
    match original.encryption {
        Some(_) if !request.encrypted => opening_subject(&request.body_text),
        _ => Some(reply_subject(original.subject.as_deref())),
    }
}

/// The subject of a message that carries on a chat without answering one
/// message. A chat that never had one gets it from the text.
fn continued_subject(newest: &Message, request: &SendRequest) -> Option<String> {
    match newest.subject.as_deref().map(str::trim) {
        Some(subject) if !subject.is_empty() => subject_after(newest, request),
        _ => opening_subject(&request.body_text),
    }
}

/// The newest message that others have, or are about to. One that waits
/// for its time or was not sent is passed over: its text, subject and
/// recipients must not get out with the next message.
async fn latest(store: &dyn Store, conversation: ConversationId) -> CoreResult<Option<Message>> {
    let mut before = None;
    loop {
        let page = store.messages_page(conversation, before, LOOK_BACK).await?;
        let Some(oldest) = page.first() else {
            return Ok(None);
        };
        before = Some(oldest.id);
        let ids: Vec<_> = page.iter().map(|message| message.id).collect();
        let jobs = store.jobs_for_messages(&ids).await?;
        let kept_back = |message: &Message| {
            jobs.iter()
                .any(|job| job.message_id == message.id && job.is_kept_back())
        };
        if let Some(newest) = page.into_iter().rfind(|message| !kept_back(message)) {
            return Ok(Some(newest));
        }
    }
}

#[cfg(test)]
#[path = "compose_tests.rs"]
mod tests;
