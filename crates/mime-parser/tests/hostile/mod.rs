//! Messages built to nest as deeply as their size allows, for
//! `tests/limits.rs`. Each is the smallest unit of nesting repeated until
//! the message reaches the requested size.

pub mod html;

/// Constructions without transfer encoding.
pub const PLAIN: [&str; 5] = ["multipart", "rfc822", "quote", "backslash", "digest"];

/// Constructions hidden in base64 or quoted-printable attached messages,
/// including three that slipped past a pre-scan written for 0.11 (ADR
/// 0006; the fourth is `quote` above): a transfer encoding written as an
/// RFC 2047 word, a `base64` in another header, and `= =` later in the
/// message.
pub const ENCODED: [&str; 7] = [
    "base64",
    "base64x3",
    "qp",
    "qpx3",
    "cte2047",
    "qp_desc_base64",
    "qp_eq_space_eq",
];

/// Constructions that are wide rather than deep: as many header fields,
/// addresses, parameters or parts as fit.
pub const WIDE: [&str; 4] = ["headers", "addresses", "parameters", "parts"];

/// The construction `name`, about `bytes` long.
pub fn construction(name: &str, bytes: usize) -> Vec<u8> {
    match name {
        "multipart" => levels(
            |n| format!("Content-Type:multipart/mixed;boundary={n}\n\n--{n}\n"),
            |n| format!("--{n}--\n"),
            bytes,
        ),
        "rfc822" => attached_messages("message/rfc822", bytes),
        // Spellings of the media type that 0.11 accepted.
        "quote" => attached_messages("message\"/rfc822", bytes),
        "backslash" => attached_messages("message\\/rfc822", bytes),
        // A digest's parts are messages without a Content-Type.
        "digest" => levels(
            |n| format!("Content-Type:multipart/digest;boundary={n}\n\n--{n}\n\n"),
            |n| format!("--{n}--\n"),
            bytes,
        ),
        "base64" => encoded(1, Transfer::Base64, B64, bytes),
        "base64x3" => encoded(3, Transfer::Base64, B64, bytes),
        "qp" => encoded(1, Transfer::QuotedPrintable, QP, bytes),
        "qpx3" => encoded(3, Transfer::QuotedPrintable, QP, bytes),
        "cte2047" => encoded(
            1,
            Transfer::Base64,
            "Content-Transfer-Encoding:=?us-ascii?B?YmFzZTY0?=",
            bytes,
        ),
        "qp_desc_base64" => encoded(
            1,
            Transfer::QuotedPrintable,
            "Content-Description:base64\nContent-Transfer-Encoding:quoted-printable",
            bytes,
        ),
        "qp_eq_space_eq" => {
            let mut raw = format!(
                "From:a@pulse.example\nContent-Type:multipart/mixed;boundary=x\n\n\
                 --x\nContent-Type:message/rfc822\n{QP}\n\n"
            )
            .into_bytes();
            let inner = attached_messages("message/rfc822", bytes.saturating_sub(200));
            raw.extend_from_slice(quoted_printable(&inner).as_bytes());
            raw.extend_from_slice(b"\n--x\nContent-Type:text/plain\n\na = = b\n--x--\n");
            raw
        }
        "headers" => repeated("From:a@pulse.example\n", "X-A:b\n", "\nbody\n", bytes),
        "addresses" => repeated(
            "From:a@pulse.example\nTo:",
            "b@pulse.example,",
            "\n\nbody\n",
            bytes,
        ),
        "parameters" => repeated(
            "From:a@pulse.example\nContent-Type:text/plain",
            ";a*1*=b",
            "\n\nbody\n",
            bytes,
        ),
        "parts" => repeated(
            "From:a@pulse.example\nContent-Type:multipart/mixed;boundary=x\n\n",
            "--x\n\nb\n",
            "--x--\n",
            bytes,
        ),
        _ => panic!("unknown construction {name}"),
    }
}

const B64: &str = "Content-Transfer-Encoding:base64";
const QP: &str = "Content-Transfer-Encoding:quoted-printable";

#[derive(Clone, Copy)]
enum Transfer {
    Base64,
    QuotedPrintable,
}

impl Transfer {
    fn encode(self, bytes: &[u8]) -> String {
        match self {
            Self::Base64 => base64(bytes),
            Self::QuotedPrintable => quoted_printable(bytes),
        }
    }

    /// How much longer the encoded text is.
    fn growth(self) -> f64 {
        match self {
            Self::Base64 => 4.0 / 3.0 * 77.0 / 76.0,
            Self::QuotedPrintable => 1.02,
        }
    }
}

/// A sender line, then `unit(level)` until `bytes`, a body, and
/// `tail(level)` for every level in reverse.
fn levels(unit: impl Fn(usize) -> String, tail: impl Fn(usize) -> String, bytes: usize) -> Vec<u8> {
    let mut raw = String::from("From:a@pulse.example\n");
    let mut depth = 0;
    while raw.len() < bytes {
        raw.push_str(&unit(depth));
        depth += 1;
    }
    raw.push_str("\n\ndeep\n");
    for level in (0..depth).rev() {
        raw.push_str(&tail(level));
    }
    raw.into_bytes()
}

/// `head`, then `unit` until `bytes`, then `end`.
fn repeated(head: &str, unit: &str, end: &str, bytes: usize) -> Vec<u8> {
    let mut raw = String::from(head);
    while raw.len() + end.len() < bytes {
        raw.push_str(unit);
    }
    raw.push_str(end);
    raw.into_bytes()
}

/// Messages of type `content_type`, each the body of the one above.
fn attached_messages(content_type: &str, bytes: usize) -> Vec<u8> {
    levels(
        |_| format!("Content-Type:{content_type}\n\n"),
        |_| String::new(),
        bytes,
    )
}

/// `wraps` encoded attached messages around unencoded nesting, the whole
/// about `bytes` long.
fn encoded(wraps: i32, transfer: Transfer, header: &str, bytes: usize) -> Vec<u8> {
    // Truncation is fine: only the order of magnitude matters.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let inner_bytes = (bytes as f64 / transfer.growth().powi(wraps)) as usize;
    let mut raw = attached_messages("message/rfc822", inner_bytes);
    for _ in 0..wraps {
        let mut outer =
            format!("From:a@pulse.example\nContent-Type:message/rfc822\n{header}\n\n").into_bytes();
        outer.extend_from_slice(transfer.encode(&raw).as_bytes());
        outer.push(b'\n');
        raw = outer;
    }
    raw
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for (index, chunk) in bytes.chunks(3).enumerate() {
        let padded = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let group = u32::from_be_bytes([0, padded[0], padded[1], padded[2]]);
        for position in 0..4 {
            if position <= chunk.len() {
                out.push(char::from(
                    ALPHABET[(group >> (18 - 6 * position)) as usize & 63],
                ));
            } else {
                out.push('=');
            }
        }
        if index % 19 == 18 {
            out.push('\n');
        }
    }
    out
}

/// Quoted-printable that leaves printable ASCII as it is, like real
/// encoders, so the nesting stays almost as dense as unencoded.
fn quoted_printable(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut line = 0;
    for &byte in bytes {
        if byte == b'\n' {
            out.push('\n');
            line = 0;
            continue;
        }
        let piece = if (b' '..=b'~').contains(&byte) && byte != b'=' {
            char::from(byte).to_string()
        } else {
            format!("={byte:02X}")
        };
        if line + piece.len() > 75 {
            out.push_str("=\n");
            line = 0;
        }
        line += piece.len();
        out.push_str(&piece);
    }
    out
}
