//! The emoji people put on a message (ADR 0038).

use pulse_core::OutboxJobId;
use pulse_core::model::PeopleBook;
use pulse_core::views::{MessageView, ReactionView};

use crate::i18n::Strings;
use crate::view::timeline::{SendProblem, TimelineItem, failure_reason, may_undo, send_problem};

/// The emoji offered for a message. People who use other ones are read just
/// the same.
const OFFERED: [&str; 6] = ["👍", "❤️", "😂", "🎉", "😮", "🙏"];

/// The reactions on a bubble, and those the user may add. No `Debug`: it
/// holds names.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Reactions {
    /// What was put on it, the first one first.
    pub chips: Vec<ReactionChip>,
    /// The user's own that did not go out yet.
    pub sends: Vec<ReactionSend>,
    /// What the menu of the message offers; empty if nothing may be put on it.
    pub offered: Vec<OfferedEmoji>,
}

/// One emoji and who put it.
#[derive(Clone, PartialEq, Eq)]
pub struct ReactionChip {
    /// The emoji.
    pub emoji: String,
    /// How many people, when it is more than one.
    pub count: Option<usize>,
    /// Their names: "Anna, You".
    pub who: String,
    /// Whether the user is one of them.
    pub own: bool,
}

/// A reaction of the user on its way.
#[derive(Clone, PartialEq, Eq)]
pub struct ReactionSend {
    /// The emoji.
    pub emoji: String,
    /// What can be done about it.
    pub state: ReactionSendState,
}

/// What can be done about a reaction on its way.
#[derive(Clone, PartialEq, Eq)]
pub enum ReactionSendState {
    /// *Undo*: sending has not begun.
    Undo(OutboxJobId),
    /// It did not go out, or nobody knows, and why.
    Problem(SendProblem, Option<String>),
}

/// An emoji in the menu of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedEmoji {
    /// The emoji.
    pub emoji: &'static str,
    /// The user put it already.
    pub put: bool,
}

/// Puts the reactions to `messages` on their bubbles, with the names of the
/// `book`. In a `thread` the address stands beside each name: a name can be
/// made up.
pub fn fill(
    items: &mut [TimelineItem],
    messages: &[MessageView],
    book: &PeopleBook,
    thread: bool,
    s: &Strings,
) {
    for item in items {
        if let TimelineItem::Message(bubble) = item
            && let Some(view) = messages.iter().find(|view| view.message.id == bubble.id)
        {
            bubble.reactions = reactions(view, book, thread, s);
        }
    }
}

/// Takes the offer off every bubble: nothing goes to a blocked person.
pub fn without_offer(items: &mut [TimelineItem]) {
    for item in items {
        if let TimelineItem::Message(bubble) = item {
            bubble.reactions.offered.clear();
        }
    }
}

fn reactions(view: &MessageView, book: &PeopleBook, thread: bool, s: &Strings) -> Reactions {
    let own = view.reactions.iter().filter(|put| put.own);
    Reactions {
        chips: chips(&view.reactions, book, thread, s),
        sends: own.filter_map(|put| on_its_way(put, s)).collect(),
        offered: match view.can_react {
            true => offered_for(&view.reactions),
            false => Vec::new(),
        },
    }
}

/// The emoji to offer for a message with the reactions `put`.
#[must_use]
pub fn offered_for(put: &[ReactionView]) -> Vec<OfferedEmoji> {
    let own = |emoji: &str| put.iter().any(|put| put.own && put.emoji == emoji);
    let offered = OFFERED.into_iter().map(|emoji| OfferedEmoji {
        emoji,
        put: own(emoji),
    });
    offered.collect()
}

fn chips(put: &[ReactionView], book: &PeopleBook, thread: bool, s: &Strings) -> Vec<ReactionChip> {
    let mut chips: Vec<ReactionChip> = Vec::new();
    for reaction in put {
        let address = reaction.from.address.as_str();
        let name = match book.display_name(&reaction.from) {
            _ if reaction.own => s.you.to_owned(),
            name if thread && name != address => format!("{name} ({address})"),
            name => name.to_owned(),
        };
        match chips.iter_mut().find(|chip| chip.emoji == reaction.emoji) {
            Some(chip) => {
                chip.count = Some(chip.count.unwrap_or(1) + 1);
                chip.who = format!("{}, {name}", chip.who);
                chip.own |= reaction.own;
            }
            None => chips.push(ReactionChip {
                emoji: reaction.emoji.clone(),
                count: None,
                who: name,
                own: reaction.own,
            }),
        }
    }
    chips
}

fn on_its_way(put: &ReactionView, s: &Strings) -> Option<ReactionSend> {
    let job = put.outbox.as_ref()?;
    let state = match send_problem(job) {
        Some(problem) => ReactionSendState::Problem(problem, failure_reason(job, s)),
        None if may_undo(job) => ReactionSendState::Undo(job.id),
        None => return None,
    };
    Some(ReactionSend {
        emoji: put.emoji.clone(),
        state,
    })
}

