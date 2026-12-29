//! Which of the user's addresses a message goes out from, as a list to pick
//! from.

use pulse_core::EmailAddress;

/// The *From* list. No `Debug`: it holds addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct SenderView {
    /// The addresses, the main one first.
    pub options: Vec<String>,
    /// The one the message goes out from.
    pub selected: usize,
}

/// The list of the user's addresses `own`, with `from` picked. `None` if
/// there is nothing to choose.
#[must_use]
pub fn sender_view(own: &[EmailAddress], from: &EmailAddress) -> Option<SenderView> {
    let selected = own.iter().position(|address| address == from)?;
    (own.len() > 1).then(|| SenderView {
        options: own.iter().map(ToString::to_string).collect(),
        selected,
    })
}

#[cfg(test)]
mod tests {
    use pulse_core::testing::fixtures::addr;

    use super::*;

    #[test]
    fn there_is_a_list_only_when_there_is_a_choice() {
        let (main, work) = (addr("me@pulse.example"), addr("me@work.example"));
        let own = [main.clone(), work.clone()];
        assert!(sender_view(&own[..1], &main).is_none());
        let view = sender_view(&own, &work);
        assert_eq!(
            view.map(|view| (view.options.len(), view.selected)),
            Some((2, 1))
        );
        assert!(sender_view(&own, &addr("me@gone.example")).is_none());
    }
}
