//! The user's own colours: the circle that opens the picker, and the picker.

use dioxus::prelude::*;
use pulse_core::model::{Accent, OwnMessages, Rgb, Settings, Theme};

use super::appearance::PreviewMessage;
use super::colour_sliders::{Brightness, Plane};
use crate::components::typed::TypedInput;
use crate::components::{
    Icon, IconButton, IconName, RadioGroup, RadioOption, Segmented, TextButton,
};
use crate::context::use_strings;
use crate::view::own_picker::{Edited, OwnPicker};
use crate::view::shades::AccentLook;

/// Before the accents: every hue around the own colour. `chosen` while that is
/// the accent.
#[component]
pub(super) fn OwnAccentButton(own: Rgb, chosen: bool, onclick: EventHandler<()>) -> Element {
    let s = use_strings();
    let look = AccentLook::of(&own_settings(Settings::default(), own, OwnMessages::Accent));
    rsx! {
        button {
            r#type: "button",
            class: "own-accent-button",
            "aria-label": s.accent_own,
            title: s.accent_own,
            "aria-haspopup": "dialog",
            "aria-current": if chosen { "true" },
            onclick: move |_| onclick.call(()),
            span {
                class: "accent-swatch own",
                "data-accent": look.accent,
                style: look.style,
            }
        }
    }
}

/// `settings` with these colours as the accent.
fn own_settings(settings: Settings, own_accent: Rgb, own_messages: OwnMessages) -> Settings {
    Settings {
        accent: Accent::Own,
        own_accent,
        own_messages,
        ..settings
    }
}

/// The picker: for the accent or for the messages, a sample in the light and
/// in the dark, the code of the colour, a plane of hues, the brightness.
/// Nothing is saved before *Apply*. Escape cancels.
#[component]
pub fn OwnAccentDialog(
    settings: Settings,
    onapply: EventHandler<(Rgb, OwnMessages)>,
    oncancel: EventHandler<()>,
    /// Opened at the messages: for the preview.
    #[props(default)]
    messages: bool,
) -> Element {
    let mut picker = use_signal(|| {
        let mut picker = OwnPicker::new(&settings);
        if messages {
            picker.edit(Edited::First);
        }
        picker
    });
    rsx! {
        div {
            class: "dialog-backdrop",
            // A click beside the controls moves the focus here instead of out
            // of the dialog, where Escape would not be heard.
            tabindex: "-1",
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    event.prevent_default();
                    oncancel.call(());
                }
            },
            // Here, not on the plane: a drag goes on outside of it.
            onpointermove: move |event| {
                if picker.peek().colour().is_dragging() {
                    let (at, held) = (event.client_coordinates(), !event.held_buttons().is_empty());
                    picker.write().change(|colour| colour.drag((at.x, at.y), held));
                }
            },
            onpointerup: move |_| picker.write().change(|colour| colour.let_go()),
            PickerForm { settings, picker, onapply, oncancel }
        }
    }
}

