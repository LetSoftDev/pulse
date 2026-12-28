//! A colour as the picker shows it: hue and saturation on a plane,
//! brightness on a slider.

use pulse_core::model::Rgb;

/// The plane in CSS pixels, hue to the right and saturation up. Fixed, so a
/// place in it is a colour without asking the page for its size.
pub const PLANE: (f64, f64) = (384.0, 150.0);

/// Hue, saturation and brightness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    /// In degrees, `0..360`.
    pub hue: f64,
    /// `0..=1`.
    pub saturation: f64,
    /// `0..=1`.
    pub brightness: f64,
}

impl Hsv {
    /// `colour`, with the hue of `before` if it is a grey: a grey has none,
    /// and the thumb must not jump to the edge.
    #[must_use]
    pub fn of(colour: Rgb, before: Option<Self>) -> Self {
        let parts = [colour.red, colour.green, colour.blue].map(f64::from);
        let [red, green, blue] = parts;
        let most = red.max(green).max(blue);
        let spread = most - red.min(green).min(blue);
        let hue = if spread == 0.0 {
            before.map_or(0.0, |before| before.hue)
        } else if most == red {
            60.0 * ((green - blue) / spread).rem_euclid(6.0)
        } else if most == green {
            60.0 * ((blue - red) / spread + 2.0)
        } else {
            60.0 * ((red - green) / spread + 4.0)
        };
        Self {
            hue,
            saturation: if most == 0.0 { 0.0 } else { spread / most },
            brightness: most / 255.0,
        }
    }

    /// The colour, to 8 bits a channel.
    #[must_use]
    pub fn colour(self) -> Rgb {
        let part = |shift: f64| {
            let place = (shift + self.hue / 60.0).rem_euclid(6.0);
            let less = self.saturation * place.min(4.0 - place).clamp(0.0, 1.0);
            // In 0..=255: both factors are in 0..=1.
            (255.0 * self.brightness * (1.0 - less)).round() as u8
        };
        Rgb::new(part(5.0), part(3.0), part(1.0))
    }

    /// The colour at its brightest: the bright end of the slider.
    #[must_use]
    pub fn brightest(self) -> Rgb {
        let brightness = 1.0;
        Self { brightness, ..self }.colour()
    }

    /// With the hue and saturation of a place in the plane; beside it, of the
    /// nearest place inside.
    #[must_use]
    pub fn at(self, x: f64, y: f64) -> Self {
        let (width, height) = PLANE;
        Self {
            // 360° would be 0° again, at the other end.
            hue: (x / width * 360.0).clamp(0.0, 359.0),
            saturation: (1.0 - y / height).clamp(0.0, 1.0),
            ..self
        }
    }

    /// Its place in the plane.
    #[must_use]
    pub fn place(self) -> (f64, f64) {
        let (width, height) = PLANE;
        (self.hue / 360.0 * width, (1.0 - self.saturation) * height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_survives_the_picker() {
        for red in (0..=255).step_by(15) {
            for green in (0..=255).step_by(15) {
                for blue in (0..=255).step_by(15) {
                    let colour = Rgb::new(red, green, blue);
                    assert_eq!(Hsv::of(colour, None).colour(), colour);
                }
            }
        }
    }

    #[test]
    fn a_grey_keeps_the_hue_that_was_there() {
        let green = Hsv::of(Rgb::new(0, 200, 0), None);
        let grey = Hsv::of(Rgb::new(90, 90, 90), Some(green));
        assert_eq!((grey.hue, grey.saturation), (120.0, 0.0));
        assert_eq!(Hsv::of(Rgb::new(0, 0, 0), Some(green)).hue, 120.0);
    }

    #[test]
    fn a_place_in_the_plane_is_a_colour() {
        let (width, height) = PLANE;
        let start = Hsv::of(Rgb::new(255, 0, 0), None);
        let cyan = start.at(width / 2.0, 0.0);
        assert_eq!(cyan.colour(), Rgb::new(0, 255, 255));
        assert_eq!(cyan.place(), (width / 2.0, 0.0));
        assert_eq!(start.at(10.0, height).colour(), Rgb::new(255, 255, 255));
        // Dragged out of it.
        assert_eq!(start.at(-20.0, -5.0), start.at(0.0, 0.0));
        let far = start.at(width + 50.0, height + 50.0);
        assert_eq!((far.hue, far.saturation), (359.0, 0.0));
    }

    #[test]
    fn the_bright_end_has_the_same_hue() {
        let dark = Hsv::of(Rgb::new(0, 0, 60), None);
        assert_eq!(dark.brightest(), Rgb::new(0, 0, 255));
    }
}
