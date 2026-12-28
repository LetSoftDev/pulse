//! Inputs that lose no letter to fast typing.
//!
//! A drawn `value` reaches the page a moment after the event it answers.
//! Were it drawn for every letter, one typed in that moment would be
//! overwritten: a busy window loses letters at a brisk pace, and any window
//! those of a password manager or of dictation. So these inputs are drawn
//! again only when Pulse changes the text (a sent message empties the
//! composer), not when the user does.

use dioxus::prelude::*;

/// The text of an input, as the page last had it.
#[derive(Clone, Copy, PartialEq)]
struct Typed {
    text: CopyValue<String>,
    /// Counts the changes that did not come from the page: each is drawn.
    changes: u32,
}

/// `value` against what was typed last; a difference is a change by Pulse.
fn use_typed(value: &str) -> Typed {
    let mut text = use_hook(|| CopyValue::new(value.to_owned()));
    let mut changes = use_hook(|| CopyValue::new(0));
    if *text.peek() != value {
        text.set(value.to_owned());
        *changes.write() += 1;
    }
    let changes = *changes.peek();
    Typed { text, changes }
}

/// An `input` with a text, not checked for spelling. Its other attributes should not change while
/// the user types: such a change draws the text too.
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
    rsx! {
        input {
            spellcheck: "false",
            value: "{text.peek()}",
            onmounted: move |event| onmounted.call(event),
            oninput: move |event| {
                text.set(event.value());
                oninput.call(event.value());
            },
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
    rsx! {
        textarea {
            value: "{text.peek()}",
            onmounted: move |event| onmounted.call(event),
            onkeydown: move |event| onkeydown.call(event),
            oninput: move |event| {
                text.set(event.value());
                oninput.call(event.value());
            },
            ..attributes,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::any::Any;
    use std::rc::Rc;

    use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
    use dioxus_html::{
        PlatformEventData, SerializedFormData, SerializedHtmlEventConverter, set_event_converter,
    };

    use super::*;
    use crate::components::{Composer, FieldKind, SearchField, TextArea, TextField};
    use crate::i18n::Language;

    type Text = Signal<String>;

    /// A page with one input, which keeps what is typed in a [`Text`].
    struct Page {
        dom: VirtualDom,
        input: ElementId,
    }

    impl Page {
        fn new(field: fn() -> Element) -> Self {
            set_event_converter(Box::new(SerializedHtmlEventConverter));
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
            let data: Rc<dyn Any> = Rc::new(PlatformEventData::new(Box::new(form)));
            let event = Event::new(data, true);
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

    const FIELDS: [fn() -> Element; 4] = [
        || {
            let mut text = consume_context::<Text>();
            rsx! {
                TextField { id: "f", label: "Name", kind: FieldKind::Text, value: text(), oninput: move |typed| text.set(typed) }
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
            for typed in ["h", "he", "hey"] {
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
            assert_eq!(page.written(), [""], "emptied, as after sending");
            page.typed("a");
            page.written();
            page.pulse_sets("a draft");
            assert_eq!(page.written(), ["a draft"]);
        }
    }
}
