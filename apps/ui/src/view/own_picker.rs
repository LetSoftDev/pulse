//! The picker of the user's own colours: the accent and one or two colours of
//! their messages, one of them edited at a time.

use pulse_core::model::{OwnMessages, Rgb, Settings};

use super::colour_picker::ColourPicker;
use super::hsv::Hsv;

/// What the picker's colour is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edited {
    /// The accent.
    Accent,
    /// The first colour of messages, or the only one.
    First,
    /// The second colour of messages.
    Second,
}

/// The open dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnPicker {
    accent: Rgb,
    messages: OwnMessages,
    edited: Edited,
    colour: ColourPicker,
}

impl OwnPicker {
    /// Opened with the colours of `settings`, at the accent.
    #[must_use]
    pub fn new(settings: &Settings) -> Self {
        Self {
            accent: settings.own_accent,
            messages: settings.own_messages,
            edited: Edited::Accent,
            colour: ColourPicker::new(settings.own_accent),
        }
    }

    /// The accent as picked so far.
    #[must_use]
    pub const fn accent(&self) -> Rgb {
        self.accent
    }

    /// The messages as picked so far.
    #[must_use]
    pub const fn messages(&self) -> OwnMessages {
        self.messages
    }

    /// Which colour the plane, the slider and the code show.
    #[must_use]
    pub const fn edited(&self) -> Edited {
        self.edited
    }

    /// That colour.
    #[must_use]
    pub const fn colour(&self) -> &ColourPicker {
        &self.colour
    }

    /// Shows another colour. A code that is unfinished is forgotten.
    pub fn edit(&mut self, edited: Edited) {
        self.edited = edited;
        self.colour = ColourPicker::new(self.taken());
    }

    /// The shown colour as last taken: not an unfinished code.
    const fn taken(&self) -> Rgb {
        match (self.edited, self.messages) {
            (Edited::Accent, _) | (_, OwnMessages::Accent) => self.accent,
            (Edited::First, OwnMessages::Plain(first) | OwnMessages::Gradient(first, _))
            | (Edited::Second, OwnMessages::Plain(first)) => first,
            (Edited::Second, OwnMessages::Gradient(_, second)) => second,
        }
    }

    /// Changes the shown colour by `change`: a slider, the pointer, the code.
    pub fn change(&mut self, change: impl FnOnce(&mut ColourPicker)) {
        change(&mut self.colour);
        // Messages in the colour of the accent go on following it.
        if let Some(colour) = self.colour.picked().filter(|new| *new != self.taken()) {
            self.take(colour);
        }
    }

    fn take(&mut self, colour: Rgb) {
        match (self.edited, self.messages) {
            (Edited::Accent, _) => self.accent = colour,
            (Edited::First, OwnMessages::Gradient(_, second)) => {
                self.messages = OwnMessages::Gradient(colour, second);
            }
            (Edited::Second, OwnMessages::Gradient(first, _)) => {
                self.messages = OwnMessages::Gradient(first, colour);
            }
            (Edited::First | Edited::Second, _) => self.messages = OwnMessages::Plain(colour),
        }
    }

    /// Makes the messages a gradient and shows its second colour: a
    /// neighbour of the first, so that there is something to see.
    pub fn add_second(&mut self) {
        let first = match self.messages {
            OwnMessages::Accent => self.accent,
            OwnMessages::Plain(first) => first,
            OwnMessages::Gradient(..) => return,
        };
        let start = Hsv::of(first, None);
        let second = Hsv {
            hue: (start.hue + 60.0) % 360.0,
            // A grey has no neighbours.
            saturation: start.saturation.max(0.5),
            brightness: start.brightness.max(0.5),
        };
        self.messages = OwnMessages::Gradient(first, second.colour());
        self.edit(Edited::Second);
    }

    /// Takes the shown colour of a gradient away.
    pub fn remove_shown(&mut self) {
        if let OwnMessages::Gradient(first, second) = self.messages {
            let left = if self.edited == Edited::First {
                second
            } else {
                first
            };
            self.messages = OwnMessages::Plain(left);
            self.edit(Edited::First);
        }
    }

    /// Gives the messages the colour of the accent again.
    pub fn reset_messages(&mut self) {
        self.messages = OwnMessages::Accent;
        self.edit(Edited::First);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: Rgb = Rgb::new(0x24, 0x81, 0xCC);
    const RED: Rgb = Rgb::new(255, 0, 0);
    const LIME: Rgb = Rgb::new(0xA6, 0xCE, 0x39);

    fn opened(own_messages: OwnMessages) -> OwnPicker {
        OwnPicker::new(&Settings {
            own_accent: BLUE,
            own_messages,
            ..Settings::default()
        })
    }

    fn typed(picker: &mut OwnPicker, colour: Rgb) {
        picker.change(|shown| shown.type_code(colour.to_string()));
    }

    #[test]
    fn messages_follow_the_accent_until_they_get_a_colour() {
        let mut picker = opened(OwnMessages::Accent);
        picker.edit(Edited::First);
        assert_eq!(picker.colour().picked(), Some(BLUE));
        typed(&mut picker, BLUE);
        assert_eq!(picker.messages(), OwnMessages::Accent, "only looked at");
        typed(&mut picker, RED);
        assert_eq!(picker.messages(), OwnMessages::Plain(RED));
        assert_eq!(picker.accent(), BLUE);
        picker.reset_messages();
        assert_eq!(picker.messages(), OwnMessages::Accent);
        assert_eq!(picker.colour().picked(), Some(BLUE));
    }

    #[test]
    fn the_same_code_typed_again_changes_nothing() {
        let mut picker = opened(OwnMessages::Accent);
        picker.edit(Edited::First);
        picker.change(|shown| shown.type_code("2481C".into()));
        typed(&mut picker, BLUE);
        assert_eq!(picker.messages(), OwnMessages::Accent);
    }

    #[test]
    fn a_second_colour_makes_a_gradient() {
        let mut picker = opened(OwnMessages::Accent);
        picker.edit(Edited::First);
        picker.add_second();
        assert_eq!(picker.edited(), Edited::Second);
        let OwnMessages::Gradient(BLUE, second) = picker.messages() else {
            panic!("a gradient from the accent: {:?}", picker.messages());
        };
        assert_ne!(second, BLUE);
        typed(&mut picker, RED);
        picker.edit(Edited::First);
        typed(&mut picker, LIME);
        assert_eq!(picker.messages(), OwnMessages::Gradient(LIME, RED));
        assert_eq!(picker.accent(), BLUE);
    }

    #[test]
    fn either_colour_of_a_gradient_can_go() {
        for (shown, left) in [(Edited::First, RED), (Edited::Second, LIME)] {
            let mut picker = opened(OwnMessages::Gradient(LIME, RED));
            picker.edit(shown);
            picker.remove_shown();
            assert_eq!(picker.messages(), OwnMessages::Plain(left));
            assert_eq!(picker.colour().picked(), Some(left));
        }
    }

    #[test]
    fn an_unfinished_code_changes_nothing() {
        let mut picker = opened(OwnMessages::Plain(LIME));
        picker.change(|shown| shown.type_code("#12".into()));
        assert_eq!((picker.accent(), picker.colour().picked()), (BLUE, None));
        picker.edit(Edited::First);
        assert_eq!(picker.colour().picked(), Some(LIME));
    }

    #[test]
    fn a_grey_gets_a_second_colour_too() {
        let mut picker = opened(OwnMessages::Plain(Rgb::new(0, 0, 0)));
        picker.add_second();
        let second = picker.colour().picked().unwrap();
        assert!(second.red != second.blue, "{second}");
    }
}
