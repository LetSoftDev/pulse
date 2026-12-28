//! Inputs that lose no letter to fast typing.
//!
//! A drawn `value` reaches the page a moment after the event it answers, over
//! the letters typed in that moment: a busy window loses letters at a brisk
//! pace, and any window those of a password manager or of dictation. Dioxus
//! writes a `value` whenever it draws the input, also for another attribute,
//! such as the mark of an error that the first letter takes away. So here it
//! is written only when Pulse changes the text (a sent message empties the
//! composer).

use dioxus::core::needs_update;
use dioxus::prelude::*;

/// The text of an input, as the page last had it.
#[derive(Clone, Copy, PartialEq)]
struct Typed {
    text: CopyValue<String>,
    /// What the page had when Pulse last changed the text.
    before: CopyValue<String>,
    /// Counts the changes that did not come from the page: each is drawn.
    changes: u32,
}

/// `value` against what was typed last; a difference is a change by Pulse.
fn use_typed(value: &str) -> Typed {
    let mut text = use_hook(|| CopyValue::new(value.to_owned()));
    let mut before = use_hook(|| CopyValue::new(value.to_owned()));
    let mut changes = use_hook(|| CopyValue::new(0));
    if *text.peek() != value {
        before.set(text.replace(value.to_owned()));
        *changes.write() += 1;
    }
    let changes = *changes.peek();
    Typed {
        text,
        before,
        changes,
    }
}

/// The `value` of the input as an attribute that is written only when it
/// differs from the one drawn before: the text as Pulse last changed it.
///
/// Changed back to that very text (emptied, typed into and emptied again), it
/// would not differ. Then what was typed is drawn first, which the page has
/// already, and the change right after it.
fn use_value(typed: Typed) -> Vec<Attribute> {
    let mut drawn = use_hook(|| CopyValue::new((typed.text.peek().clone(), typed.changes)));
    let (mut value, mut change) = drawn.peek().clone();
    if change != typed.changes {
        let (text, before) = (typed.text.peek().clone(), typed.before.peek().clone());
        if value == text && before != text {
            value = before;
            needs_update();
        } else {
            (value, change) = (text, typed.changes);
        }
        drawn.set((value.clone(), change));
    }
    vec![Attribute::new("value", value, None, false)]
}

/// An `input` with a text, not checked for spelling.
#[component]
pub(crate) fn TypedInput(
    value: String,
    oninput: EventHandler<String>,
    #[props(default)] onmounted: EventHandler<MountedEvent>,
    #[props(extends = GlobalAttributes, extends = input)] attributes: Vec<Attribute>,
) -> Element {
    let typed = use_typed(&value);
    // A handler made anew each time would count as a changed property.
    let oninput = use_callback(move |text| oninput.call(text));
    let onmounted = use_callback(move |event| onmounted.call(event));
    rsx! {
        DrawnInput { typed, oninput, onmounted, attributes }
    }
}

/// The `input` of [`TypedInput`], drawn only when a property changes.
#[component]
fn DrawnInput(
    typed: Typed,
    oninput: Callback<String>,
    onmounted: Callback<MountedEvent>,
    attributes: Vec<Attribute>,
) -> Element {
    let mut text = typed.text;
    let value = use_value(typed);
    rsx! {
        input {
            spellcheck: "false",
            onmounted: move |event| onmounted.call(event),
            oninput: move |event| {
                text.set(event.value());
                oninput.call(event.value());
            },
            ..value,
            ..attributes,
        }
    }
}

/// A `textarea` with a text; as [`TypedInput`].
#[component]
pub(crate) fn TypedTextArea(
    value: String,
    oninput: EventHandler<String>,
    #[props(default)] onmounted: EventHandler<MountedEvent>,
    #[props(default)] onkeydown: EventHandler<KeyboardEvent>,
    #[props(extends = GlobalAttributes, extends = textarea)] attributes: Vec<Attribute>,
) -> Element {
    let typed = use_typed(&value);
    let oninput = use_callback(move |text| oninput.call(text));
    let onmounted = use_callback(move |event| onmounted.call(event));
    let onkeydown = use_callback(move |event| onkeydown.call(event));
    rsx! {
        DrawnTextArea { typed, oninput, onmounted, onkeydown, attributes }
    }
}

/// The `textarea` of [`TypedTextArea`], drawn only when a property changes.
#[component]
fn DrawnTextArea(
    typed: Typed,
    oninput: Callback<String>,
    onmounted: Callback<MountedEvent>,
    onkeydown: Callback<KeyboardEvent>,
    attributes: Vec<Attribute>,
) -> Element {
    let mut text = typed.text;
    let value = use_value(typed);
    rsx! {
        textarea {
            onmounted: move |event| onmounted.call(event),
            onkeydown: move |event| onkeydown.call(event),
            oninput: move |event| {
                text.set(event.value());
                oninput.call(event.value());
            },
            ..value,
            ..attributes,
        }
    }
}

