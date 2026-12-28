//! The user's own accent: the circle that opens the picker, and the picker.

use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;
use pulse_core::model::{Accent, Rgb, Settings, Theme};

use super::appearance::PreviewMessage;
use crate::components::{FieldKind, TextField};
use crate::context::use_strings;
use crate::view::colour_picker::ColourPicker;
use crate::view::hsv::{Hsv, PLANE};
use crate::view::shades::accent_look;

/// Before the accents: every hue around the own colour. `chosen` while that is
/// the accent.
#[component]
pub(super) fn OwnAccentButton(own: Rgb, chosen: bool, onclick: EventHandler<()>) -> Element {
    let s = use_strings();
    let (accent, style) = accent_look(Accent::Own, own);
    rsx! {
        button {
            r#type: "button",
            class: "own-accent-button",
            "aria-label": s.accent_own,
            title: s.accent_own,
            "aria-haspopup": "dialog",
            "aria-current": if chosen { "true" },
            onclick: move |_| onclick.call(()),
            span { class: "accent-swatch own", "data-accent": accent, style }
        }
    }
}

/// The picker: a sample in the light and in the dark, the code of the colour,
/// a plane of hues, the brightness. Nothing is saved before *Apply*.
/// Escape cancels.
#[component]
pub fn OwnAccentDialog(
    settings: Settings,
    onapply: EventHandler<Rgb>,
    oncancel: EventHandler<()>,
) -> Element {
    let mut picker = use_signal(|| ColourPicker::new(settings.own_accent));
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
                if picker.peek().is_dragging() {
                    let at = event.client_coordinates();
                    picker.write().drag((at.x, at.y), !event.held_buttons().is_empty());
                }
            },
            onpointerup: move |_| picker.write().let_go(),
            PickerForm { settings, picker, onapply, oncancel }
        }
    }
}

#[component]
fn PickerForm(
    settings: Settings,
    picker: Signal<ColourPicker>,
    onapply: EventHandler<Rgb>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let shown = picker();
    let (colour, picked) = (shown.colour(), shown.picked());
    let onpick = move |colour: Hsv| picker.write().pick(colour);
    rsx! {
        form {
            class: "dialog",
            role: "dialog",
            "aria-modal": "true",
            "aria-labelledby": "dialog-title",
            onsubmit: move |event| {
                event.prevent_default();
                if let Some(colour) = picked {
                    onapply.call(colour);
                }
            },
            h2 { id: "dialog-title", class: "dialog-title", {s.accent_own} }
            Samples { settings, own: colour.colour() }
            TextField {
                id: "own-accent-code",
                label: s.colour_code,
                value: shown.code(),
                kind: FieldKind::Text,
                hint: s.colour_code_hint,
                error: picked.is_none().then(|| s.colour_code_hint.to_owned()),
                autofocus: true,
                oninput: move |code| picker.write().type_code(code),
            }
            Plane {
                colour,
                onpick,
                ongrab: move |(window, plane)| picker.write().grab(window, plane),
            }
            Brightness { colour, onpick }
            p { class: "own-accent-about", {s.accent_own_about} }
            div { class: "dialog-actions",
                button {
                    r#type: "button",
                    class: "btn-text",
                    onclick: move |_| oncancel.call(()),
                    {s.cancel}
                }
                button {
                    r#type: "submit",
                    class: "btn-primary",
                    disabled: picked.is_none(),
                    {s.apply}
                }
            }
        }
    }
}

/// Two messages in the user's light theme and two in the dark one, with the
/// colour as the accent.
#[component]
fn Samples(settings: Settings, own: Rgb) -> Element {
    let s = use_strings();
    let (accent, style) = accent_look(Accent::Own, own);
    rsx! {
        div { class: "own-accent-samples", role: "img", "aria-label": s.theme_preview,
            for theme in [Theme::Light, Theme::Dark] {
                div {
                    key: "{theme.as_str()}",
                    "data-theme": theme.as_str(),
                    "data-light": settings.light_theme.as_str(),
                    "data-dark": settings.dark_theme.as_str(),
                    "data-accent": accent,
                    style: style.clone(),
                    PreviewMessage { side: "in", text: s.preview_question, time: "09:18" }
                    PreviewMessage { side: "out", text: s.preview_answer, time: "09:20" }
                }
            }
        }
    }
}

/// A place in CSS pixels.
type Point = (f64, f64);

/// Hue and saturation. `ongrab` says where the pointer went down, in the
/// window and in the plane. The keyboard has a slider for each, unseen.
#[component]
fn Plane(colour: Hsv, onpick: EventHandler<Hsv>, ongrab: EventHandler<(Point, Point)>) -> Element {
    let s = use_strings();
    let (width, height) = PLANE;
    let (x, y) = colour.place();
    rsx! {
        div {
            class: "colour-plane",
            style: "width: {width}px; height: {height}px",
            // The focus stays in the code, where Enter applies.
            onmousedown: move |event| event.prevent_default(),
            onpointerdown: move |event| {
                if event.trigger_button() == Some(MouseButton::Primary) {
                    let (window, plane) = (event.client_coordinates(), event.element_coordinates());
                    ongrab.call(((window.x, window.y), (plane.x, plane.y)));
                }
            },
            input {
                r#type: "range",
                class: "visually-hidden",
                "aria-label": s.colour_hue,
                min: "0",
                max: "359",
                value: "{colour.hue.floor()}",
                oninput: move |event| {
                    if let Ok(hue) = event.value().parse() {
                        onpick.call(Hsv { hue, ..colour });
                    }
                },
            }
            input {
                r#type: "range",
                class: "visually-hidden",
                "aria-label": s.colour_saturation,
                min: "0",
                max: "100",
                value: percent(colour.saturation),
                oninput: move |event| {
                    if let Some(saturation) = part(&event.value()) {
                        onpick.call(Hsv { saturation, ..colour });
                    }
                },
            }
            span {
                class: "colour-thumb",
                style: "left: {x}px; top: {y}px; --picked: {colour.colour()}",
            }
        }
    }
}

/// From black to the colour at its brightest.
#[component]
fn Brightness(colour: Hsv, onpick: EventHandler<Hsv>) -> Element {
    let s = use_strings();
    rsx! {
        input {
            r#type: "range",
            class: "colour-brightness",
            style: "--picked: {colour.colour()}; --brightest: {colour.brightest()}",
            "aria-label": s.colour_brightness,
            min: "0",
            max: "100",
            value: percent(colour.brightness),
            oninput: move |event| {
                if let Some(brightness) = part(&event.value()) {
                    onpick.call(Hsv { brightness, ..colour });
                }
            },
        }
    }
}

/// A part of one as a slider has it.
fn percent(part: f64) -> String {
    (part * 100.0).round().to_string()
}

/// And back.
fn part(value: &str) -> Option<f64> {
    let percent: f64 = value.parse().ok()?;
    Some(percent / 100.0)
}
