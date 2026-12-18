//! Message builders for the view tests.

use pulse_core::Timestamp;
use pulse_core::views::MessageView;

use crate::preview::fixtures;

/// A read message from Anna (or the user, when `outgoing`) with
/// `Message-ID` `header`, two lines of text, dated `date`.
pub fn message(header: &str, date: Timestamp, outgoing: bool) -> MessageView {
    fixtures::message(
        header,
        &format!("Text of {header}\nsecond line"),
        date,
        outgoing,
    )
}
