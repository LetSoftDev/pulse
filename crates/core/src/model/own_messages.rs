//! The colours of the user's own messages.

use std::fmt;

use super::Rgb;

/// What fills the user's own messages while the accent is their own
/// ([`Accent::Own`](super::Accent::Own)). Its text form is `accent`,
/// `#RRGGBB` or `#RRGGBB #RRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnMessages {
    /// The accent, like everything else.
    Accent,
    /// Another colour.
    Plain(Rgb),
    /// From one colour to another.
    Gradient(Rgb, Rgb),
}

impl OwnMessages {
    /// Parses the text form.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value == "accent" {
            return Some(Self::Accent);
        }
        match value.split_once(' ') {
            None => Rgb::parse(value).map(Self::Plain),
            Some((from, to)) => Some(Self::Gradient(Rgb::parse(from)?, Rgb::parse(to)?)),
        }
    }
}

impl fmt::Display for OwnMessages {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Accent => f.write_str("accent"),
            Self::Plain(colour) => colour.fmt(f),
            Self::Gradient(from, to) => write!(f, "{from} {to}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_forms_roundtrip() {
        let (cyan, purple) = (Rgb::new(0x3D, 0xF8, 0xF1), Rgb::new(0xC0, 0x60, 0xF0));
        for (colours, text) in [
            (OwnMessages::Accent, "accent"),
            (OwnMessages::Plain(cyan), "#3DF8F1"),
            (OwnMessages::Gradient(cyan, purple), "#3DF8F1 #C060F0"),
        ] {
            assert_eq!(colours.to_string(), text);
            assert_eq!(OwnMessages::parse(text), Some(colours));
        }
        for text in ["", "blue", "#3DF8F1 ", "#3DF8F1 #C060F0 #C060F0"] {
            assert_eq!(OwnMessages::parse(text), None, "{text}");
        }
    }
}
