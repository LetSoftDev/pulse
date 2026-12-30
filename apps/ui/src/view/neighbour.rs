//! *Next chat* and *Previous chat*: which one that is in the list on screen.

use pulse_core::ConversationId;

/// Which neighbour of the open chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The one below it.
    Next,
    /// The one above it.
    Previous,
}

/// The chat opened last, in the list that showed it. The list is kept
/// because archiving takes the chat out of it, and the way goes on from
/// where it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    chat: ConversationId,
    list: Vec<ConversationId>,
}

impl Place {
    /// The chat.
    #[must_use]
    pub fn chat(&self) -> ConversationId {
        self.chat
    }

    /// `chat` in `list`; `None` if the list does not show it.
    #[must_use]
    pub fn new(chat: ConversationId, list: &[ConversationId]) -> Option<Self> {
        list.contains(&chat).then(|| Self {
            chat,
            list: list.to_vec(),
        })
    }
}

/// The chat to open after `step` from `place` in the list `shown`, the same
/// one as it is now; `None` at its ends. The first one without a place, or
/// if none of the chats it was among is left.
#[must_use]
pub fn neighbour(
    shown: &[ConversationId],
    place: Option<&Place>,
    step: Step,
) -> Option<ConversationId> {
    let first = shown.first().copied();
    let Some(Place { chat, list }) = place else {
        return first;
    };
    let is_shown = |id: &&ConversationId| shown.contains(id);
    if !list.iter().any(|id| shown.contains(id)) {
        return first;
    }
    let list = if shown.contains(chat) { shown } else { list };
    let at = list.iter().position(|id| id == chat)?;
    match step {
        Step::Next => list[at + 1..].iter().find(is_shown),
        Step::Previous => list[..at].iter().rev().find(is_shown),
    }
    .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chats<const N: usize>() -> [ConversationId; N] {
        std::array::from_fn(|_| ConversationId::new())
    }

    fn both(shown: &[ConversationId], place: Option<&Place>) -> [Option<ConversationId>; 2] {
        [Step::Previous, Step::Next].map(|step| neighbour(shown, place, step))
    }

    #[test]
    fn it_moves_by_one_and_stops_at_the_ends() {
        let list @ [a, b, c] = chats();
        let at = |chat| Place::new(chat, &list);
        assert_eq!(both(&list, at(b).as_ref()), [Some(a), Some(c)]);
        assert_eq!(both(&list, at(a).as_ref()), [None, Some(b)]);
        assert_eq!(both(&list, at(c).as_ref()), [Some(b), None]);
    }

    #[test]
    fn without_a_place_it_starts_at_the_top() {
        let list @ [a, _] = chats();
        assert_eq!(both(&list, None), [Some(a), Some(a)]);
        assert_eq!(both(&[], None), [None, None]);
        let [elsewhere] = chats();
        assert_eq!(Place::new(elsewhere, &list), None);
    }

    #[test]
    fn it_goes_on_from_where_an_archived_chat_was() {
        let list @ [a, b, c] = chats();
        let place = Place::new(b, &list);
        assert_eq!(both(&[a, c], place.as_ref()), [Some(a), Some(c)]);
        // A new chat came in meanwhile, and the next one is gone too.
        let [new] = chats();
        assert_eq!(both(&[new, a], place.as_ref()), [Some(a), None]);
    }

    #[test]
    fn a_chat_that_moved_counts_from_where_it_is_now() {
        let list @ [a, b, c] = chats();
        let place = Place::new(c, &list);
        assert_eq!(both(&[c, a, b], place.as_ref()), [None, Some(a)]);
    }

    #[test]
    fn a_list_of_new_chats_only_starts_at_its_top() {
        let [a, b, x, y] = chats();
        let place = Place::new(b, &[a, b]);
        assert_eq!(both(&[x, y], place.as_ref()), [Some(x), Some(x)]);
    }
}
