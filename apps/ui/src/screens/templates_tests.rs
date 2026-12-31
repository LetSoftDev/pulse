//! The keys of the list of templates, and the slash that opens it.

use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::prelude::*;
use dioxus_html::SerializedKeyboardData;
use pulse_core::TemplateId;

use super::TemplatePicker;
use crate::components::Composer;
use crate::i18n::Language;
use crate::test_events;
use crate::view::templates::{TemplatePick, TemplateRow};

struct Page {
    dom: VirtualDom,
    field: ElementId,
    /// Whether the last key was left to the page.
    typed: bool,
}

impl Page {
    fn new(body: fn() -> Element) -> Self {
        test_events::install();
        let mut dom = VirtualDom::new(body);
        let mut page = Mutations::default();
        dom.rebuild(&mut page);
        let field = page.edits.iter().find_map(|edit| match edit {
            Mutation::NewEventListener { name, id } if name == "input" => Some(*id),
            _ => None,
        });
        Self {
            field: field.expect("the page has a field"),
            dom,
            typed: false,
        }
    }

    /// The page after `key` in the field.
    fn press(&mut self, key: Key, modifiers: Modifiers, composing: bool) -> String {
        let data = SerializedKeyboardData::new(
            key,
            Code::Unidentified,
            Location::Standard,
            false,
            modifiers,
            composing,
        );
        let event = test_events::event(data, true);
        self.dom
            .runtime()
            .handle_event("keydown", event.clone(), self.field);
        self.typed = event.default_action_enabled();
        self.dom.render_immediate(&mut Mutations::default());
        dioxus_ssr::render(&self.dom)
    }

    fn plain(&mut self, key: Key) -> String {
        self.press(key, Modifiers::empty(), false)
    }
}

fn row(n: u32) -> TemplateRow {
    let id = format!("00000000-0000-0000-0000-{n:012}");
    TemplateRow {
        id: id.parse().unwrap_or_else(|_| TemplateId::new()),
        name: format!("Template {n}"),
        start: "Hello".into(),
    }
}

fn list() -> Element {
    use_context_provider(|| Signal::new(Language::English));
    let mut pick = use_signal(TemplatePick::default);
    let mut said = use_signal(String::new);
    rsx! {
        TemplatePicker {
            pick: pick(),
            rows: vec![row(1), row(2)],
            onsearch: move |text| pick.write().search(text),
            onstep: move |key| pick.write().step(key, 2),
            onchoose: move |id| said.set(format!("took {id}")),
            oncancel: move |()| said.set("cancelled".into()),
        }
        p { {said()} }
    }
}

#[test]
fn the_arrows_mark_a_template_and_enter_takes_it() {
    let mut page = Page::new(list);
    let html = page.plain(Key::ArrowDown);
    let marked = html
        .split(r#"aria-selected="true""#)
        .nth(1)
        .unwrap_or_default();
    assert!(marked.contains("Template 2"), "{html}");
    let second = row(2).id;
    let active = format!(r#"aria-activedescendant="template-{second}""#);
    assert!(html.contains(&active), "{html}");
    let html = page.press(Key::Enter, Modifiers::empty(), true);
    assert!(!html.contains("took"), "an input method writes: {html}");
    let html = page.plain(Key::Enter);
    assert!(html.contains(&format!("took {second}")), "{html}");
    let html = page.plain(Key::Escape);
    assert!(html.contains("cancelled"), "{html}");
}

/// A composer, whose app `opens` the list or not. The page shows whether it
/// was asked, and whether the slash is typed.
fn composer(opens: bool, busy: bool) -> Element {
    use_context_provider(|| Signal::new(Language::English));
    let mut said = use_signal(String::new);
    rsx! {
        Composer {
            text: "",
            files: vec![],
            reply: None,
            can_send: false,
            busy,
            oninput: |_| {},
            onsend: |()| {},
            onsend_later: |()| {},
            onattach: |_| {},
            onremove_file: |_| {},
            onclear_reply: |()| {},
            onlock: |()| {},
            onkey: |_| {},
            onslash: move |()| {
                said.set("asked".into());
                opens
            },
        }
        p { {said()} }
    }
}

#[test]
fn a_slash_is_typed_unless_it_opens_the_list() {
    let press = |body: fn() -> Element, modifiers| {
        let mut page = Page::new(body);
        let html = page.press(Key::Character("/".into()), modifiers, false);
        (html.contains("asked"), page.typed)
    };
    let none = Modifiers::empty();
    assert_eq!(press(|| composer(true, false), none), (true, false));
    let shifted = press(|| composer(true, false), Modifiers::SHIFT);
    assert_eq!(shifted, (true, false), "Russian layout");
    assert_eq!(press(|| composer(false, false), none), (true, true));
    let command = press(|| composer(true, false), Modifiers::META);
    assert_eq!(command, (false, true));
    assert_eq!(press(|| composer(true, true), none), (false, true));
}
