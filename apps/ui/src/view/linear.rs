//! Lighter and darker shades of a colour, by how bright they look.

use pulse_core::model::Rgb;

/// The luminance with `contrast` to `luminance`, on its dark side.
#[must_use]
pub fn below(luminance: f64, contrast: f64) -> f64 {
    (luminance + 0.05) / contrast - 0.05
}

/// The luminance with `contrast` to `luminance`, on its light side.
#[must_use]
pub fn above(luminance: f64, contrast: f64) -> f64 {
    (luminance + 0.05) * contrast - 0.05
}

/// A colour as amounts of light, where luminance is a plain sum.
#[derive(Clone, Copy)]
pub struct Linear([f64; 3]);

impl Linear {
    /// WCAG relative luminance: 0 is black, 1 is white.
    #[must_use]
    pub fn luminance(self) -> f64 {
        let [red, green, blue] = self.0;
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    /// Mixed with black until it is no brighter than `luminance`.
    #[must_use]
    pub fn at_most(self, luminance: f64) -> Self {
        let now = self.luminance();
        if now <= luminance {
            return self;
        }
        Self(self.0.map(|part| part * luminance / now))
    }

    /// Mixed with white until it is no darker than `luminance`.
    #[must_use]
    pub fn at_least(self, luminance: f64) -> Self {
        let now = self.luminance();
        if now >= luminance {
            return self;
        }
        let white = (luminance - now) / (1.0 - now);
        Self(self.0.map(|part| part + white * (1.0 - part)))
    }
}

impl From<Rgb> for Linear {
    fn from(colour: Rgb) -> Self {
        Self([colour.red, colour.green, colour.blue].map(|part| {
            let part = f64::from(part) / 255.0;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        }))
    }
}

impl From<Linear> for Rgb {
    fn from(linear: Linear) -> Self {
        let [red, green, blue] = linear.0.map(|part| {
            let part = if part <= 0.003_130_8 {
                part * 12.92
            } else {
                1.055 * part.powf(1.0 / 2.4) - 0.055
            };
            // In 0..=255: `part` is in 0..=1.
            (part * 255.0).round() as u8
        });
        Self { red, green, blue }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shade_is_as_bright_as_asked() {
        let blue = Linear::from(Rgb::new(0x24, 0x81, 0xCC));
        assert!((blue.at_most(0.1).luminance() - 0.1).abs() < 1e-9);
        assert!((blue.at_least(0.6).luminance() - 0.6).abs() < 1e-9);
        assert_eq!(Rgb::from(blue.at_most(0.9)), Rgb::from(blue));
        assert_eq!(Rgb::from(blue.at_least(0.1)), Rgb::from(blue));
    }

    #[test]
    fn contrast_goes_both_ways() {
        assert!((above(0.0, 21.0) - 1.0).abs() < 1e-9);
        assert!(below(1.0, 21.0).abs() < 1e-9);
    }
}