#[cfg(test)]
mod tests {
    use pulse_core::Mailbox;
    use pulse_core::model::{OutboxJob, OutboxState};

    use super::*;
    use crate::i18n::EN;
    use crate::preview::address_book::book;
    use crate::preview::fixtures::{NOW, address, at, message, put, with_job, zone};
    use crate::view::timeline::build;

    fn job(state: OutboxState) -> Option<OutboxJob> {
        with_job(message("r@x.example", "👍", at(0, 9, 0), true), state).outbox
    }

    #[test]
    fn people_with_the_same_emoji_share_a_chip() {
        let mut view = message("m@x.example", "Friday?", at(0, 9, 0), false);
        let mut ben = put("👍", false);
        ben.from = Mailbox::new(address("ben@pulse.example"), None);
        view.reactions = vec![put("👍", false), put("🎉", true), ben, put("👍", true)];
        let shown = |book: &PeopleBook| {
            let chips = reactions(&view, book, false, &EN).chips.into_iter();
            chips
                .map(|chip| (chip.emoji, chip.count, chip.who, chip.own))
                .collect::<Vec<_>>()
        };
        let chip = |emoji: &str, count, who: &str| (emoji.to_owned(), count, who.to_owned(), true);
        let party = chip("🎉", None, "You");
        let thumbs = chip("👍", Some(3), "Mum, ben@pulse.example, You");
        assert_eq!(shown(&book()), [thumbs, party.clone()]);
        let thumbs = chip("👍", Some(3), "Anna, ben@pulse.example, You");
        assert_eq!(shown(&PeopleBook::default()), [thumbs, party]);
    }

    /// Anybody can call themselves Anna, or "You".
    #[test]
    fn in_a_thread_the_address_is_there() {
        let mut view = message("m@x.example", "Shall I pay?", at(0, 9, 0), false);
        let from = |address_of: &str, name: &str| ReactionView {
            from: Mailbox::new(address(address_of), Some(name.into())),
            ..put("👍", false)
        };
        view.reactions = vec![
            from("anna@pulse.example", "Anna"),
            from("anna@other.example", "Anna"),
            from("x@other.example", "You"),
            put("👍", true),
        ];
        let chips = reactions(&view, &PeopleBook::default(), true, &EN).chips;
        assert_eq!(
            chips[0].who,
            "Anna (anna@pulse.example), Anna (anna@other.example), You (x@other.example), You"
        );
    }

    #[test]
    fn a_blocked_chat_offers_nothing() {
        let mut view = message("m@x.example", "Friday?", at(0, 9, 0), false);
        view.can_react = true;
        view.reactions = vec![put("👍", false)];
        let messages = [view];
        let mut items = build(&messages, None, NOW, &zone(), &EN);
        fill(&mut items, &messages, &PeopleBook::default(), false, &EN);
        let state = |items: &[TimelineItem]| {
            let bubble = items.iter().find_map(|item| match item {
                TimelineItem::Message(bubble) => Some(bubble),
                _ => None,
            });
            let reactions = &bubble.unwrap().reactions;
            (reactions.chips.len(), reactions.offered.len())
        };
        assert_eq!(state(&items), (1, OFFERED.len()));
        without_offer(&mut items);
        assert_eq!(state(&items), (1, 0));
    }

    #[test]
    fn what_was_put_is_not_offered_again() {
        let mut view = message("m@x.example", "Friday?", at(0, 9, 0), false);
        view.reactions = vec![put("👍", true), put("❤️", false)];
        assert_eq!(reactions(&view, &book(), false, &EN).offered, []);
        view.can_react = true;
        let offered = reactions(&view, &book(), false, &EN).offered;
        assert_eq!(offered.len(), OFFERED.len());
        let taken: Vec<_> = offered.iter().filter(|one| one.put).collect();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].emoji, "👍");
        assert!(OFFERED.into_iter().all(pulse_core::rules::is_emoji));
    }

    #[test]
    fn the_users_own_says_how_far_it_got() {
        let state = |state| {
            let mut view = message("m@x.example", "Friday?", at(0, 9, 0), false);
            let mut own = put("👍", true);
            own.outbox = job(state);
            view.reactions = vec![own];
            let sends = reactions(&view, &book(), false, &EN).sends;
            sends.into_iter().next().map(|send| send.state)
        };
        assert!(matches!(
            state(OutboxState::Queued),
            Some(ReactionSendState::Undo(_))
        ));
        assert!(state(OutboxState::Sending).is_none());
        assert!(matches!(
            state(OutboxState::Failed),
            Some(ReactionSendState::Problem(SendProblem::Failed(_), _))
        ));
        assert!(matches!(
            state(OutboxState::Uncertain),
            Some(ReactionSendState::Problem(SendProblem::Uncertain(_), None))
        ));
    }
}
