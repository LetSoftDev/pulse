//! The line icons of concept F (Duo-2): 24×24, stroke 1.8, round caps.
//! Always decorative (`aria-hidden`); the button carries the label.

use dioxus::prelude::*;

/// Which icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconName {
    /// Plus: attach, new.
    Plus,
    /// Magnifier.
    Search,
    /// Speech bubble: the chats tab.
    Chats,
    /// A person: the people tab.
    People,
    /// Gear: settings.
    Settings,
    /// Three dots: more actions.
    More,
    /// Arrow up: send.
    Send,
    /// Clock: send later.
    Clock,
    /// Calendar sheet: a meeting.
    Calendar,
    /// Cross: remove, close.
    Close,
    /// Arrow into a tray: download.
    Download,
    /// Arrow out of a tray: export.
    Upload,
    /// A sheet with a folded corner: a file.
    File,
    /// Two sheets: copy.
    Copy,
    /// A robot's head: mail sent by a program.
    Service,
    /// Check mark: done.
    Check,
    /// Arrow left: back.
    Back,
    /// Arrow out of a box: open in another app.
    Open,
    /// Chevron right: leads to another screen.
    Next,
    /// Chevron down: closed, opens below.
    Down,
    /// Chevron up: open, closes.
    Up,
    /// At sign: any mail provider.
    At,
    /// Padlock: kept private.
    Lock,
    /// Open padlock: not kept private.
    Unlocked,
    /// Push pin: listed before the others.
    Pin,
    /// Star.
    Star,
    /// Crossed bell: no notices.
    Muted,
    /// Circle with a slash: a blocked sender.
    Blocked,
    /// Exclamation mark in a circle: a problem.
    Alert,
}

/// An icon, `size` pixels square.
#[component]
pub fn Icon(name: IconName, #[props(default = 24)] size: u32) -> Element {
    let size = size.to_string();
    rsx! {
        svg {
            "aria-hidden": "true",
            class: "icon",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.8",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            {shape(name)}
        }
    }
}

