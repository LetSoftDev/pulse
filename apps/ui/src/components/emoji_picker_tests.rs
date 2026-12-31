//! The dialog with all emoji: its tabs, its search, its keys.

use dioxus::core::{ElementId, Mutation, Mutations};
use dioxus::html::input_data::keyboard_types::{Code, Location};
use dioxus_html::{SerializedFormData, SerializedKeyboardData};
use pulse_core::OutboxJobId;

use super::*;
use crate::components::menu_tests::{click_at, click_new};
use crate::i18n::{EN, Language};
use crate::test_events;
use crate::view::reactions::{OwnReaction, ReactionChip};

/// What the dialog asks for goes on the page.
fn dialog() -> Element {
    use_context_provider(|| Signal::new(Language::English));
    let mut asked = use_signal(Vec::<String>::new);
    let own = |emoji: &str, own| ReactionChip {
        emoji: emoji.into(),
        count: None,
        label: emoji.into(),
        own: Some(own),
    };
    let reactions = Reactions {
        chips: vec![
            own("🔥", OwnReaction::Sent),
            own("👏", OwnReaction::Failed(OutboxJobId::new())),
        ],
        open: true,
        ..Reactions::default()
    };
    rsx! {
        EmojiPicker {
            place: PickerPlace { x: 300.0, y: 500.0, from_right: true },
            used: vec!["🎂".to_owned()],
            reactions,
            ontap: move |tap| asked.push(match tap {
                ReactionTap::Put(emoji) => format!("put {emoji}"),
                ReactionTap::TakeOff(_) => "taken off".to_owned(),
            }),
            ontone: |_| {},
            onclose: move |()| asked.push("closed".to_owned()),
        }
        for line in asked() {
            p { {line} }
        }
    }
}

struct Page {
    dom: VirtualDom,
    listeners: Vec<(String, ElementId)>,
}

impl Page {
    fn new() -> Self {
        test_events::install();
        let mut dom = VirtualDom::new(dialog);
        let mut change = Mutations::default();
        dom.rebuild(&mut change);
        let mut page = Self {
            dom,
            listeners: Vec::new(),
        };
        page.note(change);
        page
    }

    fn note(&mut self, change: Mutations) {
        for edit in change.edits {
            if let Mutation::NewEventListener { name, id } = edit {
                self.listeners.push((name, id));
            }
        }
    }

    fn draw(&mut self) -> String {
        for _ in 0..2 {
            self.dom.process_events();
            let mut change = Mutations::default();
            self.dom.render_immediate(&mut change);
            self.note(change);
        }
        dioxus_ssr::render(&self.dom)
    }

    /// Presses `key` in the search field: the last to listen is the dialog's
    /// part around it, or the dialog.
    fn press(&mut self, key: Key) -> String {
        let field = self.listener("input");
        let data = SerializedKeyboardData::new(
            key,
            Code::Unidentified,
            Location::Standard,
            false,
            Modifiers::empty(),
            false,
        );
        let event = test_events::event(data, true);
        self.dom.runtime().handle_event("keydown", event, field);
        self.draw()
    }

    fn type_text(&mut self, text: &str) -> String {
        let field = self.listener("input");
        let data = SerializedFormData::new(text.to_owned(), Vec::new());
        let event = test_events::event(data, true);
        self.dom.runtime().handle_event("input", event, field);
        self.draw()
    }

    /// Moves the pointer to (`x`, 0), over the `index`th emoji drawn last.
    fn point(&mut self, index: usize, x: f64) -> String {
        let count = cells(&dioxus_ssr::render(&self.dom)).len();
        let cells = self
            .listeners
            .iter()
            .filter(|(name, _)| name == "mousemove");
        let ids: Vec<ElementId> = cells.map(|(_, id)| *id).collect();
        let id = ids[ids.len() - count + index];
        let event = click_at(x, 0.0);
        self.dom.runtime().handle_event("mousemove", event, id);
        self.draw()
    }

    fn listener(&self, name: &str) -> ElementId {
        let mut found = self.listeners.iter().filter(|(listens, _)| listens == name);
        found.next().expect("somebody listens").1
    }
}

