//! The files of a message on its way out (P13, ADR 0004): how much of each
//! is sent, and whether the send can still be stopped.

use std::collections::HashMap;

use pulse_core::OutboxJobId;
use pulse_core::model::OutboxState;
use pulse_core::views::MessageView;

use crate::i18n::Strings;
use crate::view::format::file_size_of;
use crate::view::timeline::{BubbleView, TimelineItem};

/// How much of a message is sent, as the core's `OutboxProgress` events
/// say (shown as they come, like an account's removal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// Bytes sent.
    pub sent: u64,
    /// The size of the message. Equal to `sent`: too late to stop.
    pub total: u64,
}

/// The sends in progress.
pub type Uploads = HashMap<OutboxJobId, Sent>;

/// A file whose message is not sent yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadView {
    /// The send.
    pub job: OutboxJobId,
    /// How much of the file is sent, in percent; `None` while the message
    /// waits for its turn or for the network.
    pub percent: Option<u8>,
    /// Whether the send can still be stopped.
    pub stoppable: bool,
}

/// Puts the progress of `uploads` on the files of `items`, the bubbles of
/// `messages`.
pub fn fill(items: &mut [TimelineItem], messages: &[MessageView], uploads: &Uploads, s: &Strings) {
    for view in messages {
        let Some(job) = &view.outbox else { continue };
        let sent = match job.state {
            OutboxState::Queued => None,
            OutboxState::Sending => Some(
                uploads
                    .get(&job.id)
                    .copied()
                    .unwrap_or(Sent { sent: 0, total: 1 }),
            ),
            OutboxState::Accepted | OutboxState::Failed | OutboxState::Uncertain => continue,
        };
        let bubble = items.iter_mut().find_map(|item| match item {
            TimelineItem::Message(bubble) if bubble.id == view.message.id => Some(bubble),
            _ => None,
        });
        if let Some(bubble) = bubble {
            let sizes = view.message.attachments.iter().map(|file| file.meta.size);
            fill_bubble(bubble, &sizes.collect::<Vec<_>>(), job.id, sent, s);
        }
    }
}

/// The files leave one after another, so each gets its own share of what
/// is sent.
fn fill_bubble(
    bubble: &mut BubbleView,
    sizes: &[u64],
    job: OutboxJobId,
    sent: Option<Sent>,
    s: &Strings,
) {
    let all: u64 = sizes.iter().sum();
    let mut left = sent.map_or(0, |sent| share(all, sent.sent, sent.total));
    for (file, size) in bubble.files.iter_mut().zip(sizes) {
        let done = left.min(*size);
        left -= done;
        file.upload = Some(UploadView {
            job,
            percent: sent.map(|_| u8::try_from(share(100, done, *size)).unwrap_or(100)),
            stoppable: sent.is_none_or(|sent| sent.sent < sent.total),
        });
        if sent.is_some() {
            file.size = file_size_of(done, *size, s);
        }
    }
}

/// `whole` × `part` / `of`, rounded down; the whole if `of` is 0.
fn share(whole: u64, part: u64, of: u64) -> u64 {
    if part >= of {
        return whole;
    }
    let share = u128::from(whole) * u128::from(part) / u128::from(of);
    u64::try_from(share).unwrap_or(whole)
}

#[cfg(test)]
#[path = "uploads_tests.rs"]
mod tests;
