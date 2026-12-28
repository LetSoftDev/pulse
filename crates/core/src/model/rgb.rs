//! A colour the user picked.

use std::fmt;

/// A colour, 8 bits per channel (sRGB). Its text form is `#RRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    /// Red.
    pub red: u8,
    /// Green.
    pub green: u8,
    /// Blue.
    pub blue: u8,
}

impl Rgb {
    /// The colour with these channels.
    #[must_use]
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    /// Parses `#RRGGBB`, in upper or lower case.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let digits = value.strip_prefix('#')?;
        // Checked first: `from_str_radix` would take a sign.
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
        Some(Self { red, green, blue })
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.red, self.green, self.blue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_read_as_it_was_written() {
        let blue = Rgb::new(0x24, 0x81, 0xCC);
        assert_eq!(blue.to_string(), "#2481CC");
        assert_eq!(Rgb::parse("#2481CC"), Some(blue));
        assert_eq!(Rgb::parse("#2481cc"), Some(blue));
        assert_eq!(Rgb::new(0, 0, 10).to_string(), "#00000A");
    }

    #[test]
    fn anything_else_is_no_colour() {
        for value in ["", "#", "2481CC", "#2481C", "#2481CC0", "#+481CC", "#24é1C"] {
            assert_eq!(Rgb::parse(value), None, "{value}");
        }
    }
}
