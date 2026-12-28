//! What a colour is picked with: a plane of hues and a slider of brightness.

use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;

use crate::context::use_strings;
use crate::view::hsv::{Hsv, PLANE};

/// A place in CSS pixels.
pub(super) type Point = (f64, f64);

/// Hue and saturation. `ongrab` says where the pointer went down, in the
/// window and in the plane. The keyboard has a slider for each, unseen.
#[component]
pub(super) fn Plane(
    colour: Hsv,
    onpick: EventHandler<Hsv>,
    ongrab: EventHandler<(Point, Point)>,
) -> Element {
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
pub(super) fn Brightness(colour: Hsv, onpick: EventHandler<Hsv>) -> Element {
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
