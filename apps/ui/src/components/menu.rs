//! A disclosure menu: a *More* button that shows a few action buttons
//! (the message menu, the chat menu).

use std::rc::Rc;

use dioxus::prelude::*;

use super::icon::{Icon, IconName};

/// Whether the menu around a [`MenuItem`] is open; an item closes it.
#[derive(Clone, Copy)]
struct MenuOpen(Signal<bool>);

/// A disclosure, not an ARIA menu: the items are plain buttons in the tab
/// order. Open, it stays visible; Escape (focus goes back to the *More*
/// button) or the pointer leaving it closes it, so no hidden button can
/// take a click. `class` is the wrapper's class, which places it; `open`
/// makes it start open (the preview gallery shows it so).
#[component]
pub fn Menu(
    #[props(into)] label: String,
    #[props(into)] class: String,
    #[props(default)] open: bool,
    children: Element,
) -> Element {
    let mut shown = use_signal(move || open);
    let mut trigger = use_signal(|| None::<Rc<MountedData>>);
    use_context_provider(|| MenuOpen(shown));
    rsx! {
        div {
            class: "{class}",
            class: if shown() { "open" },
            onkeydown: move |event| {
                if event.key() == Key::Escape && shown() {
                    event.prevent_default();
                    shown.set(false);
                    if let Some(trigger) = trigger.peek().clone() {
                        spawn(async move {
                            let _ = trigger.set_focus(true).await;
                        });
                    }
                }
            },
            onmouseleave: move |_| shown.set(false),
            button {
                r#type: "button",
                class: "more",
                "aria-label": "{label}",
                title: "{label}",
                "aria-expanded": if shown() { "true" } else { "false" },
                onmounted: move |event: MountedEvent| trigger.set(Some(event.data())),
                onclick: move |_| shown.toggle(),
                Icon { name: IconName::More, size: 20 }
            }
            if shown() {
                div { class: "menu", {children} }
            }
        }
    }
}

/// An item of a [`Menu`]: a button that closes the menu, then acts.
/// `danger` colours an action that deletes something.
#[component]
pub fn MenuItem(
    #[props(default)] danger: bool,
    onclick: EventHandler<()>,
    children: Element,
) -> Element {
    let MenuOpen(mut shown) = use_context::<MenuOpen>();
    rsx! {
        button {
            r#type: "button",
            class: if danger { "danger" },
            onclick: move |_| {
                shown.set(false);
                onclick.call(());
            },
            {children}
        }
    }
}
