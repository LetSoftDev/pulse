//! Turning a [`SendRequest`] into the [`OutgoingMessage`] the codec
//! builds: reply or forward, subject, recipients and files.

use crate::model::{
    Account, Composition, Conversation, ConversationKey, Message, OutgoingAttachment,
    OutgoingMessage,
};
use crate::ports::{BlobStore, Store};
use crate::rules::{
    Recipients, addresses_of, forward_subject, new_message_id, opening_subject, receiver,
    recipients, reply_subject, sender,
};
use crate::services::SendRequest;
use crate::{ConversationId, CoreError, CoreResult, EmailAddress, Mailbox, Timestamp};

/// The message `request` becomes, dated `now`. In a thread, a message
/// without `reply_to` replies to the newest message, so it stays in the
/// thread for every mail client. In a chat it carries on from the newest
/// message without quoting it: the peer's mail program keeps the chat
/// together, and nobody reads the same text twice.
///
/// `forwarded_files` are the files of the message `forward_of` names, after
/// the user's own.
///
/// `Validation` if it would not go out from or to the address the user saw
/// (`request.from`, `request.to`), both `reply_to` and `forward_of` are set, they name a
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
    let place = place(store, request, conversation).await?;
    let to = peer(store, request, conversation, place.latest.as_ref()).await?;
    // A forward to another address of the user's own goes to "Notes to self".
    let shown = request.to.clone().map(|to| account.chat_with(to));
    if shown.is_some() && shown.as_ref() != to.as_ref().map(|to| &to.address) {
        return Err(CoreError::Validation(
            "the address to write to is not in this chat any more".into(),
        ));
    }
    let latest = place.latest.as_ref();
    let to = addressees(to.as_ref(), account, latest, &request.bcc)?;
    if let Some(original) = &place.forwarded {
        check_forward(original, request, forwarded_files.len())?;
    }
    let from = place.sender(account, request);
    if request.from.as_ref().is_some_and(|shown| *shown != from) {
        return Err(CoreError::Validation(
            "the address to write from is not the user's any more".into(),
        ));
    }
    let signature = match request.unsigned {
        true => None,
        false => signature(store, request, conversation, account).await?,
    };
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
        message_id: new_message_id(&from),
        from: Mailbox::new(from, account.display_name.clone()),
        to: to.to,
        cc: to.cc,
        bcc: to.bcc,
        date: now,
        subject: place.subject,
        body_text: request.body_text.clone(),
        reaction: None,
        signature,
        composition: place.composition,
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

/// Whom a message in the direct `conversation` goes to when it answers
/// `latest`: the person may have several addresses. `None` for a thread.
async fn peer(
    store: &dyn Store,
    request: &SendRequest,
    conversation: &Conversation,
    latest: Option<&Message>,
) -> CoreResult<Option<Mailbox>> {
    let Some(main) = conversation.key.peer() else {
        return Ok(None);
    };
    let person = addresses_of(&store.joined_addresses().await?, main);
    let address = receiver(&person, latest, request.to.as_ref());
    Ok(address.map(|address| Mailbox::new(address, conversation.title.clone())))
}

/// Whom a message goes to when it answers `latest`: `peer`, or everybody in
/// the thread.
fn addressees(
    peer: Option<&Mailbox>,
    account: &Account,
    latest: Option<&Message>,
    bcc: &[Mailbox],
) -> CoreResult<Recipients> {
    recipients(peer, latest, &account.own_addresses(), bcc)
        .ok_or_else(|| CoreError::Validation("the thread has no messages".into()))
}

/// How a message goes out: what the composer shows before the user presses
/// *Send*.
pub(super) struct Shown {
    /// Where it is written.
    pub conversation: Conversation,
    /// Who writes.
    pub account: Account,
    /// The address it goes out from.
    pub from: EmailAddress,
    /// The address of the person it goes to; `None` in a thread.
    pub to: Option<EmailAddress>,
    /// Whom it goes to.
    pub recipients: Recipients,
    /// The signature it gets unless the user takes it off.
    pub signature: Option<String>,
}