/// The emoji of the grids, in order.
fn cells(html: &str) -> Vec<String> {
    let list = html.split(r#"class="emoji-list""#).nth(1).unwrap();
    let (list, _) = list.split_once("emoji-footer").unwrap();
    let buttons = list.split("<button").skip(1);
    buttons
        .map(|button| {
            let text = button.split_once('>').unwrap().1;
            text.split('<').next().unwrap().to_owned()
        })
        .collect()
}

#[test]
fn it_opens_with_the_used_ones_and_the_faces() {
    let html = Page::new().draw();
    assert!(html.contains("--at-x: 300px; --at-y: 500px"), "{html}");
    assert!(html.contains(EN.emoji_frequent) && html.contains("😀"));
    let cells = cells(&html);
    assert_eq!(cells[..2], ["🎂", "👍"]);
    assert_eq!(cells[16], "😀");
    assert!(!cells.contains(&"🇷🇺".to_owned()), "one group at a time");
    let fire = html
        .split("<button")
        .find(|b| b.contains(r#"aria-label="Fire""#));
    assert!(fire.unwrap().contains("disabled"), "it is there: {html}");
    assert!(html.contains(":birthday:"), "{html}");
}

#[test]
fn the_keys_move_and_take() {
    let mut page = Page::new();
    page.draw();
    page.press(Key::ArrowRight);
    let html = page.press(Key::ArrowDown);
    assert!(html.contains(":blush:"), "a row below 👍: {html}");
    let html = page.press(Key::Enter);
    assert!(html.contains("<p>closed</p><p>put 😊</p>"), "{html}");
}

#[test]
fn a_search_finds_and_enter_takes_the_first() {
    let mut page = Page::new();
    page.draw();
    let html = page.type_text("party");
    assert_eq!(cells(&html)[0], "🥳", "{html}");
    assert!(html.contains(EN.emoji_found) && !html.contains(EN.emoji_frequent));
    let html = page.press(Key::Enter);
    assert!(html.contains("<p>put 🥳</p>"), "{html}");

    let html = page.type_text("qqqq");
    assert!(html.contains(EN.search_no_results), "{html}");
    let html = page.press(Key::Enter);
    assert_eq!(html.matches("<p>closed</p>").count(), 1, "{html}");
    let html = page.press(Key::Escape);
    assert_eq!(html.matches("<p>closed</p>").count(), 2, "{html}");
}

/// The list remembers where each emoji is, and has to begin at its top.
#[test]
fn a_search_draws_a_new_list() {
    let mut page = Page::new();
    page.draw();
    page.type_text("part");
    let before = page.listeners.len();
    let html = page.type_text("party");
    let new = page.listeners[before..].iter();
    let new = new.filter(|(name, _)| name == "mousemove").count();
    assert_eq!(new, cells(&html).len());
}

/// The list scrolls under a pointer that rests: it must not choose then.
#[test]
fn only_a_pointer_that_moves_chooses() {
    let mut page = Page::new();
    page.draw();
    let html = page.point(3, 10.0);
    assert!(html.contains(":birthday:"), "it was there: {html}");
    let html = page.point(3, 11.0);
    assert!(html.contains(":joy:"), "{html}");
    page.press(Key::ArrowLeft);
    let html = page.point(5, 11.0);
    assert!(html.contains(":heart:"), "{html}");
}

/// What a click on each button of `body` asks for, drawn on the page.
fn clicked(body: fn() -> Element) -> String {
    test_events::install();
    let mut dom = VirtualDom::new(body);
    let mut page = Mutations::default();
    dom.rebuild(&mut page);
    click_new(&dom, &page);
    let mut change = Mutations::default();
    dom.render_immediate(&mut change);
    click_new(&dom, &change);
    dom.render_immediate(&mut Mutations::default());
    dioxus_ssr::render(&dom)
}

#[test]
fn every_group_has_its_tab() {
    let html = clicked(|| {
        let mut asked = use_signal(Vec::<String>::new);
        rsx! {
            Tabs {
                chosen: None,
                searching: false,
                onselect: move |group| asked.push(format!("{group:?}")),
            }
            for line in asked() {
                p { {line} }
            }
        }
    });
    assert!(html.contains("<p>None</p>"), "{html}");
    let pressed = html
        .split("<button")
        .find(|b| b.contains(r#"aria-pressed="true""#));
    assert!(pressed.unwrap().contains(EN.emoji_recent), "{html}");
    let titles = |group| {
        let shown = sections(" ", group, &[], SkinTone::Unset, &EN).into_iter();
        shown.map(|section| section.title).collect::<Vec<_>>()
    };
    for group in EmojiGroup::ALL {
        assert!(html.contains(&format!("<p>Some({group:?})</p>")), "{html}");
        assert_eq!(titles(Some(group)).last(), Some(&group.label(&EN)));
    }
    assert_eq!(titles(None), [EN.emoji_frequent]);
    assert_eq!(titles(Some(EmojiGroup::Smileys)).len(), 2);
    assert_eq!(titles(Some(EmojiGroup::Flags)).len(), 1);
}

#[test]
fn the_hand_offers_every_skin_tone() {
    let html = clicked(|| {
        let mut asked = use_signal(Vec::<String>::new);
        rsx! {
            Footer {
                chosen: None,
                ontone: move |tone: SkinTone| asked.push(tone.as_str().to_owned()),
            }
            for line in asked() {
                p { {line} }
            }
        }
    });
    for tone in TONES {
        assert!(
            html.contains(&format!("<p>{}</p>", tone.as_str())),
            "{html}"
        );
    }
    let hands = sections("", None, &[], SkinTone::Dark, &EN).remove(0).emoji;
    assert!(hands.contains(&"👍🏿".to_owned()) && hands.contains(&"❤️".to_owned()));
}
