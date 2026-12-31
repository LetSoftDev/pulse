//! The conversation as a list of day separators, the *New* marker and
//! bubbles (P10).

use std::collections::HashMap;

use jiff::tz::TimeZone;
use pulse_core::model::{
    Direction, Encryption, Message, MessageStatus, OutboxJob, OutboxState, PeopleBook,
};
use pulse_core::views::{MessageView, preview_of};
use pulse_core::{AttachmentId, MessageId, OutboxJobId, Timestamp};

use crate::i18n::Strings;
use crate::view::authors::AuthorView;
use crate::view::blocked::BlockOffer;
use crate::view::encryption::{EncryptionView, encryption_view};
use crate::view::files::{opens_safely, type_badge};
use crate::view::format::{bubble_time, day_label, file_size, local, moment};
use crate::view::forward::{self, ForwardView};
use crate::view::meetings::MeetingView;
use crate::view::photos::PhotoState;
use crate::view::reactions::Reactions;
use crate::view::uploads::UploadView;

/// One line of the timeline.
#[derive(Clone, PartialEq, Eq)]
pub enum TimelineItem {
    /// A day separator.
    Day(String),
    /// The *New* marker, before the first unread message.
    New,
    /// What the messages from here on are about
    /// ([`subjects::fill`](crate::view::subjects::fill)).
    Subject(String),
    /// Which address of the person the messages from here on are from or to
    /// ([`addresses::fill`](crate::view::addresses::fill)).
    Address(String),
    /// A message.
    Message(Box<BubbleView>),
}

/// A message as a bubble. No `Debug`: it holds mail text.
#[derive(Clone, PartialEq, Eq)]
pub struct BubbleView {
    /// The message.
    pub id: MessageId,
    /// Sent by the user (accent bubble on the right).
    pub outgoing: bool,
    /// Who wrote it, in a thread ([`authors::fill`](crate::view::authors::fill)).
    pub author: Option<AuthorView>,
    /// The new text of the message: what the sender typed above a
    /// forward, when it holds one.
    pub text: String,
    /// The sign-in code in it, to be copied ([`codes::fill`](crate::view::codes::fill)).
    pub code: Option<String>,
    /// The line under the bubble: `14:31`, or `14:31, sent` for the user's
    /// messages, or when one goes out.
    pub time_line: String,
    /// How far it got: a message on its way and one sent have an icon next
    /// to the line.
    pub status: MessageStatus,
    /// The send that can still be taken back: it has not begun, and no
    /// earlier one may have got through.
    pub cancel: Option<OutboxJobId>,
    /// That it was encrypted, and how reading it went.
    pub encryption: Option<EncryptionView>,
    /// The message this one replies to, when it is on the page.
    pub quote: Option<QuoteView>,
    /// The mail quoted under the text, when nothing else shows it: the
    /// quoted message is not on the page (`quote` is `None`), or the
    /// message has no text of its own.
    pub quoted_text: Option<String>,
    /// The message this one forwards inline, as a card (P12). Boxed:
    /// forwards are rare, and every timeline item would carry its size.
    pub forwarded: Option<Box<ForwardView>>,
    /// The attachments, but for those that show as `meetings`.
    pub files: Vec<FileView>,
    /// The meetings it invites to ([`meetings::fill`](crate::view::meetings::fill)).
    pub meetings: Vec<MeetingView>,
    /// A send that needs the user.
    pub problem: Option<SendProblem>,
    /// Why it failed: the mail server's own words, or that its time passed.
    pub problem_reason: Option<String>,
    /// The emoji on it, and those to put on it
    /// ([`reactions::fill`](crate::view::reactions::fill)).
    pub reactions: Reactions,
    /// It is an emoji on a message that is not in this chat.
    pub is_reaction: bool,
    /// Whether *Reply* is offered (not while the message is unsent, nor to
    /// a blocked person).
    pub can_reply: bool,
    /// Whether it has the user's star; `None` if none is offered: the
    /// message is unsent, or a reaction, which no search finds.
    pub star: Option<bool>,
    /// Whether *Delete from server* is offered (not while the message is
    /// unsent: it is not on the server).
    pub can_delete: bool,
    /// *Block sender…* or *Unblock sender*, in a thread
    /// ([`authors::fill`](crate::view::authors::fill)).
    pub block: Option<BlockOffer>,
    /// Whether *Forward* is offered too: there is nothing to forward of a
    /// message that could not be read.
    pub can_forward: bool,
}

