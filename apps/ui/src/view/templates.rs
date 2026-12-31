//! The user's templates: finding one for a message, and the form that changes
//! one. No `Debug` here: all of it is what the user wrote.

use pulse_core::TemplateId;
use pulse_core::model::Template;
use pulse_core::rules::fold_for_search;

use super::keys::{NavKey, list_move};

/// The most characters of a text that a list shows.
const START_LIMIT: usize = 200;

/// A template in a list.
#[derive(Clone, PartialEq, Eq)]
pub struct TemplateRow {
    /// Which one.
    pub id: TemplateId,
    /// Its name.
    pub name: String,
    /// The first line of its text that has something on it, cut if long.
    pub start: String,
}

/// The rows of `templates`.
#[must_use]
pub fn template_rows<'a>(templates: impl IntoIterator<Item = &'a Template>) -> Vec<TemplateRow> {
    let rows = templates.into_iter().map(|template| {
        let mut lines = template.text.lines().map(str::trim);
        TemplateRow {
            id: template.id,
            name: template.name.clone(),
            start: lines
                .find(|line| !line.is_empty())
                .unwrap_or_default()
                .chars()
                .take(START_LIMIT)
                .collect(),
        }
    });
    rows.collect()
}

/// The open list of templates.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct TemplatePick {
    /// What the user searches for.
    pub search: String,
    /// The row Enter takes.
    pub marked: usize,
    /// Set if a slash in the empty message opened it: the letters typed after
    /// it that still went into the message. The keyboard focus comes to the
    /// search a moment later than the list.
    pub slash: Option<String>,
}

impl TemplatePick {
    /// The user searches for `text`: the best match is marked.
    pub fn search(&mut self, text: String) {
        self.search = text;
        self.marked = 0;
    }

    /// An arrow key in a list of `len` rows.
    pub fn step(&mut self, key: NavKey, len: usize) {
        self.marked = list_move(Some(self.marked), len, key).unwrap_or_default();
    }

    /// The `message` when no template is taken: a slash that opened the list
    /// goes into it after all, with what was typed next. `None` if nothing
    /// changes.
    #[must_use]
    pub fn cancelled(&self, message: &str) -> Option<String> {
        let passed = self.slash.as_ref()?;
        let search = &self.search;
        Some(if passed == message {
            format!("/{passed}{search}")
        } else {
            // It got another text meanwhile (a reply that did not go out).
            inserted(message, &format!("/{search}"))
        })
    }

    /// The `message` with `template` in it: after what is written, but in
    /// place of what was typed to find it.
    #[must_use]
    pub fn taken(&self, message: &str, template: &str) -> String {
        if self.slash.as_deref() == Some(message) {
            template.to_owned()
        } else {
            inserted(message, template)
        }
    }
}

/// The templates that have every word of `search`: first those that have
/// them in the name, then those that have them in the text, too.
#[must_use]
pub fn found<'a>(templates: &'a [Template], search: &str) -> Vec<&'a Template> {
    let fold = |text: &str| fold_for_search(text).to_lowercase();
    let search = fold(search);
    let has = |text: &str| search.split_whitespace().all(|word| text.contains(word));
    let (mut by_name, others): (Vec<_>, Vec<_>) = templates
        .iter()
        .partition(|template| has(&fold(&template.name)));
    let in_text = |template: &&Template| {
        let both = format!("{}\n{}", template.name, template.text);
        has(&fold(&both))
    };
    by_name.extend(others.into_iter().filter(in_text));
    by_name
}

/// `message` with `template` after it, on a line of its own.
fn inserted(message: &str, template: &str) -> String {
    let between = if message.is_empty() || message.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    format!("{message}{between}{template}")
}

/// The form of a new or a stored template.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct TemplateForm {
    /// Tells it from the forms opened before it.
    pub number: u64,
    /// The stored one it changes; `None` for a new one.
    pub id: Option<TemplateId>,
    /// Its name.
    pub name: String,
    /// Its text.
    pub text: String,
    /// Whether the user changed something: Escape does not throw it away.
    pub changed: bool,
    /// Whether the question before deleting it is open.
    pub deleting: bool,
    /// Whether it is being stored or deleted.
    pub busy: bool,
    /// Why it was not stored.
    pub error: Option<&'static str>,
}