/// How [`outgoing`] would send `request`.
pub(super) async fn shown(store: &dyn Store, request: &SendRequest) -> CoreResult<Shown> {
    let conversation = store.conversation(request.conversation).await?;
    let account = store.account(conversation.account_id).await?;
    let place = place(store, request, &conversation).await?;
    let to = peer(store, request, &conversation, place.latest.as_ref()).await?;
    Ok(Shown {
        from: place.sender(&account, request),
        recipients: addressees(to.as_ref(), &account, place.latest.as_ref(), &request.bcc)?,
        to: to.map(|to| to.address),
        signature: signature(store, request, &conversation, &account).await?,
        conversation,
        account,
    })
}

/// The signature of a message: it goes under the first one the user writes in
/// a conversation, so that a chat does not repeat it. Neither a forward nor a
/// note to self needs one.
async fn signature(
    store: &dyn Store,
    request: &SendRequest,
    conversation: &Conversation,
    account: &Account,
) -> CoreResult<Option<String>> {
    let peer = conversation.key.peer();
    let to_self = peer.is_some_and(|peer| account.is_own(peer));
    if to_self || request.forward_of.is_some() || account.signature.is_none() {
        return Ok(None);
    }
    let is_first = !store.has_outgoing(conversation.id).await?;
    Ok(account.signature.clone().filter(|_| is_first))
}

/// Where a message stands among the others.
struct Place {
    composition: Composition,
    subject: Option<String>,
    /// The message its recipients are taken from.
    latest: Option<Message>,
    /// The message it forwards.
    forwarded: Option<Message>,
}

impl Place {
    /// The address it goes out from. A forward goes from where the forwarded
    /// message came to, not from the one used with its new reader.
    fn sender(&self, account: &Account, request: &SendRequest) -> EmailAddress {
        let answered = self.forwarded.as_ref().or(self.latest.as_ref());
        sender(account, answered, request.from.as_ref())
    }
}

async fn place(
    store: &dyn Store,
    request: &SendRequest,
    conversation: &Conversation,
) -> CoreResult<Place> {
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
            Ok(Place {
                composition: Composition::reply_to(&original, request.encrypted),
                subject: subject_after(&original, request),
                latest: Some(original),
                forwarded: None,
            })
        }
        (None, Some(id)) => {
            let original = store.message(id).await?;
            if original.account_id != conversation.account_id {
                return Err(CoreError::Validation(
                    "the forwarded message is in another account".into(),
                ));
            }
            Ok(Place {
                composition: Composition::forward(&original),
                subject: Some(forward_subject(original.subject.as_deref())),
                latest: latest(store, conversation.id).await?,
                forwarded: Some(original),
            })
        }
        (None, None) => {
            let latest = latest(store, conversation.id).await?;
            let (composition, subject) = match (&conversation.key, &latest) {
                (ConversationKey::Thread { .. }, Some(newest)) => (
                    Composition::reply_to(newest, request.encrypted),
                    subject_after(newest, request),
                ),
                (ConversationKey::Direct { .. }, Some(newest)) => (
                    Composition::continuation_of(newest),
                    continued_subject(newest, request),
                ),
                (_, None) => (Composition::New, opening_subject(&request.body_text)),
            };
            Ok(Place {
                composition,
                subject,
                latest,
                forwarded: None,
            })
        }
    }
}

/// How many messages [`latest`] reads at once: more than one only when
/// several wait to be sent.
const LOOK_BACK: u32 = 10;

/// The subject of a reply to `original`. The one of an encrypted message was
/// hidden too, so it is kept as the text is.
fn subject_after(original: &Message, request: &SendRequest) -> Option<String> {
    if original.may_be_quoted(request.encrypted) {
        Some(reply_subject(original.subject.as_deref()))
    } else {
        opening_subject(&request.body_text)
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
