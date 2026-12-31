//! Tells tracking pictures in mail from those the reader could see (ADR 0014,
//! "Tracking pictures"): remote images that are a pixel or two large, or
//! hidden. Judged by what the HTML says, with no list of tracking hosts. An
//! ordinary picture can tell the sender as much, so Pulse never says that a
//! message has no trackers.

use html5ever::{Attribute, QualName, local_name, ns};

use crate::sanitize::scheme_of;

/// The largest side, in pixels, of a picture nobody can make out.
const TINY: f32 = 2.0;

/// Finds the tracking pictures while the elements of a document are visited in
/// order.
#[derive(Debug, Default)]
pub(crate) struct Trackers {
    found: u32,
    depth: usize,
    /// The depth of the outermost hidden element around this place.
    hidden_at: Option<usize>,
}

impl Trackers {
    /// An element starts. Whether it is a tracking picture, which counts.
    pub(crate) fn starts(&mut self, name: &QualName, attrs: &[Attribute]) -> bool {
        self.depth += 1;
        let looks = Looks::of(attrs);
        if looks.is_not_displayed() && self.hidden_at.is_none() {
            self.hidden_at = Some(self.depth);
        }
        let is_tracker = is_picture(name)
            && has_remote_source(attrs)
            && (self.hidden_at.is_some() || looks.is_unseen() || looks.is_tiny());
        self.found += u32::from(is_tracker);
        is_tracker
    }

    /// The element that started last, of those still open, ends.
    pub(crate) fn ends(&mut self) {
        if self.hidden_at == Some(self.depth) {
            self.hidden_at = None;
        }
        self.depth = self.depth.saturating_sub(1);
    }

    /// How many were found.
    pub(crate) fn found(&self) -> u32 {
        self.found
    }
}

fn is_picture(name: &QualName) -> bool {
    name.ns == ns!(html) && name.local == local_name!("img")
}

fn has_remote_source(attrs: &[Attribute]) -> bool {
    let source = attrs.iter().find(|a| a.name.local == local_name!("src"));
    source
        .and_then(|source| scheme_of(&source.value))
        .is_some_and(|scheme| matches!(scheme.as_str(), "http" | "https"))
}

/// One side of an element, as far as its HTML says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Side {
    /// Follows from the picture or the other side.
    #[default]
    Unsaid,
    Tiny,
    /// Larger, or in a unit that is not known to be tiny.
    Visible,
}

impl Side {
    /// The side a `width` or `height` attribute gives. Browsers read the number
    /// it starts with as pixels, whatever follows but `%`: `1pt` is one pixel.
    fn of_attribute(value: &str) -> Self {
        let value = value.trim_start();
        let end = value.find(|c: char| !c.is_ascii_digit() && c != '.');
        let (number, rest) = value.split_at(end.unwrap_or(value.len()));
        match number.parse::<f32>() {
            Ok(side) if rest.starts_with('%') && side > 0.0 => Self::Visible,
            Ok(pixels) if pixels <= TINY => Self::Tiny,
            Ok(_) => Self::Visible,
            Err(_) => Self::Unsaid,
        }
    }

    /// The side a CSS length gives: pixels, with or without the unit.
    fn of_css(value: &str) -> Self {
        let number = value.strip_suffix("px").unwrap_or(value).trim_end();
        match number.parse::<f32>() {
            // Not a length: browsers ignore it.
            Ok(pixels) if pixels < 0.0 => Self::Unsaid,
            Ok(pixels) if pixels <= TINY => Self::Tiny,
            _ if is_zero(value) => Self::Tiny,
            _ if matches!(value, "" | "auto" | "none") => Self::Unsaid,
            _ => Self::Visible,
        }
    }

    /// This side when it may be no larger than `most` and no smaller than
    /// `least`, which wins.
    fn between(self, least: Self, most: Self) -> Self {
        match (least, most) {
            (Self::Visible, _) => Self::Visible,
            (_, Self::Tiny) => Self::Tiny,
            _ => self,
        }
    }
}

/// Whether `value` is nought in any unit: `0`, `0em`, `0%`.
fn is_zero(value: &str) -> bool {
    let number = value.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    number.trim_end().parse::<f32>() == Ok(0.0)
}

/// What the attributes of an element say about how it looks.
#[derive(Debug, Default)]
struct Looks {
    /// Neither it nor what is in it is shown.
    not_displayed: bool,
    /// It takes its place, but cannot be seen.
    invisible: bool,
    transparent: bool,
    width: Side,
    height: Side,
}

impl Looks {
    fn of(attrs: &[Attribute]) -> Self {
        let mut looks = Self::default();
        let mut style = None;
        for attr in attrs {
            match attr.name.local {
                local_name!("hidden") => looks.not_displayed = true,
                local_name!("width") => looks.width = Side::of_attribute(&attr.value),
                local_name!("height") => looks.height = Side::of_attribute(&attr.value),
                local_name!("style") => style = Some(&attr.value),
                _ => {}
            }
        }
        if let Some(style) = style {
            looks.apply(style);
        }
        looks
    }

