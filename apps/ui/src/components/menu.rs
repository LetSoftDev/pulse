//! Menus of action buttons: a disclosure behind a *More* button
//! ([`Menu`]) and one at the pointer after a right click
//! ([`ContextMenu`]).

use std::rc::Rc;

use dioxus::prelude::*;

use super::icon::{Icon, IconName};

/// Closes the menu around a [`MenuItem`].
#[derive(Clone, Copy)]
struct CloseMenu(EventHandler<()>);

/// A disclosure, not an ARIA menu: the items are plain buttons in the tab
/// order. Open, it stays until an item is chosen, a click lands beside it
/// or Escape is pressed (focus goes back to the *More* button). The
/// pointer leaving it does not close it: on its way from the button to the
/// items it crosses a gap. `class` is the wrapper's class, which places
/// it; `open` makes it start open (the preview gallery shows it so).
#[component]
pub fn Menu(
    #[props(into)] label: String,
    #[props(into)] class: String,
    #[props(default)] open: bool,
    children: Element,
) -> Element {
    let mut shown = use_signal(move || open);
    let mut trigger = use_signal(|| None::<Rc<MountedData>>);
    use_context_provider(|| CloseMenu(EventHandler::new(move |()| shown.set(false))));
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
                MenuBackdrop { onclose: move |()| shown.set(false) }
                div { class: "menu", {children} }
            }
        }
    }
}

/// Where the pointer was, in the window's CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuPoint {
    /// From the left edge.
    pub x: f64,
    /// From the top edge.
    pub y: f64,
}

/// A menu of `items` [`MenuItem`]s at the pointer, called `label` for
/// screen readers. It takes the focus, so Tab reaches its items; an item,
/// a click beside it and Escape close it (`onclose`). `items` lets the
/// style keep it inside the window.
#[component]
pub fn ContextMenu(
    #[props(into)] label: String,
    at: MenuPoint,
    items: usize,
    onclose: EventHandler<()>,
    children: Element,
) -> Element {
    use_context_provider(|| CloseMenu(onclose));
    rsx! {
        MenuBackdrop { onclose }
        div {
            class: "menu context-menu",
            role: "group",
            "aria-label": "{label}",
            tabindex: "-1",
            style: "--menu-x: {at.x}px; --menu-y: {at.y}px; --menu-items: {items}",
            onmounted: move |event: MountedEvent| async move {
                let _ = event.data().set_focus(true).await;
            },
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    event.prevent_default();
                    onclose.call(());
                }
            },
            {children}
        }
    }
}

/// Covers the window under an open menu: a click beside the menu closes
/// it and does nothing else.
#[component]
fn MenuBackdrop(onclose: EventHandler<()>) -> Element {
    rsx! {
        div {
            class: "menu-backdrop",
            "aria-hidden": "true",
            onclick: move |_| onclose.call(()),
            oncontextmenu: move |event| {
                event.prevent_default();
                onclose.call(());
            },
        }
    }
}

/// An item of a menu: a button that closes the menu, then acts.
/// `danger` colours an action that deletes something.
#[component]
pub fn MenuItem(
    #[props(default)] danger: bool,
    onclick: EventHandler<()>,
    children: Element,
) -> Element {
    let CloseMenu(close) = use_context::<CloseMenu>();
    rsx! {
        button {
            r#type: "button",
            class: if danger { "danger" },
            onclick: move |_| {
                close.call(());
                onclick.call(());
            },
            {children}
        }
    }
}
