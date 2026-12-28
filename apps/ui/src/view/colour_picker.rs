//! What the colour picker holds while it is open: the colour, its code as
//! typed, and the pointer that drags in the plane.

use pulse_core::model::Rgb;

use super::hsv::Hsv;

/// A point or a distance in CSS pixels, to the right and down.
type Point = (f64, f64);

/// The open picker.
#[derive(Clone, Debug, PartialEq)]
pub struct ColourPicker {
    colour: Hsv,
    code: String,
    /// Where the plane is in the window, while the pointer drags in it.
    plane: Option<Point>,
}

impl ColourPicker {
    /// Opened with `colour`.
    #[must_use]
    pub fn new(colour: Rgb) -> Self {
        Self {
            colour: Hsv::of(colour, None),
            code: colour.to_string(),
            plane: None,
        }
    }

    /// The colour to show: the last one there was, while the code is none.
    #[must_use]
    pub const fn colour(&self) -> Hsv {
        self.colour
    }

    /// The code as typed.
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The colour to apply: none while the code is unfinished or wrong.
    #[must_use]
    pub fn picked(&self) -> Option<Rgb> {
        typed_colour(&self.code)
    }

    /// Takes `colour` from a slider.
    pub fn pick(&mut self, colour: Hsv) {
        self.colour = colour;
        self.code = colour.colour().to_string();
    }

    /// Takes the code as it is typed.
    pub fn type_code(&mut self, code: String) {
        if let Some(colour) = typed_colour(&code) {
            self.colour = Hsv::of(colour, Some(self.colour));
        }
        self.code = code;
    }

    /// The pointer went down in the plane: a place in the window and the same
    /// one in the plane.
    pub fn grab(&mut self, window: Point, plane: Point) {
        self.plane = Some((window.0 - plane.0, window.1 - plane.1));
        self.pick(self.colour.at(plane.0, plane.1));
    }

    /// The pointer moved in the window. `held` is whether its button is still
    /// down: it may have been let go outside the window, unnoticed.
    pub fn drag(&mut self, window: Point, held: bool) {
        if !held {
            self.let_go();
        } else if let Some((left, top)) = self.plane {
            self.pick(self.colour.at(window.0 - left, window.1 - top));
        }
    }

    /// Whether the pointer drags in the plane.
    #[must_use]
    pub const fn is_dragging(&self) -> bool {
        self.plane.is_some()
    }

    /// The pointer's button went up.
    pub const fn let_go(&mut self) {
        self.plane = None;
    }
}

/// A colour code as people type and paste it: with or without `#`.
fn typed_colour(text: &str) -> Option<Rgb> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    Rgb::parse(&format!("#{digits}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::hsv::PLANE;

    const BLUE: Rgb = Rgb::new(0x24, 0x81, 0xCC);
    const RED: Rgb = Rgb::new(255, 0, 0);
    const CYAN: Rgb = Rgb::new(0, 255, 255);

    #[test]
    fn it_opens_with_the_colour_there_is() {
        let picker = ColourPicker::new(BLUE);
        assert_eq!(picker.code(), BLUE.to_string());
        assert_eq!(picker.picked(), Some(BLUE));
        assert_eq!(picker.colour().colour(), BLUE);
    }

    #[test]
    fn a_drag_goes_on_outside_the_plane_until_the_button_is_up() {
        let (width, _) = PLANE;
        let mut picker = ColourPicker::new(RED);
        // The plane begins at (100, 400) in the window.
        picker.drag((100.0 + width / 2.0, 400.0), true);
        assert_eq!(picker.picked(), Some(RED), "nothing is dragged yet");
        picker.grab((110.0, 420.0), (10.0, 20.0));
        picker.drag((100.0 + width / 2.0, 200.0), true);
        assert_eq!(picker.picked(), Some(CYAN), "above the plane");
        picker.let_go();
        picker.drag((100.0, 400.0), true);
        assert_eq!(picker.picked(), Some(CYAN));
    }

    #[test]
    fn a_button_let_go_outside_the_window_ends_the_drag() {
        let (width, _) = PLANE;
        let mut picker = ColourPicker::new(RED);
        picker.grab((width / 2.0, 0.0), (width / 2.0, 0.0));
        assert!(picker.is_dragging());
        picker.drag((0.0, 0.0), false);
        assert!(!picker.is_dragging());
        picker.drag((0.0, 0.0), true);
        assert_eq!(picker.picked(), Some(CYAN));
    }

    #[test]
    fn an_unfinished_code_keeps_the_colour_but_cannot_be_applied() {
        let mut picker = ColourPicker::new(BLUE);
        picker.type_code("ff00".into());
        assert_eq!((picker.code(), picker.picked()), ("ff00", None));
        assert_eq!(picker.colour().colour(), BLUE);
        picker.type_code("ff0000".into());
        assert_eq!(picker.picked(), Some(RED));
        assert_eq!(picker.colour().colour(), RED);
        assert_eq!(picker.code(), "ff0000", "as typed");
        picker.type_code("x".into());
        picker.pick(picker.colour());
        assert_eq!(picker.picked(), Some(RED), "a slider writes the code anew");
    }

    #[test]
    fn a_code_is_read_with_or_without_the_hash() {
        for text in [BLUE.to_string(), "2481cc".into(), format!(" {BLUE}\n")] {
            assert_eq!(typed_colour(&text), Some(BLUE), "{text}");
        }
        for text in ["", "#", "2481C", "##", "blue"] {
            assert_eq!(typed_colour(text), None, "{text}");
        }
    }
}