    /// The inline `style`, which goes before the attributes. Read simply: CSS
    /// written to mislead (escapes, comments) makes an ordinary picture of a
    /// tracking one, which stays blocked until the user loads it.
    fn apply(&mut self, style: &str) {
        let (mut most_wide, mut most_high) = (Side::Unsaid, Side::Unsaid);
        let (mut least_wide, mut least_high) = (Side::Unsaid, Side::Unsaid);
        for declaration in style.to_ascii_lowercase().split(';') {
            let Some((property, value)) = declaration.split_once(':') else {
                continue;
            };
            let value = value.trim();
            let important = value.strip_suffix("important").map(str::trim_end);
            let important = important.and_then(|value| value.strip_suffix('!'));
            let value = important.unwrap_or(value).trim_end();
            // Of two declarations of one property the last one counts.
            match property.trim() {
                "width" => self.width = Side::of_css(value),
                "height" => self.height = Side::of_css(value),
                "max-width" => most_wide = Side::of_css(value),
                "max-height" => most_high = Side::of_css(value),
                "min-width" => least_wide = Side::of_css(value),
                "min-height" => least_high = Side::of_css(value),
                "display" => self.not_displayed = value == "none",
                "visibility" => self.invisible = matches!(value, "hidden" | "collapse"),
                "opacity" => self.transparent = is_zero(value),
                _ => {}
            }
        }
        self.width = self.width.between(least_wide, most_wide);
        self.height = self.height.between(least_high, most_high);
    }

    /// Whether nothing in it is shown either.
    fn is_not_displayed(&self) -> bool {
        self.not_displayed
    }

    /// Whether the element itself cannot be seen. Not asked of what is around a
    /// picture: the cleaned mail shows what was invisible or transparent
    /// (`STYLE_PROPERTIES` has neither property), so mail that fades in keeps
    /// its pictures.
    fn is_unseen(&self) -> bool {
        self.invisible || self.transparent
    }

    /// Whether a picture that looks like this cannot be made out. One side is
    /// enough unless the other is said to be larger: a line between two
    /// paragraphs is a pixel high too.
    fn is_tiny(&self) -> bool {
        let sides = [self.width, self.height];
        sides.contains(&Side::Tiny) && !sides.contains(&Side::Visible)
    }
}

#[cfg(test)]
mod tests {
    use crate::html_budget::bounded_html;

    /// How many tracking pictures `html` has, and what is written of it.
    fn found(html: &str) -> (u32, String) {
        let written = bounded_html(html).unwrap();
        (written.trackers, written.html)
    }

    fn is_tracker(attributes: &str) -> bool {
        let html = format!("<img src=\"https://t.example/o.gif\" {attributes}>");
        let (count, written) = found(&html);
        assert_eq!(count == 0, written.contains("t.example"), "{attributes}");
        count == 1
    }

    #[test]
    fn pictures_of_a_pixel_or_two_are_trackers() {
        for attributes in [
            "width=1 height=1",
            "width=\"1px\" height=\" 1 \"",
            "width=0 height=0",
            "width=2 height=2",
            "width=1",
            "height=1 style=\"width:auto\"",
            "style=\"width:1px;height:1px\"",
            "style=\"WIDTH: 1PX !important; Height: 0\"",
            "width=600 height=200 style=\"width:1px;height:1px\"",
            "width=1pt height=1pt",
            "width=0% height=0",
            "style=\"width:600px;width:1px;height:1px\"",
            "width=600 height=200 style=\"max-width:0;max-height:0em\"",
        ] {
            assert!(is_tracker(attributes), "{attributes}");
        }
    }

    #[test]
    fn pictures_that_can_be_seen_are_not() {
        for attributes in [
            "",
            "alt=\"1\"",
            "width=600 height=1",
            "width=1 height=40",
            "width=3 height=3",
            "width=\"100%\" height=1",
            "width=\"auto\"",
            "width=1 height=1 style=\"width:600px;height:80px\"",
            "style=\"max-width:100%;height:auto\"",
            "style=\"display:block;opacity:0.5\"",
            "hidden style=\"display:block\"",
            "style=\"display:none;display:block\"",
            "style=\"width:1px;min-width:100%\"",
            "width=-1 height=-1",
            "style=\"width:-1px\"",
        ] {
            assert!(!is_tracker(attributes), "{attributes}");
        }
    }

    #[test]
    fn hidden_pictures_are_trackers_whatever_their_size() {
        for attributes in [
            "hidden width=600",
            "width=600 height=80 style=\"display:none\"",
            "style=\"visibility: hidden\"",
            "style=\"display:none ! important\"",
            "style=\"opacity:0\"",
        ] {
            assert!(is_tracker(attributes), "{attributes}");
        }
    }

    #[test]
    fn a_hidden_element_hides_what_is_in_it_and_nothing_after_it() {
        let picture = |name: &str| format!("<img src=\"https://t.example/{name}\">");
        let html = format!(
            "<div style=\"display:none\"><p hidden>x</p>{}<b>{}</b></div>{}",
            picture("in"),
            picture("deep"),
            picture("after")
        );
        let (count, written) = found(&html);
        assert_eq!(count, 2);
        assert!(written.contains("/after") && !written.contains("/in"));
        assert!(!written.contains("/deep"), "{written}");
    }

    /// The text in it is shown too: the cleaned mail has no `opacity`.
    #[test]
    fn a_picture_in_mail_that_fades_in_is_kept() {
        for style in ["opacity:0", "visibility:hidden"] {
            let html = format!("<div style=\"{style}\"><img src=\"https://t.example/o\"></div>");
            assert_eq!(found(&html).0, 0, "{style}");
        }
    }

    /// The message's own pictures tell nobody anything.
    #[test]
    fn only_remote_pictures_are_trackers() {
        for source in ["cid:a@pulse.example", "data:image/gif;base64,AAAA", "o.gif"] {
            let html = format!("<img src=\"{source}\" width=1 height=1>");
            let (count, written) = found(&html);
            assert_eq!((count, written.contains(source)), (0, true), "{source}");
        }
        assert_eq!(found("<img width=1 height=1>").0, 0);
        assert_eq!(found("<img src=\" HT\tTPS://t.example/o\" width=1>").0, 1);
    }
}
