//! Reactions on a rendered bubble.

use dioxus::core::{Mutation, Mutations};
use dioxus::prelude::*;
use pulse_core::OutboxJobId;

use super::Bubble;
use super::menu_tests::{click_at, click_new};
use super::tests::bubble;
use crate::i18n::{EN, Language};
use crate::test_events;
use crate::view::reactions::{OwnReaction, ReactionChip, ReactionTap, Reactions};
use crate::view::timeline::{BubbleView, SendProblem};

#[component]
fn Shown(bubble: BubbleView) -> Element {
    use_context_provider(|| Signal::new(Language::English));
    rsx! {
        Bubble {
            bubble,
            onreply: |()| {},
            onforward: |()| {},
            onshow_original: |()| {},
            onprint: |()| {},
            onsave_original: |()| {},
            onblock: |_| {},
            ondelete: |()| {},
            ondecrypt: |()| {},
            onfile: |_| {},
            onretry: |_| {},
            onedit: |_| {},
            onconfirm: |_| {},
        }
    }
}

/// A bubble with `reactions`; what its buttons ask for goes on the page.
#[component]
fn Asked(reactions: Reactions) -> Element {
    use_context_provider(|| Signal::new(Language::English));
    let mut asked = use_signal(Vec::<String>::new);
    rsx! {
        Bubble {
            bubble: BubbleView { reactions, ..bubble(false) },
            onreact: move |tap| asked.push(match tap {
                ReactionTap::Put(emoji) => format!("asked to put {emoji}"),
                ReactionTap::TakeOff(job) => format!("asked to take off {job:?}"),
            }),
            onpickemoji: move |_| asked.push("asked for all emoji".to_owned()),
            onreply: |()| {},
            onforward: |()| {},
            onshow_original: |()| {},
            onprint: |()| {},
            onsave_original: |()| {},
            onblock: |_| {},
            ondelete: |()| {},
            ondecrypt: |()| {},
            onfile: |_| {},
            onretry: move |job| asked.push(format!("asked to retry {job:?}")),
            onedit: |_| {},
            onconfirm: move |job| asked.push(format!("asked to confirm {job:?}")),
        }
        for line in asked() {
            p { {line} }
        }
    }
}

fn page(reactions: Reactions) -> (VirtualDom, Mutations) {
    test_events::install();
    let mut dom = VirtualDom::new_with_props(Asked, AskedProps { reactions });
    let mut page = Mutations::default();
    dom.rebuild(&mut page);
    (dom, page)
}

/// Tells every element of `page` that wants to know of the event `name`.
fn pointer(dom: &mut VirtualDom, page: &Mutations, name: &str) -> Mutations {
    for edit in &page.edits {
        if let Mutation::NewEventListener { name: listens, id } = edit
            && listens == name
        {
            let event = click_at(1.0, 1.0);
            dom.runtime().handle_event(name, event, *id);
        }
    }
    let mut change = Mutations::default();
    dom.render_immediate(&mut change);
    change
}

fn chip(emoji: &str, own: Option<OwnReaction>) -> ReactionChip {
    ReactionChip {
        emoji: emoji.into(),
        count: None,
        label: format!("<b>{emoji}</b>"),
        own,
    }
}