#[component]
fn PickerForm(
    settings: Settings,
    picker: Signal<OwnPicker>,
    onapply: EventHandler<(Rgb, OwnMessages)>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let shown = picker();
    let colour = shown.colour().colour();
    let ready = shown.colour().picked().is_some();
    let picked = (shown.accent(), shown.messages());
    let onpick = move |to| picker.write().change(|colour| colour.pick(to));
    rsx! {
        form {
            class: "dialog",
            role: "dialog",
            "aria-modal": "true",
            "aria-labelledby": "dialog-title",
            onsubmit: move |event| {
                event.prevent_default();
                if ready {
                    onapply.call(picked);
                }
            },
            h2 { id: "dialog-title", class: "dialog-title", {s.accent_own} }
            Segmented {
                label: s.accent_own,
                options: vec![s.own_accent_part.to_owned(), s.messages.to_owned()],
                selected: usize::from(shown.edited() != Edited::Accent),
                onselect: move |index: usize| {
                    let edited = if index == 0 { Edited::Accent } else { Edited::First };
                    picker.write().edit(edited);
                },
            }
            Samples { settings: own_settings(settings, picked.0, picked.1) }
            CodeRow { picker }
            Plane {
                colour,
                onpick,
                ongrab: move |(window, plane)| {
                    picker.write().change(|colour| colour.grab(window, plane));
                },
            }
            Brightness { colour, onpick }
            p { class: "own-accent-about", {s.accent_own_about} }
            div { class: "dialog-actions",
                if shown.edited() != Edited::Accent {
                    ResetMessages { picker }
                }
                TextButton { label: s.cancel, onclick: move |()| oncancel.call(()) }
                button { r#type: "submit", class: "btn-primary", disabled: !ready, {s.apply} }
            }
        }
    }
}

/// Gives the messages the colour of the accent again. It stays when there is
/// nothing to reset, not even `disabled`: either would take the focus away,
/// and Escape would not be heard.
#[component]
fn ResetMessages(picker: Signal<OwnPicker>) -> Element {
    let s = use_strings();
    let follows = picker.read().messages() == OwnMessages::Accent;
    rsx! {
        button {
            r#type: "button",
            class: "btn-text reset-colour",
            "aria-disabled": if follows { "true" },
            onclick: move |_| picker.write().reset_messages(),
            {s.reset_colour}
        }
    }
}

/// The code of the shown colour; for messages also which of two colours it is,
/// and the button that adds the second one or takes one away.
#[component]
fn CodeRow(picker: Signal<OwnPicker>) -> Element {
    let s = use_strings();
    let shown = picker();
    let wrong = shown.colour().picked().is_none();
    let for_messages = shown.edited() != Edited::Accent;
    let gradient = match shown.messages() {
        OwnMessages::Gradient(first, second) if for_messages => Some([first, second]),
        _ => None,
    };
    rsx! {
        div { class: "colour-code",
            if let Some([first, second]) = gradient {
                RadioGroup {
                    class: "colour-dots",
                    label: s.messages,
                    options: vec![dot(first, s.first_colour), dot(second, s.second_colour)],
                    selected: usize::from(shown.edited() == Edited::Second),
                    onselect: move |index: usize| {
                        let edited = if index == 0 { Edited::First } else { Edited::Second };
                        picker.write().edit(edited);
                    },
                }
            }
            TypedInput {
                class: "field-input",
                r#type: "text",
                autocomplete: "off",
                "aria-label": s.colour_code,
                "aria-invalid": if wrong { "true" },
                "aria-describedby": if wrong { "colour-code-error" },
                value: shown.colour().code(),
                onmounted: move |event: MountedEvent| async move {
                    let _ = event.data().set_focus(true).await;
                },
                oninput: move |text: String| {
                    picker.write().change(|colour| colour.type_code(text));
                },
            }
            // One button for both, so that it keeps the focus.
            if for_messages {
                IconButton {
                    icon: if gradient.is_some() { IconName::Close } else { IconName::Plus },
                    label: if gradient.is_some() { s.remove_colour } else { s.add_colour },
                    onclick: move |()| {
                        let mut picker = picker.write();
                        if gradient.is_some() {
                            picker.remove_shown();
                        } else {
                            picker.add_second();
                        }
                    },
                }
            }
        }
        if wrong {
            span { id: "colour-code-error", class: "field-error",
                Icon { name: IconName::Alert, size: 20 }
                span { {s.colour_code_hint} }
            }
        }
    }
}

/// One colour of a gradient.
fn dot(colour: Rgb, name: &'static str) -> RadioOption {
    RadioOption {
        face: rsx! { span { class: "colour-dot", style: "--picked: {colour}" } },
        name: Some(name),
    }
}

/// Two messages in the user's light theme and two in the dark one.
#[component]
fn Samples(settings: Settings) -> Element {
    let s = use_strings();
    let look = AccentLook::of(&settings);
    rsx! {
        div { class: "own-accent-samples", role: "img", "aria-label": s.theme_preview,
            for theme in [Theme::Light, Theme::Dark] {
                div {
                    key: "{theme.as_str()}",
                    "data-theme": theme.as_str(),
                    "data-light": settings.light_theme.as_str(),
                    "data-dark": settings.dark_theme.as_str(),
                    "data-accent": look.accent,
                    "data-messages": look.messages,
                    style: look.style.clone(),
                    PreviewMessage { side: "in", text: s.preview_question, time: "09:18" }
                    PreviewMessage { side: "out", text: s.preview_answer, time: "09:20" }
                }
            }
        }
    }
}
