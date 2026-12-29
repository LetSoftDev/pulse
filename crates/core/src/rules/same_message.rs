//! Whether mail that carries a known Message-ID is a copy of the stored
//! message. The sender chooses the id, so it proves nothing by itself: mail
//! that reuses another's id must be shown, not dropped as a duplicate.

use crate::model::{Direction, FiledMessage};
use crate::rules::fallback_message_id;
use crate::{EmailAddress, Timestamp};

/// What a store knows of the message it holds under an id.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredCopy {
    /// Incoming or outgoing.
    pub direction: Direction,
    /// The sender's address.
    pub from: EmailAddress,
    /// The date.
    pub date: Timestamp,
    /// The new text.
    pub body_text: String,
}

/// `filed` as it is to be stored next to `stored`, which has the same
/// Message-ID: `None` for a copy of it, else `filed` under an id made of its
/// content (so that its own copies are found again).
#[must_use]
pub fn apart_from(stored: &StoredCopy, filed: &FiledMessage) -> Option<FiledMessage> {
    if is_copy(stored, filed) {
        return None;
    }
    let mut apart = filed.clone();
    apart.message_id_header = fallback_message_id(&filed.incoming);
    Some(apart)
}

/// Copies differ in small ways: a server rewrites the text of what it keeps
/// in Sent, a mailing list adds a footer and may put its own address in
/// `From`, mail without a `Date` gets another one in each folder.
fn is_copy(stored: &StoredCopy, filed: &FiledMessage) -> bool {
    let mail = &filed.incoming;
    if stored.direction == Direction::Outgoing && filed.filing.direction == Direction::Outgoing {
        return true;
    }
    let same_sender = stored.from == mail.from.address;
    let same_date = seconds(stored.date) == seconds(mail.date);
    if same_sender && same_date {
        return true;
    }
    // Its text is still hidden: nothing tells that it is a copy, and dropped
    // it could never be decrypted.
    if mail.encryption.is_some_and(|state| !state.is_read()) {
        return false;
    }
    let (old, new) = (words(&stored.body_text), words(&mail.body_text));
    if same_sender {
        return old == new;
    }
    // Nothing of a contained text stays hidden, and a list only adds to it.
    // An empty one says nothing: such mail is all files.
    let both_say_something = !old.is_empty() && !new.is_empty();
    same_date && both_say_something && (old.contains(&new) || new.contains(&old))
}

/// Headers carry whole seconds.
const fn seconds(date: Timestamp) -> i64 {
    date.as_millis().div_euclid(1_000)
}

/// The text without its line breaks and spacing, which servers change.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Encryption;
    use crate::testing::fixtures::{OWNER, addr, incoming};

    const ANNA: &str = "anna@pulse.example";
    const LIST: &str = "team@lists.example";

    fn filed(from: &str, at: i64, text: &str) -> FiledMessage {
        let mut mail = incoming("id@pulse.example", from, &[OWNER], at);
        mail.body_text = text.into();
        FiledMessage::new(&[addr(OWNER)], mail)
    }

    fn stored(from: &str, at: i64, text: &str) -> StoredCopy {
        StoredCopy {
            direction: filed(from, at, text).filing.direction,
            from: addr(from),
            date: Timestamp::from_millis(at),
            body_text: text.into(),
        }
    }

    #[test]
    fn copies_are_recognised_though_servers_change_them() {
        let known = stored(ANNA, 5_000, "See you\nat ten");
        for copy in [
            filed(ANNA, 5_000, "See you\nat ten"),
            filed(ANNA, 5_400, "rewritten by the server"),
            filed(ANNA, 90_000, "See you at ten\n"),
            filed(LIST, 5_000, "See you at ten\n-- \nThe team list"),
        ] {
            assert!(
                apart_from(&known, &copy).is_none(),
                "{:?}",
                copy.incoming.date
            );
        }
        let mine = stored(OWNER, 5_000, "Sent from Pulse");
        assert!(apart_from(&mine, &filed(OWNER, 9_000, "<reformatted>")).is_none());
    }

    #[test]
    fn mail_that_only_reuses_the_id_is_kept_apart() {
        let known = stored("x@other.example", 5_000, "Nothing to see");
        let real = filed(ANNA, 9_000, "The contract is signed");
        let apart = apart_from(&known, &real).unwrap();
        assert_ne!(apart.message_id_header, real.message_id_header);
        assert_eq!(apart.incoming, real.incoming);
        assert_eq!(apart_from(&known, &real), Some(apart), "the id is stable");
        // The same sender under one id twice, as some programs do.
        let first = stored(ANNA, 5_000, "Report for Monday");
        assert!(apart_from(&first, &filed(ANNA, 9_000, "Report for Tuesday")).is_some());
        // Mail without a text of its own is not contained in any other.
        assert!(apart_from(&known, &filed(ANNA, 5_000, "")).is_some());
        // An empty mail sent ahead hides nothing.
        let empty = stored("x@other.example", 9_000, " ");
        assert!(apart_from(&empty, &real).is_some());
    }

    /// Its text is unknown, so only its sender and date can tell.
    #[test]
    fn a_locked_message_is_not_dropped() {
        let locked = |from, at| {
            let mut mail = filed(from, at, "");
            mail.incoming.encryption = Some(Encryption::NoKey);
            mail
        };
        let known = stored("x@other.example", 5_000, "Nothing to see");
        assert!(apart_from(&known, &locked(ANNA, 5_000)).is_some());
        let first = stored(ANNA, 5_000, "");
        assert!(apart_from(&first, &locked(ANNA, 9_000)).is_some());
        assert!(apart_from(&first, &locked(ANNA, 5_000)).is_none());
    }
}