#[test]
fn a_chip_stands_in_the_bubble_and_says_whose_it_is() {
    let (dom, _) = page(Reactions {
        chips: vec![
            ReactionChip {
                count: Some(2),
                ..chip("👍", Some(OwnReaction::Sent))
            },
            chip("🎉", None),
        ],
        ..Reactions::default()
    });
    let html = dioxus_ssr::render(&dom);
    let bubble = html.split(r#"class="bubble in""#).nth(1).unwrap();
    let (bubble, _) = bubble.split_once("time-line").unwrap();
    assert!(bubble.contains(r#"<ul class="reactions" aria-label="Reactions">"#));
    assert!(bubble.contains(r#"<span class="count">2</span>"#), "{html}");
    assert!(bubble.contains("&#60;b&#62;👍"), "a name is text: {html}");
    assert!(!html.contains("<b>"), "{html}");
}

/// The user's own waits or failed: it can be taken off. Anna's can be joined.
#[test]
fn a_click_on_a_chip_asks_for_what_it_can() {
    let job = OutboxJobId::new();
    let asked = |own, open| {
        let (mut dom, buttons) = page(Reactions {
            chips: vec![chip("👍", own)],
            open,
            ..Reactions::default()
        });
        click_new(&dom, &buttons);
        dom.render_immediate(&mut Mutations::default());
        let html = dioxus_ssr::render(&dom);
        let faded = html.contains("reaction waiting");
        let asked = ["to put 👍".to_owned(), format!("to take off {job:?}")];
        (
            asked.map(|what| html.contains(&format!("asked {what}"))),
            faded,
        )
    };
    assert_eq!(asked(None, true), ([true, false], false));
    assert_eq!(asked(None, false), ([false, false], false));
    let sending = Some(OwnReaction::Sending(Some(job)));
    assert_eq!(asked(sending, true), ([false, true], true));
    assert_eq!(asked(Some(OwnReaction::Failed(job)), true).0, [false, true]);
    assert_eq!(asked(Some(OwnReaction::Sent), true).0, [false, false]);
}

/// Only while the pointer is on the message: there are many messages.
#[test]
fn the_row_of_emoji_comes_with_the_pointer() {
    let reactions = Reactions {
        chips: vec![chip("👍", Some(OwnReaction::Sent))],
        open: true,
        ..Reactions::default()
    };
    let (mut dom, message) = page(reactions.clone());
    let shown = |dom: &VirtualDom| dioxus_ssr::render(dom).contains("quick-reactions");
    assert!(!shown(&dom));
    let row = pointer(&mut dom, &message, "mouseenter");
    let html = dioxus_ssr::render(&dom);
    let thumb = html.split("<button").find(|b| b.contains("Thumbs up"));
    let thumb = thumb.unwrap_or_default();
    assert!(thumb.contains("disabled") && thumb.contains(r#"aria-pressed="true""#));
    pointer(&mut dom, &message, "mouseleave");
    assert!(!shown(&dom));

    pointer(&mut dom, &message, "mouseenter");
    pointer(&mut dom, &row, "click");
    let html = dioxus_ssr::render(&dom);
    assert!(!html.contains("asked to put 👍"), "it is there: {html}");

    let closed = Reactions {
        open: false,
        ..reactions
    };
    let (mut dom, message) = page(closed);
    pointer(&mut dom, &message, "mouseenter");
    assert!(!shown(&dom), "nothing to offer");
}

#[test]
fn a_click_in_the_row_puts_one_and_hides_it() {
    let (mut dom, message) = page(Reactions {
        open: true,
        ..Reactions::default()
    });
    let row = pointer(&mut dom, &message, "mouseenter");
    pointer(&mut dom, &row, "click");
    let html = dioxus_ssr::render(&dom);
    for emoji in ["👍", "❤️", "😂", "😮", "🙏", "🎉"] {
        assert!(html.contains(&format!("asked to put {emoji}")), "{html}");
    }
    assert!(!html.contains("quick-reactions"), "{html}");
}

/// The menu reaches all emoji with the keyboard.
#[test]
fn the_menu_opens_all_emoji() {
    for open in [true, false] {
        let (mut dom, buttons) = page(Reactions {
            open,
            ..Reactions::default()
        });
        let menu = pointer(&mut dom, &buttons, "click");
        let html = dioxus_ssr::render(&dom);
        assert!(html.contains(EN.save_original), "{html}");
        assert_eq!(html.contains(EN.react_more), open, "{html}");
        pointer(&mut dom, &menu, "click");
        dom.process_events();
        dom.render_immediate(&mut Mutations::default());
        let html = dioxus_ssr::render(&dom);
        assert_eq!(html.contains("asked for all emoji"), open, "{html}");
    }
}

/// Every button under a reaction that did not go out asks for what it says.
#[test]
fn a_reaction_that_did_not_go_out_can_be_dealt_with() {
    let job = OutboxJobId::new();
    let shown = |problem, reason: Option<&str>| {
        let (mut dom, buttons) = page(Reactions {
            problems: vec![(problem, reason.map(str::to_owned))],
            ..Reactions::default()
        });
        click_new(&dom, &buttons);
        dom.render_immediate(&mut Mutations::default());
        let html = dioxus_ssr::render(&dom);
        let asked = ["take off", "retry", "confirm"];
        let asked = asked.map(|what| html.contains(&format!("asked to {what} {job:?}")));
        (html, asked)
    };
    let (html, asked) = shown(SendProblem::Failed(job), Some("The server refused"));
    assert!(html.contains(EN.reaction_failed) && html.contains("The server refused"));
    assert!(html.contains(EN.remove), "{html}");
    assert_eq!(asked, [true, true, false]);

    let (html, asked) = shown(SendProblem::Uncertain(job), None);
    assert!(html.contains(EN.reaction_uncertain), "{html}");
    // Programs that know no reactions would show a second mail.
    assert!(html.contains(EN.may_arrive_twice), "{html}");
    assert_eq!(asked, [false, false, true]);
}

/// One whose message was deleted before it could go out.
#[test]
fn an_unsent_reaction_alone_can_only_be_removed() {
    let label = |is_reaction| {
        let bubble = BubbleView {
            is_reaction,
            problem: Some(SendProblem::Failed(OutboxJobId::new())),
            ..bubble(true)
        };
        let html = dioxus_ssr::render_element(rsx! {
            Shown { bubble }
        });
        (html.contains(EN.remove), html.contains(EN.edit))
    };
    assert_eq!(label(true), (true, false));
    assert_eq!(label(false), (false, true));
}
