//! Menus of action buttons: a disclosure behind a *More* button
//! ([`Menu`]) and one at the pointer after a right click
//! ([`ContextMenu`]).

use std::rc::Rc;

use dioxus::prelude::*;

use super::icon::{Icon, IconName};

/// Closes the menu around a [`MenuItem`].
#[derive(Clone, Copy)]
struct CloseMenu(EventHandler<()>);

/// Closes the menu around the calling component, which is not a [`MenuItem`].
pub(super) fn use_close_menu() -> EventHandler<()> {
    use_context::<CloseMenu>().0
}

/// A disclosure, not an ARIA menu: the items are plain buttons in the tab
/// order. Open, it stays until an item is chosen, a click lands beside it
/// or Escape is pressed (focus goes back to the *More* button). The
/// pointer leaving it does not close it: on its way from the button to the
/// items it crosses a gap. `class` is the wrapper's class, which places
/// it. In a list that scrolls, give the number of `items` instead: the menu
/// then opens where the button was clicked and stays inside the window.
/// `open` makes it start open (the preview gallery shows it so).
#[component]
pub fn Menu(
    #[props(into)] label: String,
    #[props(into)] class: String,
    #[props(default)] open: bool,
    items: Option<usize>,
    children: Element,
) -> Element {
    let mut shown = use_signal(move || open);
    let mut at = use_signal(MenuPoint::default);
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
                // Pressed with a key, WebKit puts the click on the button.
                onclick: move |event: MouseEvent| {
                    let point = event.client_coordinates();
                    at.set(MenuPoint { x: point.x, y: point.y });
                    shown.toggle();
                },
                Icon { name: IconName::More, size: 20 }
            }
            if shown() {
                MenuBackdrop { onclose: move |()| shown.set(false) }
                div {
                    class: "menu",
                    class: if items.is_some() { "context-menu" },
                    style: items.map(|items| at().style(items)),
                    role: "group",
                    "aria-label": "{label}",
                    tabindex: "-1",
                    onmounted: take_focus,
                    {children}
                }
            }
        }
    }
}

/// Where the pointer was, in the window's CSS pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuPoint {
    /// From the left edge.
    pub x: f64,
    /// From the top edge.
    pub y: f64,
}

impl MenuPoint {
    /// What the style `.context-menu` needs to place a menu of `items` here.
    fn style(self, items: usize) -> String {
        format!(
            "--menu-x: {}px; --menu-y: {}px; --menu-items: {items}",
            self.x, self.y
        )
    }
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
            style: at.style(items),
            onmounted: take_focus,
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

/// Gives an opened menu the keyboard focus, so Tab reaches its items and
/// Escape closes it: in WebKit a click gives a button none.
async fn take_focus(event: MountedEvent) {
    let _ = event.data().set_focus(true).await;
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
    let close = use_close_menu();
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
