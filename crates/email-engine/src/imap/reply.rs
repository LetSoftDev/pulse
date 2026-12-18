//! The status of the last tagged response, read from the server's bytes.
//!
//! async-imap 0.12 ends the response stream of `FETCH`, `STORE` and `LIST`
//! at their tagged completion without looking at it: a `NO` or `BAD` reads
//! exactly like an `OK` with no data. Sync would take "the server refused"
//! for "there is nothing there" and move past mail it never got. So
//! [`ReplyScan`] watches the start of every line the nesting guard sees
//! (`depth.rs`), and the commands above check [`TaggedReply`] when their
//! stream ends.

/// How a tagged response ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplyStatus {
    /// `OK`.
    Ok,
    /// `NO`: the server refused.
    No,
    /// `BAD`: the server did not understand the command.
    Bad,
}

/// The longest response code kept (`[UNAVAILABLE]` is 11).
const MAX_CODE: usize = 24;

/// A tagged completion: its status and its response code, if any. The
/// server's free text is never kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TaggedReply {
    pub(crate) status: ReplyStatus,
    /// The code in brackets, upper case (`UNAVAILABLE`, `ALERT`, …), or
    /// empty.
    pub(crate) code: String,
}

/// The start of the current line, enough to read a tagged completion.
const MAX_LINE: usize = 64;

/// Collects the start of each line outside literals and keeps the last
/// tagged completion.
#[derive(Debug, Default)]
pub(crate) struct ReplyScan {
    line: Vec<u8>,
    last: Option<TaggedReply>,
}

impl ReplyScan {
    /// One byte of a line, outside literals; CR and LF are not passed.
    pub(crate) fn byte(&mut self, byte: u8) {
        if self.line.len() < MAX_LINE {
            self.line.push(byte);
        }
    }

    /// The line ended (CRLF outside a string or literal).
    pub(crate) fn end_line(&mut self) {
        if let Some(reply) = parse(&self.line) {
            self.last = Some(reply);
        }
        self.line.clear();
    }

    /// The last tagged completion since the previous call, if any.
    pub(crate) fn take(&mut self) -> Option<TaggedReply> {
        self.last.take()
    }
}

/// `tag SP (OK|NO|BAD) [SP "[" code ...]`; untagged (`*`) and continuation
/// (`+`) lines are not completions.
fn parse(line: &[u8]) -> Option<TaggedReply> {
    let mut words = line.splitn(3, |byte| *byte == b' ');
    let tag = words.next()?;
    if tag.is_empty() || tag == b"*" || tag == b"+" {
        return None;
    }
    let status = match words.next()?.to_ascii_uppercase().as_slice() {
        b"OK" => ReplyStatus::Ok,
        b"NO" => ReplyStatus::No,
        b"BAD" => ReplyStatus::Bad,
        _ => return None,
    };
    let code = words
        .next()
        .and_then(|rest| rest.strip_prefix(b"["))
        .map(|rest| {
            rest.iter()
                .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'-')
                .take(MAX_CODE)
                .map(|byte| char::from(byte.to_ascii_uppercase()))
                .collect()
        })
        .unwrap_or_default();
    Some(TaggedReply { status, code })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(text: &[u8]) -> Option<TaggedReply> {
        let mut scan = ReplyScan::default();
        for line in text.split(|byte| *byte == b'\n') {
            for byte in line.iter().filter(|byte| **byte != b'\r') {
                scan.byte(*byte);
            }
            scan.end_line();
        }
        scan.take()
    }

    #[test]
    fn reads_the_status_and_code_of_tagged_lines_only() {
        let reply = scan(b"* 1 FETCH (UID 5)\r\nA7 NO [UNAVAILABLE] backend down\r\n").unwrap();
        assert_eq!(reply.status, ReplyStatus::No);
        assert_eq!(reply.code, "UNAVAILABLE");
        let ok = scan(b"a1 ok done\r\n").unwrap();
        assert_eq!((ok.status, ok.code.as_str()), (ReplyStatus::Ok, ""));
        let bad = scan(b"x BAD [parse] what").unwrap();
        assert_eq!((bad.status, bad.code.as_str()), (ReplyStatus::Bad, "PARSE"));
        assert_eq!(scan(b"* NO [ALERT] untagged\r\n"), None);
        assert_eq!(scan(b"+ go ahead\r\n"), None);
        assert_eq!(scan(b"A1 FETCHED\r\n"), None);
    }

    #[test]
    fn taking_the_reply_forgets_it() {
        let mut scan = ReplyScan::default();
        for byte in b"A1 OK done" {
            scan.byte(*byte);
        }
        scan.end_line();
        assert!(scan.take().is_some());
        assert!(scan.take().is_none());
    }
}