fn shape(name: IconName) -> Element {
    match name {
        IconName::Plus => rsx! { path { d: "M12 5v14M5 12h14" } },
        IconName::Search => rsx! {
            circle { cx: "10.5", cy: "10.5", r: "6.5" }
            path { d: "m15.5 15.5 5 5" }
        },
        IconName::Clock => rsx! {
            circle { cx: "12", cy: "12", r: "8" }
            path { d: "M12 7.5V12l3 2" }
        },
        IconName::Calendar => rsx! {
            rect { x: "4", y: "5.5", width: "16", height: "14.5", rx: "3" }
            path { d: "M4 10.5h16M8.5 3.5v4M15.5 3.5v4" }
        },
        IconName::Chats => rsx! {
            path { d: "M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v7a2.5 2.5 0 0 1-2.5 2.5H11l-5 4v-4.1A2.5 2.5 0 0 1 4 13.5z" }
        },
        IconName::People => rsx! {
            circle { cx: "12", cy: "8", r: "4" }
            path { d: "M4.5 20c.6-3.6 3.6-5.5 7.5-5.5s6.9 1.9 7.5 5.5" }
        },
        IconName::Settings => rsx! {
            path { d: "M10.11 5.16L10.38 2.54L13.62 2.54L13.89 5.16L15.50 5.82L17.54 4.16L19.84 6.46L18.18 8.50L18.84 10.11L21.46 10.38L21.46 13.62L18.84 13.89L18.18 15.50L19.84 17.54L17.54 19.84L15.50 18.18L13.89 18.84L13.62 21.46L10.38 21.46L10.11 18.84L8.50 18.18L6.46 19.84L4.16 17.54L5.82 15.50L5.16 13.89L2.54 13.62L2.54 10.38L5.16 10.11L5.82 8.50L4.16 6.46L6.46 4.16L8.50 5.82z" }
            circle { cx: "12", cy: "12", r: "3.1" }
        },
        IconName::More => rsx! {
            circle { cx: "5", cy: "12", r: "1.2", fill: "currentColor" }
            circle { cx: "12", cy: "12", r: "1.2", fill: "currentColor" }
            circle { cx: "19", cy: "12", r: "1.2", fill: "currentColor" }
        },
        IconName::Send => rsx! { path { d: "M12 19V5M6 11l6-6 6 6" } },
        IconName::Close => rsx! { path { d: "m7 7 10 10M17 7 7 17" } },
        IconName::Download => rsx! { path { d: "M12 4v11M6.5 10l5.5 5.5 5.5-5.5M5 20h14" } },
        IconName::Upload => rsx! {
            path { d: "M12 4v11M7 9l5-5 5 5M5 14v4a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-4" }
        },
        IconName::File => rsx! {
            path { d: "M13.5 3.5H8A2.5 2.5 0 0 0 5.5 6v12A2.5 2.5 0 0 0 8 20.5h8a2.5 2.5 0 0 0 2.5-2.5V8.5zM13.5 3.5v5h5" }
        },
        IconName::Copy => rsx! {
            rect { x: "8.5", y: "8.5", width: "11", height: "11", rx: "3" }
            path { d: "M15.5 5.5V5a1.5 1.5 0 0 0-1.5-1.5H6A2.5 2.5 0 0 0 3.5 6v8A1.5 1.5 0 0 0 5 15.5h.5" }
        },
        IconName::Service => rsx! {
            rect { x: "4", y: "7", width: "16", height: "12", rx: "4" }
            path { d: "M12 3.5V7M9 12.5v1M15 12.5v1" }
        },
        IconName::Check => rsx! { path { d: "m5 12.5 4.5 4.5L19 7.5" } },
        IconName::Back => rsx! { path { d: "M15 5l-7 7 7 7" } },
        IconName::Next => rsx! { path { d: "m9.5 6 6 6-6 6" } },
        IconName::Down => rsx! { path { d: "m6 9.5 6 6 6-6" } },
        IconName::Up => rsx! { path { d: "m6 14.5 6-6 6 6" } },
        IconName::At => rsx! {
            circle { cx: "12", cy: "12", r: "3.6" }
            path { d: "M15.6 9v4.2a2.4 2.4 0 0 0 4.8 0V12a8.4 8.4 0 1 0-3.3 6.7" }
        },
        IconName::Lock => rsx! {
            rect { x: "5", y: "10.5", width: "14", height: "10", rx: "3" }
            path { d: "M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5" }
        },
        IconName::Star => rsx! {
            path { d: "M12 3.8l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8z" }
        },
        IconName::Unlocked => rsx! {
            rect { x: "5", y: "10.5", width: "14", height: "10", rx: "3" }
            path { d: "M8.5 10.5V7a3.5 3.5 0 0 1 6.8-1.2" }
        },
        IconName::Pin => rsx! {
            path { d: "M9 4h6M10 4v5.5L7 13.5h10L14 9.5V4M12 13.5V20" }
        },
        IconName::Muted => rsx! {
            path { d: "M8.2 8.8V12.5L6 16h10M10 5.4A4.5 4.5 0 0 1 16.5 9.5V12.5M10.3 19.2a2 2 0 0 0 3.4 0M4.5 4.5l15 15" }
        },
        IconName::Blocked => rsx! {
            circle { cx: "12", cy: "12", r: "8" }
            path { d: "m6.5 6.5 11 11" }
        },
        IconName::Alert => rsx! {
            circle { cx: "12", cy: "12", r: "9" }
            path { d: "M12 7.5V13M12 16.3v.2" }
        },
        IconName::Open => rsx! {
            path { d: "M13.5 4.5H19.5V10.5M19.5 4.5l-8 8" }
            path { d: "M17.5 13.5v5a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1v-11a1 1 0 0 1 1-1h5" }
        },
    }
}
