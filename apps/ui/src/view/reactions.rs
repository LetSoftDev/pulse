//! The emoji people put on a message (ADR 0038).

use pulse_core::model::{OutboxJob, OutboxState, PeopleBook};
use pulse_core::views::{MessageView, ReactionView};
use pulse_core::{OutboxJobId, Timestamp};

use crate::i18n::{Language, Strings};
use crate::view::emoji::name_of;
use crate::view::timeline::{
    SendProblem, TimelineItem, failure_reason, may_undo, send_problem, waits,
};

/// The reactions on a bubble. No `Debug`: it holds names.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Reactions {
    /// What was put on it, the first one first.
    pub chips: Vec<ReactionChip>,
    /// Those of the user that did not go out, or nobody knows, and why.
    pub problems: Vec<(SendProblem, Option<String>)>,
    /// Whether the user may put one on it.
    pub open: bool,
}

/// One emoji and who put it.
#[derive(Clone, PartialEq, Eq)]
pub struct ReactionChip {
    /// The emoji.
    pub emoji: String,
    /// How many people, when it is more than one.
    pub count: Option<usize>,
    /// What it is and whose: "Thumbs up: Anna, You".
    pub label: String,
    /// How far the user's own got; `None` if none of these is theirs.
    pub own: Option<OwnReaction>,
}

/// How far a reaction of the user got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnReaction {
    /// Others may have it: there is no taking it back.
    Sent,
    /// On its way; with the job, while it can still be stopped.
    Sending(Option<OutboxJobId>),
    /// It did not go out.
    Failed(OutboxJobId),
    /// Nobody knows whether others have it.
    Uncertain,
}

/// What a click on an emoji asks for.
#[derive(Clone, PartialEq, Eq)]
pub enum ReactionTap {
    /// To put it on the message.
    Put(String),
    /// To take the user's own off, before anybody has it.
    TakeOff(OutboxJobId),
}

impl Reactions {
    /// Whether the user put `emoji` on it.
    #[must_use]
    pub fn is_own(&self, emoji: &str) -> bool {
        self.own(emoji).is_some()
    }

    /// What a click on `emoji` does; `None` if nothing.
    #[must_use]
    pub fn tap(&self, emoji: &str) -> Option<ReactionTap> {
        match self.own(emoji) {
            Some(OwnReaction::Sending(Some(job)) | OwnReaction::Failed(job)) => {
                Some(ReactionTap::TakeOff(job))
            }
            Some(OwnReaction::Sent | OwnReaction::Sending(None) | OwnReaction::Uncertain) => None,
            None => self.open.then(|| ReactionTap::Put(emoji.to_owned())),
        }
    }

    fn own(&self, emoji: &str) -> Option<OwnReaction> {
        self.chips.iter().find(|chip| chip.emoji == emoji)?.own
    }
}

/// How the reactions to messages are written.
#[derive(Clone, Copy)]
pub struct Wording<'a> {
    /// The names of the address book.
    pub book: &'a PeopleBook,
    /// In a thread the address stands beside each name: a name can be made up.
    pub thread: bool,
    /// The language of the emoji's names.
    pub language: Language,
}

/// Puts the reactions to `messages` on their bubbles.
pub fn fill(items: &mut [TimelineItem], messages: &[MessageView], wording: Wording<'_>) {
    let s = wording.language.strings();
    for item in items {
        if let TimelineItem::Message(bubble) = item
            && let Some(view) = messages.iter().find(|view| view.message.id == bubble.id)
        {
            bubble.reactions = reactions(view, wording);
            let jobs = view.reactions.iter().filter_map(|put| put.outbox.as_ref());
            // Beside the status of the user's own message it would seem to be that.
            if !bubble.outgoing
                && let Some(status) = jobs.filter_map(|job| on_its_way(job, s)).next()
            {
                bubble.time_line = format!("{}, {status}", bubble.time_line);
            }
        }
    }
}

/// Nothing goes to a blocked person.
pub fn close(items: &mut [TimelineItem]) {
    for item in items {
        if let TimelineItem::Message(bubble) = item {
            bubble.reactions.open = false;
        }
    }
}

/// The reactions on the message `id`.
#[must_use]
pub fn on_message(items: &[TimelineItem], id: pulse_core::MessageId) -> Option<&Reactions> {
    items.iter().find_map(|item| match item {
        TimelineItem::Message(bubble) if bubble.id == id => Some(&bubble.reactions),
        _ => None,
    })
}

