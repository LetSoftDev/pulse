//! The packets a message is made of, looked at before `pgp` parses them.
//!
//! `pgp` reads all signature packets into memory before it returns, and each
//! costs it many times its size: a message of a few kilobytes, packed well,
//! would take all the memory there is. So Pulse unpacks a message one layer
//! at a time, and counts what is in a layer before giving it to `pgp`.

use std::io::{BufRead, Read};

use pgp::armor::Dearmor;
use pgp::composed::PacketBodyReader;
use pgp::packet::PacketHeader;
use pgp::types::Tag;
use zeroize::Zeroizing;

use crate::{MAX_MESSAGE_BYTES, OpenPgpError};

/// A layer of a message, wiped when dropped.
pub(crate) type Bytes = Zeroizing<Vec<u8>>;

/// The most packets around an encrypted message, one for each reader. Pulse
/// may have to try its key on every one.
pub(crate) const MOST_READERS: usize = 1000;

/// The most packets inside: a text, and up to two for each signature. The
/// whole text is hashed again for each of them.
pub(crate) const MOST_PARTS: usize = 17;

/// The largest packet that is not text: a signature that names a thousand
/// readers fits. `pgp` makes far more of a signature than its size.
const LARGEST_PART: usize = 64 * 1024;

/// The bytes of a message that may be in its text form.
pub(crate) fn to_binary(message: &[u8]) -> Result<Bytes, OpenPgpError> {
    // The first bit of a packet is always set, that of a letter never.
    if message.first().is_some_and(|first| first & 0x80 != 0) {
        return Ok(Zeroizing::new(message.to_vec()));
    }
    read(&mut Dearmor::new(message), message.len())
}

/// Reads `source` to its end, up to the size limit. `expected` is a guess of
/// the size: a buffer that does not have to grow leaves no copies behind.
pub(crate) fn read<R: Read>(source: &mut R, expected: usize) -> Result<Bytes, OpenPgpError> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(expected.min(MAX_MESSAGE_BYTES) + 1));
    let limit = u64::try_from(MAX_MESSAGE_BYTES).map_err(|_| OpenPgpError::Failed)?;
    source
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| OpenPgpError::Damaged)?;
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(OpenPgpError::TooLarge);
    }
    Ok(bytes)
}

/// What packets `layer` consists of, without those that mean nothing.
/// `TooLarge` as soon as there are more than `most`, or one is too large.
pub(crate) fn kinds(mut layer: &[u8], most: usize) -> Result<Vec<Tag>, OpenPgpError> {
    let mut kinds = Vec::new();
    let mut count = 0;
    while !layer.fill_buf().is_ok_and(<[u8]>::is_empty) {
        count += 1;
        if count > most {
            return Err(OpenPgpError::TooLarge);
        }
        let header =
            PacketHeader::try_from_reader(&mut layer).map_err(|_| OpenPgpError::Damaged)?;
        let before = layer.len();
        layer = PacketBodyReader::new(header, layer)
            .and_then(PacketBodyReader::skip)
            .map_err(|_| OpenPgpError::Damaged)?;
        let holds_text = matches!(
            header.tag(),
            Tag::LiteralData | Tag::CompressedData | Tag::SymEncryptedProtectedData
        );
        if !holds_text && before - layer.len() > LARGEST_PART {
            return Err(OpenPgpError::TooLarge);
        }
        // The standard says to skip these.
        if !matches!(
            header.tag(),
            Tag::Marker | Tag::Padding | Tag::UnassignedNonCritical(_) | Tag::Experimental(_)
        ) {
            kinds.push(header.tag());
        }
    }
    Ok(kinds)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// An empty packet of padding, and one that claims to be a text.
    const PADDING: [u8; 2] = [0xc0 | 21, 0];
    const TEXT: [u8; 2] = [0xc0 | 11, 0];

    #[test]
    fn packets_are_listed_without_the_padding() {
        let layer = [TEXT, PADDING, TEXT].concat();
        assert_eq!(
            kinds(&layer, 3).unwrap(),
            [Tag::LiteralData, Tag::LiteralData]
        );
        assert_eq!(kinds(&[], 3).unwrap(), []);
    }

    #[test]
    fn counting_stops_at_the_limit() {
        // Past the limit comes something unreadable: it is not looked at.
        let mut layer = PADDING.repeat(4);
        layer.push(0);
        assert_eq!(kinds(&layer, 3), Err(OpenPgpError::TooLarge));
        assert_eq!(kinds(&layer, 4), Err(OpenPgpError::TooLarge));
        assert_eq!(kinds(&layer, 5), Err(OpenPgpError::Damaged));
    }

    #[test]
    fn only_a_text_may_be_large() {
        let packet = |tag: u8, size: usize| {
            let length = u32::try_from(size).unwrap().to_be_bytes();
            [&[0xc0 | tag, 0xff], &length[..], &vec![0; size]].concat()
        };
        let (signature, text) = (2, 11);
        assert!(kinds(&packet(signature, LARGEST_PART), 1).is_ok());
        assert_eq!(
            kinds(&packet(signature, LARGEST_PART + 1), 1),
            Err(OpenPgpError::TooLarge)
        );
        assert!(kinds(&packet(text, LARGEST_PART + 1), 1).is_ok());
    }

    #[test]
    fn a_packet_that_is_cut_off_is_damaged() {
        assert_eq!(kinds(&[0xc0 | 11, 5, 1], 3), Err(OpenPgpError::Damaged));
    }
}
