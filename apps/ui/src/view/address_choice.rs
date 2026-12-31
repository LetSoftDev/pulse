//! Which of several addresses a message goes out from, or to, as a list to
//! pick from.

use pulse_core::EmailAddress;

/// The *From* or the *To* list. No `Debug`: it holds addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct AddressChoice {
    /// The addresses, the main one first.
    pub options: Vec<String>,
    /// The picked one.
    pub selected: usize,
}

/// The list of `addresses`, with `picked` picked. `None` if there is nothing to
/// choose.
#[must_use]
pub fn address_choice(addresses: &[EmailAddress], picked: &EmailAddress) -> Option<AddressChoice> {
    let selected = addresses.iter().position(|address| address == picked)?;
    (addresses.len() > 1).then(|| AddressChoice {
        options: addresses.iter().map(ToString::to_string).collect(),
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
        assert!(address_choice(&own[..1], &main).is_none());
        let view = address_choice(&own, &work);
        assert_eq!(
            view.map(|view| (view.options.len(), view.selected)),
            Some((2, 1))
        );
        assert!(address_choice(&own, &addr("me@gone.example")).is_none());
    }
}