#[cfg(test)]
mod tests {
    use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
    use dioxus_html::SerializedFormData;

    use super::*;
    use crate::components::{Composer, FieldKind, SearchField, TextArea, TextField};
    use crate::i18n::Language;
    use crate::test_events;

    type Text = Signal<String>;

    /// A page with one input, which keeps what is typed in a [`Text`].
    struct Page {
        dom: VirtualDom,
        input: ElementId,
    }

    impl Page {
        fn new(field: fn() -> Element) -> Self {
            test_events::install();
            let mut dom = VirtualDom::new_with_props(
                |field: fn() -> Element| {
                    use_context_provider(|| Signal::new(Language::English));
                    use_context_provider(|| Text::new(String::new()));
                    field()
                },
                field,
            );
            let mut page = Mutations::default();
            dom.rebuild(&mut page);
            let input = page.edits.iter().find_map(|edit| match edit {
                Mutation::NewEventListener { name, id } if name == "input" => Some(*id),
                _ => None,
            });
            Self {
                input: input.expect("the page has an input"),
                dom,
            }
        }

        /// The texts written into the input by drawing the page.
        fn written(&mut self) -> Vec<String> {
            let mut changes = Mutations::default();
            self.dom.render_immediate(&mut changes);
            // What the first drawing asked for (`use_value`).
            self.dom.render_immediate(&mut changes);
            let texts = changes.edits.into_iter().filter_map(|edit| match edit {
                Mutation::SetAttribute {
                    name: "value",
                    value,
                    id,
                    ..
                } if id == self.input => Some(value),
                _ => None,
            });
            texts
                .map(|value| match value {
                    dioxus::dioxus_core::AttributeValue::Text(text) => text,
                    other => format!("{other:?}"),
                })
                .collect()
        }

        /// The user's text in the input is now `text`.
        fn typed(&mut self, text: &str) {
            let form = SerializedFormData::new(text.to_owned(), Vec::new());
            let event = test_events::event(form, true);
            self.dom.runtime().handle_event("input", event, self.input);
        }

        fn text(&self) -> Text {
            self.dom.in_scope(ScopeId::APP, consume_context::<Text>)
        }

        fn pulse_sets(&mut self, value: &str) {
            let mut text = self.text();
            self.dom
                .in_scope(ScopeId::APP, || text.set(value.to_owned()));
        }
    }

    const FIELDS: [fn() -> Element; 5] = [
        || {
            let mut text = consume_context::<Text>();
            rsx! {
                TextField { id: "f", label: "Name", kind: FieldKind::Text, value: text(), oninput: move |typed| text.set(typed) }
            }
        },
        // After a refused password: the first letter takes the mark away.
        || {
            let mut text = consume_context::<Text>();
            let error = text().is_empty().then(|| "Wrong password".to_owned());
            rsx! {
                TextField { id: "f", label: "Password", kind: FieldKind::Password, value: text(), error, oninput: move |typed| text.set(typed) }
            }
        },
        || {
            let mut text = consume_context::<Text>();
            rsx! {
                TextArea { id: "f", label: "Text", value: text(), oninput: move |typed| text.set(typed) }
            }
        },
        || {
            let mut text = consume_context::<Text>();
            rsx! {
                SearchField { label: "Search", value: text(), oninput: move |typed| text.set(typed) }
            }
        },
        || {
            let mut text = consume_context::<Text>();
            rsx! {
                Composer {
                    text: text(),
                    files: vec![],
                    reply: None,
                    can_send: !text().is_empty(),
                    oninput: move |typed| text.set(typed),
                    onsend: |()| {},
                    onsend_later: |()| {},
                    onattach: |_| {},
                    onremove_file: |_| {},
                    onclear_reply: |()| {},
                    onlock: |()| {},
                    onkey: |_| {},
                }
            }
        },
    ];

    /// The page would get the text a moment later, over the letters typed
    /// in the meantime.
    #[test]
    fn what_the_user_types_is_not_written_back() {
        for field in FIELDS {
            let mut page = Page::new(field);
            for typed in ["h", "he", "he\ny"] {
                page.typed(typed);
                assert_eq!(page.text().peek().as_str(), typed);
                assert_eq!(page.written(), Vec::<String>::new());
            }
        }
    }

    #[test]
    fn what_pulse_changes_is_written() {
        for field in FIELDS {
            let mut page = Page::new(field);
            page.typed("hey");
            page.written();
            page.pulse_sets("");
            // What the page has already, then the change.
            assert_eq!(page.written(), ["hey", ""], "emptied, as after sending");
            page.typed("a");
            page.written();
            page.pulse_sets("a draft");
            assert_eq!(page.written(), ["a draft"]);
        }
    }
}
