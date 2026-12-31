//! Texts the user keeps to insert into messages.

use std::fmt;

use crate::{CoreError, CoreResult, TemplateId};

/// The most characters a name has.
const NAME_LIMIT: usize = 100;

/// The most characters a text has.
const TEXT_LIMIT: usize = 100_000;

/// A text the user keeps to insert into messages, on every account. It is
/// theirs like the settings: removing the accounts leaves it.
///
/// `Debug` shows the lengths only: the user wrote both.
#[derive(Clone, PartialEq, Eq)]
pub struct Template {
    /// Identifier.
    pub id: TemplateId,
    /// What the user finds it by.
    pub name: String,
    /// What is inserted.
    pub text: String,
}

impl Template {
    /// The template as it is stored: its name without the space around it.
    ///
    /// # Errors
    ///
    /// `Validation` if the name or the text is blank or too long.
    pub fn checked(mut self) -> CoreResult<Self> {
        self.name = self.name.trim().to_owned();
        let fits = |text: &str, limit| !text.trim().is_empty() && text.chars().count() <= limit;
        if fits(&self.name, NAME_LIMIT) && fits(&self.text, TEXT_LIMIT) {
            Ok(self)
        } else {
            Err(CoreError::Validation(
                "a template needs a name and a text, neither too long".into(),
            ))
        }
    }
}

impl fmt::Debug for Template {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Template")
            .field("id", &self.id)
            .field("name_len", &self.name.len())
            .field("text_len", &self.text.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(name: &str, text: &str) -> Template {
        Template {
            id: TemplateId::new(),
            name: name.into(),
            text: text.into(),
        }
    }

    #[test]
    fn a_name_loses_the_space_around_it_and_a_text_keeps_its_own() {
        let checked = template(" Thanks ", "Thank you!\n\n").checked().unwrap();
        assert_eq!(checked.name, "Thanks");
        assert_eq!(checked.text, "Thank you!\n\n");
    }

    #[test]
    fn blank_and_endless_ones_are_refused() {
        let long = "я".repeat(NAME_LIMIT);
        assert!(template(&long, "text").checked().is_ok());
        let endless = "я".repeat(TEXT_LIMIT + 1);
        for (name, text) in [
            (" ", "text"),
            ("name", "\n "),
            (&*format!("{long}я"), "text"),
            ("name", &*endless),
        ] {
            let refused = template(name, text).checked();
            assert!(matches!(refused, Err(CoreError::Validation(_))));
        }
    }

    #[test]
    fn debug_shows_neither_the_name_nor_the_text() {
        let debug = format!("{:?}", template("secret name", "secret text"));
        assert!(!debug.contains("secret"), "{debug}");
    }
}