/// A reaction of the user that waits so that they can take it back.
#[derive(Clone, PartialEq, Eq)]
pub struct HeldReaction {
    /// The emoji.
    pub emoji: String,
    /// Its job.
    pub job: OutboxJobId,
    /// When it goes.
    pub until: Timestamp,
}

impl HeldReaction {
    /// The one put last on any of `messages`.
    #[must_use]
    pub fn latest(messages: &[MessageView], now: Timestamp) -> Option<Self> {
        let put = messages.iter().flat_map(|view| &view.reactions);
        let held = put.filter_map(|put| {
            let job = put.outbox.as_ref().filter(|job| job.is_held(now))?;
            Some(Self {
                emoji: put.emoji.clone(),
                job: job.id,
                until: job.next_attempt_at?,
            })
        });
        held.max_by_key(|held| held.until)
    }

    /// The seconds left at `now`, begun ones too; `None` once it goes.
    #[must_use]
    pub fn seconds_left(&self, now: Timestamp) -> Option<i64> {
        let left = self.until.as_millis() - now.as_millis();
        (left > 0).then(|| (left + 999) / 1_000)
    }
}

fn reactions(view: &MessageView, wording: Wording<'_>) -> Reactions {
    let s = wording.language.strings();
    let jobs = view.reactions.iter().filter_map(|put| put.outbox.as_ref());
    let problem = |job| Some((send_problem(job)?, failure_reason(job, s)));
    Reactions {
        chips: chips(&view.reactions, wording),
        problems: jobs.filter_map(problem).collect(),
        open: view.can_react,
    }
}

fn chips(put: &[ReactionView], wording: Wording<'_>) -> Vec<ReactionChip> {
    let s = wording.language.strings();
    let mut chips: Vec<ReactionChip> = Vec::new();
    for reaction in put {
        let address = reaction.from.address.as_str();
        let name = match wording.book.display_name(&reaction.from) {
            _ if reaction.own => s.you.to_owned(),
            name if wording.thread && name != address => format!("{name} ({address})"),
            name => name.to_owned(),
        };
        match chips.iter_mut().find(|chip| chip.emoji == reaction.emoji) {
            Some(chip) => {
                chip.count = Some(chip.count.unwrap_or(1) + 1);
                chip.label = format!("{}, {name}", chip.label);
            }
            None => chips.push(ReactionChip {
                emoji: reaction.emoji.clone(),
                count: None,
                label: format!("{}: {name}", name_of(&reaction.emoji, wording.language)),
                own: None,
            }),
        }
    }
    for chip in &mut chips {
        let mut own_ones = put.iter().filter(|put| put.own);
        if let Some(mine) = own_ones.find(|put| put.emoji == chip.emoji) {
            chip.own = Some(own(mine));
            chip.label = format!("{}. {}", chip.label, state_of(mine, s));
        }
    }
    chips
}

/// How far the user's own got, in words.
fn state_of(put: &ReactionView, s: &'static Strings) -> &'static str {
    let Some(job) = &put.outbox else {
        return s.reaction_stays;
    };
    on_its_way(job, s).unwrap_or(match job.state {
        OutboxState::Failed => s.reaction_failed,
        OutboxState::Uncertain => s.reaction_uncertain,
        _ => s.reaction_stays,
    })
}

fn on_its_way(job: &OutboxJob, s: &'static Strings) -> Option<&'static str> {
    match job.state {
        OutboxState::Queued if waits(job) => Some(s.status_waiting),
        OutboxState::Queued | OutboxState::Sending => Some(s.status_sending),
        _ => None,
    }
}

fn own(put: &ReactionView) -> OwnReaction {
    let Some(job) = &put.outbox else {
        return OwnReaction::Sent;
    };
    match job.state {
        OutboxState::Queued | OutboxState::Sending => {
            OwnReaction::Sending(may_undo(job).then_some(job.id))
        }
        OutboxState::Failed => OwnReaction::Failed(job.id),
        OutboxState::Accepted => OwnReaction::Sent,
        OutboxState::Uncertain => OwnReaction::Uncertain,
    }
}

#[cfg(test)]
#[path = "reactions_tests.rs"]
mod tests;