/// The quoted message above a reply (P12).
#[derive(Clone, PartialEq, Eq)]
pub struct QuoteView {
    /// Who wrote it: *You*, or the sender's name or address.
    pub author: String,
    /// Its first line.
    pub text: String,
}

/// An attachment on a bubble.
#[derive(Clone, PartialEq, Eq)]
pub struct FileView {
    /// The attachment.
    pub id: AttachmentId,
    /// Its (sanitized) file name.
    pub name: String,
    /// Its size, formatted.
    pub size: String,
    /// The type badge.
    pub badge: String,
    /// Whether *Open* is offered (documents and media only).
    pub opens: bool,
    /// Its picture, when it is a photo.
    pub photo: PhotoState,
    /// Its way out, while the message is not sent.
    pub upload: Option<UploadView>,
}

/// A send that did not go through (spec §5 wording).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendProblem {
    /// *Not sent · Try again · Edit*.
    Failed(OutboxJobId),
    /// *Status unknown · Send again · It arrived*: the mail may have arrived.
    Uncertain(OutboxJobId),
}

/// Puts `lines` into `items`, each over the message it is for.
pub(super) fn insert_over(
    items: &mut Vec<TimelineItem>,
    mut lines: HashMap<MessageId, TimelineItem>,
) {
    if lines.is_empty() {
        return;
    }
    let bubbles = std::mem::take(items);
    for item in bubbles {
        if let TimelineItem::Message(bubble) = &item
            && let Some(line) = lines.remove(&bubble.id)
        {
            items.push(line);
        }
        items.push(item);
    }
}