impl TemplateForm {
    /// The form of `template`.
    #[must_use]
    pub fn of(template: &Template) -> Self {
        Self {
            id: Some(template.id),
            name: template.name.clone(),
            text: template.text.clone(),
            ..Self::default()
        }
    }

    /// The user typed a name.
    pub fn name(&mut self, name: String) {
        self.name = name;
        self.edited();
    }

    /// The user typed a text.
    pub fn text(&mut self, text: String) {
        self.text = text;
        self.edited();
    }

    fn edited(&mut self) {
        self.changed = true;
        self.error = None;
    }

    /// Whether there is enough to store.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        !self.busy && !self.name.trim().is_empty() && !self.text.trim().is_empty()
    }

    /// The template to store.
    #[must_use]
    pub fn template(&self) -> Template {
        Template {
            id: self.id.unwrap_or_default(),
            name: self.name.clone(),
            text: self.text.clone(),
        }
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
    fn a_row_shows_the_first_line_with_something_on_it() {
        let rows = template_rows(&[template("Thanks", "\n  \n Hello,\nthank you")]);
        assert!(rows[0].start == "Hello,");
        let rows = template_rows(&[template("Long", &"я".repeat(START_LIMIT + 1))]);
        assert_eq!(rows[0].start.chars().count(), START_LIMIT);
    }

    #[test]
    fn names_are_found_before_texts() {
        let all = [
            template("Адрес", "Лесная, 1. Приём с 9"),
            template("Приём заказа", "Спасибо, всё принято"),
        ];
        let names = |search| -> Vec<&str> {
            let found = found(&all, search).into_iter();
            found.map(|template| &*template.name).collect()
        };
        assert_eq!(names(""), ["Адрес", "Приём заказа"]);
        assert_eq!(names(" прием "), ["Приём заказа", "Адрес"], "ё, case");
        assert_eq!(names("заказ спасибо"), ["Приём заказа"], "every word");
        assert!(names("счёт").is_empty());
    }

    #[test]
    fn a_template_goes_after_what_is_written() {
        assert_eq!(inserted("", "Thanks!"), "Thanks!");
        assert_eq!(inserted("Hi", "Thanks!"), "Hi\nThanks!");
        assert_eq!(inserted("Hi\n", "Thanks!"), "Hi\nThanks!");
    }

    #[test]
    fn the_arrows_stay_in_the_list_and_a_search_starts_over() {
        let mut pick = TemplatePick::default();
        pick.step(NavKey::Up, 2);
        assert_eq!(pick.marked, 0);
        pick.step(NavKey::Down, 2);
        pick.step(NavKey::Down, 2);
        assert_eq!(pick.marked, 1);
        pick.search("a".into());
        assert_eq!(pick.marked, 0);
        pick.step(NavKey::Down, 0);
        assert_eq!(pick.marked, 0);
    }

    #[test]
    fn only_a_typed_slash_goes_back_into_the_message() {
        let mut pick = TemplatePick::default();
        pick.search("sr/bin".into());
        assert_eq!(pick.cancelled("Hi"), None);
        pick.slash = Some("u".into());
        assert_eq!(pick.cancelled("u").as_deref(), Some("/usr/bin"));
        let kept = pick.cancelled("A reply");
        assert_eq!(kept.as_deref(), Some("A reply\n/sr/bin"));
    }

    #[test]
    fn a_template_replaces_only_what_was_typed_to_find_it() {
        let mut pick = TemplatePick::default();
        assert_eq!(pick.taken("Hi", "Thanks!"), "Hi\nThanks!");
        pick.slash = Some("t".into());
        assert_eq!(pick.taken("t", "Thanks!"), "Thanks!");
        assert_eq!(pick.taken("A reply", "Thanks!"), "A reply\nThanks!");
    }

    #[test]
    fn a_form_needs_both_fields() {
        let mut form = TemplateForm::default();
        form.name("Thanks".into());
        assert!(!form.is_ready() && form.changed);
        form.text(" \n".into());
        assert!(!form.is_ready());
        form.text("Thank you".into());
        assert!(form.is_ready());
        form.busy = true;
        assert!(!form.is_ready());
    }
}
