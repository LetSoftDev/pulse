//! The `Autocrypt` header (Autocrypt Level 1): the sender's public key,
//! brought along by their mail.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use mail_parser::Message;
use pulse_core::EmailAddress;

/// The key the message brings, as bytes; not looked into. `None` unless
/// exactly one header is valid and it is for the one address in `From`: what
/// may be read in two ways is not read at all.
pub(crate) fn autocrypt_key(message: &Message<'_>) -> Option<Vec<u8>> {
    // A returned report quotes the header of somebody else's mail.
    if message.is_content_type("multipart", "report") {
        return None;
    }
    let from = message.from()?;
    let mut senders = from.mailboxes();
    let sender = EmailAddress::parse(senders.next()?.address()?).ok()?;
    if senders.next().is_some() {
        return None;
    }
    let mut keys = message
        .headers()
        .all("Autocrypt")
        .filter_map(|header| key_for(&sender, header.raw_value()));
    let key = keys.next();
    key.filter(|_| keys.next().is_none())
}

/// The key of the header `value` if it is valid and for `sender`.
fn key_for(sender: &EmailAddress, value: &[u8]) -> Option<Vec<u8>> {
    let value: String = std::str::from_utf8(value)
        .ok()?
        .split_ascii_whitespace()
        .collect();
    let (mut address, mut key) = (None, None);
    for attribute in value.split(';').filter(|attribute| !attribute.is_empty()) {
        let (name, value) = attribute.split_once('=')?;
        match name {
            "addr" => address = EmailAddress::parse(value).ok(),
            "keydata" => key = STANDARD.decode(value).ok(),
            // Only says whether its owner would like encrypted mail.
            "prefer-encrypt" => {}
            _ if name.starts_with('_') => {}
            // Something that must be understood, and is not.
            _ => return None,
        }
    }
    (address.as_ref() == Some(sender)).then_some(key).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANNA: &str = "From: Anna <anna@pulse.example>";
    const GOOD: &str = "Autocrypt: addr=Anna@pulse.example; prefer-encrypt=mutual;\r\n \
                        keydata=S0\r\n VZ";

    fn key(lines: &[&str]) -> Option<Vec<u8>> {
        let raw = format!("{}\r\n\r\nHi\r\n", lines.join("\r\n"));
        autocrypt_key(&crate::parser::parse(raw.as_bytes()).unwrap())
    }

    #[test]
    fn the_key_of_the_sender_is_read() {
        assert_eq!(key(&[ANNA, GOOD]).as_deref(), Some(&b"KEY"[..]));
        let unknown = "Autocrypt: _new=1; addr=anna@pulse.example; keydata=S0VZ";
        assert_eq!(key(&[ANNA, unknown]).as_deref(), Some(&b"KEY"[..]));
        assert_eq!(key(&[ANNA]), None);
    }

    /// Whoever wrote it, a key for somebody else must not be taken.
    #[test]
    fn a_key_for_another_address_is_not_read() {
        assert_eq!(key(&["From: ben@pulse.example", GOOD]), None);
        let two = "From: anna@pulse.example, ben@pulse.example";
        assert_eq!(key(&[two, GOOD]), None);
    }

    #[test]
    fn what_is_not_valid_is_not_read() {
        for header in [
            "Autocrypt: addr=anna@pulse.example",
            "Autocrypt: keydata=S0VZ",
            "Autocrypt: addr=anna@pulse.example; keydata=!!",
            "Autocrypt: addr=anna@pulse.example; type=1; keydata=S0VZ",
            "Autocrypt: nonsense",
        ] {
            assert_eq!(key(&[ANNA, header]), None, "{header}");
            // An invalid one does not spoil the valid one beside it.
            assert!(key(&[ANNA, header, GOOD]).is_some(), "{header}");
        }
    }

    #[test]
    fn two_keys_are_as_good_as_none() {
        let other = "Autocrypt: addr=anna@pulse.example; keydata=T1RIRVI=";
        assert_eq!(key(&[ANNA, GOOD, other]), None);
    }

    #[test]
    fn a_report_brings_no_key() {
        let report = "Content-Type: multipart/report; boundary=b";
        assert_eq!(key(&[ANNA, GOOD, report]), None);
    }
}
