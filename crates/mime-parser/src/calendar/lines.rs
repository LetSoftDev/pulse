//! The text of a calendar file as components and their properties
//! (RFC 5545 §3.1): what every calendar file is made of, whatever it says.

/// Components inside components: a real file has three levels.
const MAX_DEPTH: usize = 8;

/// `BEGIN:<name>` to `END:<name>`.
pub(super) struct Component {
    /// In capitals, as `VEVENT`.
    pub(super) name: String,
    pub(super) properties: Vec<Property>,
    pub(super) children: Vec<Component>,
}

/// `<name>;<parameter>=<value>:<value>`.
pub(super) struct Property {
    /// In capitals, as `DTSTART`.
    pub(super) name: String,
    /// Names in capitals, values without their quotes.
    pub(super) parameters: Vec<(String, String)>,
    /// As it stands in the file.
    pub(super) value: String,
}

impl Component {
    fn new(name: &str) -> Self {
        Self {
            name: name.trim().to_ascii_uppercase(),
            properties: Vec::new(),
            children: Vec::new(),
        }
    }

    /// The first property called `name`.
    pub(super) fn property(&self, name: &str) -> Option<&Property> {
        self.properties
            .iter()
            .find(|property| property.name == name)
    }

    /// Its value, trimmed.
    pub(super) fn value(&self, name: &str) -> Option<&str> {
        self.property(name).map(|property| property.value.trim())
    }

    /// The components called `name` right inside.
    pub(super) fn children_named(&self, name: &str) -> impl Iterator<Item = &Self> {
        self.children.iter().filter(move |child| child.name == name)
    }
}

impl Property {
    /// `None` for a line that is no property.
    fn read(line: &str) -> Option<Self> {
        let (head, value) = split_outside_quotes(line, ':')?;
        let mut rest = head;
        let mut parts = Vec::new();
        while let Some((part, after)) = split_outside_quotes(rest, ';') {
            parts.push(part);
            rest = after;
        }
        parts.push(rest);
        let mut parts = parts.into_iter();
        let name = parts.next()?.trim().to_ascii_uppercase();
        let parameters = parts.filter_map(|part| {
            let (name, value) = part.split_once('=')?;
            let value = value.replace('"', "");
            Some((name.trim().to_ascii_uppercase(), value))
        });
        Some(Self {
            name,
            parameters: parameters.collect(),
            value: value.to_owned(),
        })
    }

    pub(super) fn parameter(&self, name: &str) -> Option<&str> {
        let found = self.parameters.iter().find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// The first calendar in `content`; `None` if there is none, it is not in
/// UTF-8 (which it has to be, whatever the message says), or it does not end
/// where it should (a file cut short may lack what matters).
pub(super) fn calendar(content: &[u8]) -> Option<Component> {
    let mut open: Vec<Component> = Vec::new();
    for line in unfolded(content)? {
        let Some(property) = Property::read(&line) else {
            continue;
        };
        match property.name.as_str() {
            "BEGIN" => {
                let component = Component::new(&property.value);
                if open.is_empty() && component.name != "VCALENDAR" || open.len() == MAX_DEPTH {
                    return None;
                }
                open.push(component);
            }
            "END" => {
                let done = open.pop()?;
                if !property.value.trim().eq_ignore_ascii_case(&done.name) {
                    return None;
                }
                match open.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => return Some(done),
                }
            }
            _ => open.last_mut()?.properties.push(property),
        }
    }
    None
}

/// The lines of `content`. A line that begins with a space goes on with the
/// one before it, which may have been broken inside a letter: so bytes are
/// joined first, and read as text after.
fn unfolded(content: &[u8]) -> Option<Vec<String>> {
    let content = content.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(content);
    let mut lines: Vec<Vec<u8>> = Vec::new();
    for line in content.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        match (line, lines.last_mut()) {
            ([b' ' | b'\t', rest @ ..], Some(last)) => last.extend_from_slice(rest),
            _ => lines.push(line.to_vec()),
        }
    }
    let text = |line| String::from_utf8(line).ok();
    lines.into_iter().map(text).collect()
}

/// `text` before and after the first `mark` that is not inside quotes.
fn split_outside_quotes(text: &str, mark: char) -> Option<(&str, &str)> {
    let mut quoted = false;
    let at = text.char_indices().find_map(|(at, c)| {
        quoted ^= c == '"';
        (c == mark && !quoted).then_some(at)
    })?;
    Some((&text[..at], &text[at + mark.len_utf8()..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_becomes_components_and_properties() {
        let calendar = calendar(
            b"\xEF\xBB\xBFbegin:vcalendar\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n\
              organizer;cn=\"Novak; Anna: home\";ROLE=CHAIR:mailto:anna@pulse.example\r\n\
              SUMMARY:One\r\n  two\r\n\tthree\r\nno property\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        )
        .unwrap();
        assert_eq!(calendar.value("VERSION"), Some("2.0"));
        let event = calendar.children_named("VEVENT").next().unwrap();
        let organizer = event.property("ORGANIZER").unwrap();
        assert_eq!(organizer.parameter("CN"), Some("Novak; Anna: home"));
        assert_eq!(organizer.parameter("ROLE"), Some("CHAIR"));
        assert_eq!(organizer.value, "mailto:anna@pulse.example");
        assert_eq!(event.value("SUMMARY"), Some("One twothree"));
        assert_eq!(event.properties.len(), 2);
    }

    #[test]
    fn a_letter_broken_between_lines_is_whole_again() {
        let letter = "я".as_bytes();
        let content = [
            b"BEGIN:VCALENDAR\nSUMMARY:".as_slice(),
            &letter[..1],
            b"\n ",
            &letter[1..],
            b"\nEND:VCALENDAR",
        ];
        let calendar = calendar(&content.concat()).unwrap();
        assert_eq!(calendar.value("SUMMARY"), Some("я"));
    }

    #[test]
    fn what_is_no_whole_calendar_is_refused() {
        for content in [
            "",
            "Hello",
            "SUMMARY:x\nBEGIN:VCALENDAR\nEND:VCALENDAR",
            "BEGIN:VCALENDAR",
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nEND:VCALENDAR",
            "BEGIN:VCARD\nEND:VCARD",
            "END:VCALENDAR",
        ] {
            assert!(calendar(content.as_bytes()).is_none(), "{content}");
        }
        // Windows-1251.
        let other = b"BEGIN:VCALENDAR\nSUMMARY:\xCF\xEB\xE0\xED\nEND:VCALENDAR";
        assert!(calendar(other).is_none());
        let deep = "BEGIN:VCALENDAR\n".repeat(MAX_DEPTH + 1) + &"END:VCALENDAR\n".repeat(99);
        assert!(calendar(deep.as_bytes()).is_none());
    }
}
