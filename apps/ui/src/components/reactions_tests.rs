//! Reactions on a rendered bubble.

use dioxus::core::Mutations;
use dioxus::prelude::*;
use pulse_core::OutboxJobId;

use super::Bubble;
use super::menu_tests::click_new;
use super::tests::bubble;
use crate::i18n::{EN, Language};
use crate::preview::fixtures::put;
use crate::test_events;
use crate::view::reactions::{
    ReactionChip, ReactionSend, ReactionSendState, Reactions, offered_for,
};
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
            onreact: move |emoji| asked.push(format!("asked for {emoji}")),
            onunreact: move |job| asked.push(format!("asked to cancel {job:?}")),
            onreply: |()| {},
            onforward: |()| {},
            onshow_original: |()| {},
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

#[test]
fn a_chip_says_how_many_and_who() {
    let chip = |emoji: &str, count, who: &str, own| ReactionChip {
        emoji: emoji.into(),
        count,
        who: who.into(),
        own,
    };
    let (dom, _) = page(Reactions {
        chips: vec![
            chip("👍", Some(2), "Anna, You", true),
            chip("🎉", None, "<b>Ben</b>", false),
        ],
        ..Reactions::default()
    });
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains(r#"<ul class="reactions" aria-label="Reactions">"#));
    assert!(
        html.contains(r#"class="reaction own" title="Anna, You""#),
        "{html}"
    );
    assert!(html.contains("👍: Anna, You"), "{html}");
    assert!(html.contains("</span> 2"), "{html}");
    assert!(!html.contains("<b>"), "a name is text: {html}");
}

#[test]
fn the_menu_puts_an_emoji_once() {
    let (mut dom, buttons) = page(Reactions {
        offered: offered_for(&[put("👍", true)]),
        ..Reactions::default()
    });
    click_new(&dom, &buttons);
    let mut menu = Mutations::default();
    dom.render_immediate(&mut menu);
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("--menu-items: 6"), "one row more: {html}");
    let thumb = html.split("<button").find(|b| b.contains("React with 👍"));
    let thumb = thumb.unwrap_or_default();
    assert!(thumb.contains("disabled") && thumb.contains(r#"aria-pressed="true""#));

    click_new(&dom, &menu);
    dom.render_immediate(&mut Mutations::default());
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("asked for ❤️"), "{html}");
    assert!(!html.contains("React with"), "the menu closed: {html}");
}

#[test]
fn a_message_that_takes_none_offers_none() {
    let (mut dom, buttons) = page(Reactions::default());
    click_new(&dom, &buttons);
    dom.render_immediate(&mut Mutations::default());
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains(EN.save_original), "{html}");
    assert!(!html.contains("emoji-picker"), "{html}");
    assert!(!html.contains(r#"class="reactions""#), "{html}");
}

/// Every button of a reaction on its way asks for what it says.
#[test]
fn a_reaction_on_its_way_can_be_dealt_with() {
    let job = OutboxJobId::new();
    let shown = |state| {
        let (mut dom, buttons) = page(Reactions {
            chips: vec![ReactionChip {
                emoji: "👍".into(),
                count: None,
                who: "You".into(),
                own: true,
            }],
            sends: vec![ReactionSend {
                emoji: "👍".into(),
                state,
            }],
            offered: Vec::new(),
        });
        click_new(&dom, &buttons);
        dom.render_immediate(&mut Mutations::default());
        let html = dioxus_ssr::render(&dom);
        let asked = ["cancel", "retry", "confirm"];
        let asked = asked.map(|what| html.contains(&format!("asked to {what} {job:?}")));
        (html, asked)
    };
    let (html, asked) = shown(ReactionSendState::Undo(job));
    assert!(html.contains("Undo 👍"), "{html}");
    assert_eq!(asked, [true, false, false]);

    let failed = SendProblem::Failed(job);
    let reason = Some("The server refused".to_owned());
    let (html, asked) = shown(ReactionSendState::Problem(failed, reason));
    assert!(html.contains("👍 not sent") && html.contains("The server refused"));
    assert!(html.contains(EN.remove), "{html}");
    assert_eq!(asked, [true, true, false]);

    let uncertain = SendProblem::Uncertain(job);
    let (html, asked) = shown(ReactionSendState::Problem(uncertain, None));
    assert!(html.contains("👍: status unknown"), "{html}");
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
