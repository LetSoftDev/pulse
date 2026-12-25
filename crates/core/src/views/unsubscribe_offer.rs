//! What a newsletter offers to a reader who wants to leave it (ADR 0020).

use std::fmt;

use crate::model::UnsubscribeLink;
use crate::{MessageId, Timestamp};

/// How to unsubscribe, and by which message: one address may send several
/// newsletters, so the question names the message.
///
/// `Debug` leaves the subject out; the link redacts itself.
#[derive(Clone, PartialEq, Eq)]
pub struct UnsubscribeOffer {
    /// The message the offer comes from; without an offer, the newest one
    /// received (its text may hold a link).
    pub message: MessageId,
    /// Its subject.
    pub subject: Option<String>,
    /// Its date.
    pub date: Timestamp,
    /// What the user can do.
    pub way: UnsubscribeWay,
}

/// What the user can do to leave a newsletter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnsubscribeWay {
    /// Pulse can ask the sender itself
    /// ([`Pulse::unsubscribe`](crate::facade::Pulse::unsubscribe)). The
    /// same address opens as a page in the browser.
    OneClick(UnsubscribeLink),
    /// A page to open in the browser.
    Page(UnsubscribeLink),
    /// Nothing Pulse can use: only an address to write to, no address, or
    /// one Pulse does not contact.
    NotOffered,
}

impl fmt::Debug for UnsubscribeOffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnsubscribeOffer")
            .field("message", &self.message)
            .field("way", &self.way)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_the_subject_and_the_link() {
        let offer = UnsubscribeOffer {
            message: MessageId::new(),
            subject: Some("Budget for Anna".into()),
            date: Timestamp::from_millis(1),
            way: UnsubscribeWay::OneClick(UnsubscribeLink {
                url: "https://news.shop.example/u?code=17".into(),
                host: "news.shop.example".into(),
            }),
        };
        let shown = format!("{offer:?}");
        assert!(shown.contains("OneClick"), "{shown}");
        for hidden in ["Budget", "shop", "code"] {
            assert!(!shown.contains(hidden), "{shown}");
        }
    }
}