/// The timeline of `messages` (oldest first), with the *New* marker before
/// `new_from`.
#[must_use]
pub fn build(
    messages: &[MessageView],
    new_from: Option<MessageId>,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> Vec<TimelineItem> {
    let today = local(now, tz).date();
    let mut items = Vec::with_capacity(messages.len() + 4);
    let mut last_day = None;
    for view in messages {
        let day = local(view.message.date, tz).date();
        if last_day != Some(day) {
            items.push(TimelineItem::Day(day_label(day, today, s)));
            last_day = Some(day);
        }
        if new_from == Some(view.message.id) {
            items.push(TimelineItem::New);
        }
        items.push(TimelineItem::Message(Box::new(bubble(
            view, messages, now, tz, s,
        ))));
    }
    items
}

/// The first incoming message not yet read: where *New* goes when the
/// conversation is opened. A reaction is nothing to read.
#[must_use]
pub fn first_unread(messages: &[MessageView]) -> Option<MessageId> {
    messages
        .iter()
        .find(|view| view.message.is_unread())
        .map(|view| view.message.id)
}

/// The status the user sees: the outbox job's while there is one.
#[must_use]
pub fn status_of(view: &MessageView) -> MessageStatus {
    view.outbox
        .as_ref()
        .map_or(view.message.status, OutboxJob::message_status)
}

fn bubble(
    view: &MessageView,
    page: &[MessageView],
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> BubbleView {
    let message = &view.message;
    let outgoing = message.direction == Direction::Outgoing;
    let status = status_of(view);
    let time = bubble_time(message.date, tz);
    let goes_out = view.outbox.as_ref().and_then(|job| job.waits_until(now));
    let goes_out = goes_out.map(|at| (s.goes_out)(&moment(at, now, tz, s)));
    let time_line = match (outgoing, status) {
        (true, MessageStatus::Sending) if goes_out.is_some() => goes_out.unwrap_or_default(),
        (true, MessageStatus::Sending) if view.outbox.as_ref().is_some_and(waits) => {
            format!("{time}, {}", s.status_waiting)
        }
        (true, MessageStatus::Sending) => format!("{time}, {}", s.status_sending),
        (true, MessageStatus::Sent) => format!("{time}, {}", s.status_sent),
        _ => time,
    };
    let job = view.outbox.as_ref();
    let (text, forwarded) = forward::split(message.body_text.trim_end(), now, tz, s);
    let forwarded = forwarded.map(Box::new);
    // Those of the address book come over them (`names::fill`).
    let mail_names = PeopleBook::default();
    let quote = quoted(view, page).map(|parent| quote(parent, &mail_names, s));
    let quoted_text = message
        .quoted_text
        .as_deref()
        .map(str::trim_end)
        .filter(|quoted| !quoted.is_empty() && (quote.is_none() || text.is_empty()))
        .map(str::to_owned);
    let encryption = message
        .encryption
        .map(|encryption| encryption_view(encryption, outgoing, s));
    let on_server = matches!(status, MessageStatus::Received | MessageStatus::Sent);
    BubbleView {
        id: message.id,
        outgoing,
        author: None,
        text,
        code: None,
        time_line,
        status,
        cancel: job.filter(|job| may_undo(job)).map(|job| job.id),
        encryption,
        quote,
        quoted_text,
        forwarded,
        files: message
            .attachments
            .iter()
            .map(|file| FileView {
                id: file.id,
                name: file.meta.file_name.clone(),
                size: file_size(file.meta.size, s),
                badge: type_badge(&file.meta.file_name, s),
                opens: opens_safely(&file.meta.file_name),
                photo: if file.meta.is_photo() {
                    PhotoState::Awaited
                } else {
                    PhotoState::None
                },
                upload: None,
            })
            .collect(),
        meetings: Vec::new(),
        problem: job.and_then(send_problem),
        problem_reason: job.and_then(|job| failure_reason(job, s)),
        reactions: Reactions::default(),
        is_reaction: message.reaction.is_some(),
        can_reply: on_server,
        star: (on_server && message.reaction.is_none()).then_some(message.starred),
        can_delete: on_server,
        block: None,
        can_forward: on_server && encryption.is_none_or(EncryptionView::is_read),
    }
}

/// Whether the send of `job` can still be taken back unnoticed.
pub(super) fn may_undo(job: &OutboxJob) -> bool {
    job.state == OutboxState::Queued && !job.may_be_sent_already()
}

/// What the user has to decide about `job`, if anything.
pub(super) fn send_problem(job: &OutboxJob) -> Option<SendProblem> {
    match job.message_status() {
        MessageStatus::Failed => Some(SendProblem::Failed(job.id)),
        MessageStatus::Uncertain => Some(SendProblem::Uncertain(job.id)),
        _ => None,
    }
}

/// Why `job` failed: the mail server's own words, or what Pulse knows better.
pub(super) fn failure_reason(job: &OutboxJob, s: &Strings) -> Option<String> {
    if job.state != OutboxState::Failed {
        return None;
    }
    if job.has_missed_its_time() {
        return Some(s.send_later_missed.to_owned());
    }
    if job.was_stopped_for_key() {
        return Some(s.not_sent_key_changed.to_owned());
    }
    job.last_error.as_deref().map(s.not_sent_reason)
}

/// Whether an attempt failed and the next one is yet to come: "sending"
/// would promise too much.
pub(super) fn waits(job: &OutboxJob) -> bool {
    job.state == OutboxState::Queued && job.last_error.is_some()
}

/// The message `view` replies to, when it is on the `page`.
pub(super) fn quoted<'a>(view: &MessageView, page: &'a [MessageView]) -> Option<&'a Message> {
    let parent_header = view.message.in_reply_to.as_deref()?;
    page.iter()
        .map(|candidate| &candidate.message)
        .find(|candidate| candidate.message_id_header == parent_header)
}

/// `message` as a quote: its author, as the `book` names them, and first line, or that it could not
/// be read.
#[must_use]
pub fn quote(message: &Message, book: &PeopleBook, s: &Strings) -> QuoteView {
    QuoteView {
        author: if message.direction == Direction::Outgoing {
            s.you.to_owned()
        } else {
            book.display_name(&message.from).to_owned()
        },
        text: if message.encryption.is_none_or(Encryption::is_read) {
            preview_of(&message.body_text)
        } else {
            s.encrypted_message.to_owned()
        },
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
