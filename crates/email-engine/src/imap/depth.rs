//! A streaming check on the server's bytes before they reach async-imap.
//! imap-proto parses parenthesised lists (`BODYSTRUCTURE`, `ENVELOPE`, body
//! extensions) recursively with no depth limit, so a deeply nested
//! structure, from a stranger's mail or a hostile server, would overflow
//! the stack and abort Pulse. [`DepthGuard`] counts the nesting as bytes
//! arrive and refuses a response that goes deeper than [`MAX_PAREN_DEPTH`],
//! so the parser never sees it.

use std::io;

use super::reply::{ReplyScan, TaggedReply};

/// The deepest parenthesis nesting accepted in one response.
///
/// Measured on a 2 MiB stack (a tokio worker or test thread) by sending
/// nested structures through async-imap (2026-12-18, imap-proto 0.17):
/// - this workspace's debug build (dependencies at `opt-level = 2`) aborts
///   at about 350 levels of nested multiparts and 500 of nested
///   `message/rfc822` parts: more than 8 times this limit;
/// - with dependencies at `opt-level = 0`, which this workspace never
///   uses, it aborts at about 50: the limit still parses, with less room.
///
/// Mail nested 32 MIME levels deep, as deep as `pulse-mime` reads, needs
/// about 36: the FETCH list, one level per multipart, the leaf and its
/// parameter or disposition lists.
pub(crate) const MAX_PAREN_DEPTH: u32 = 40;

/// The longest literal length read from `{n}`; a longer announcement is
/// refused (imap-proto itself takes at most `u32::MAX`).
const MAX_LITERAL_DIGITS: u32 = 10;

/// Tracks the parenthesis depth of the response being received.
#[derive(Debug, Default)]
pub(crate) struct DepthGuard {
    depth: u32,
    state: State,
    /// What kind of line this is, once its first word is known.
    line: Line,
    /// The last tagged completion (`reply.rs`): the guard already knows
    /// where lines and literals are.
    reply: ReplyScan,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Line {
    /// The start of a response: its kind is not known yet.
    #[default]
    Start,
    /// After `*` or a tag, before the word that tells the kind.
    Tag,
    /// Reading the first word after `* ` or the tag (up to 7 letters).
    Word { letters: [u8; 7], len: u8 },
    /// Data (`FETCH`, `LIST`, …): strings may be quoted or literals.
    Data,
    /// A status (`OK`, `NO`, `BAD`, `BYE`, `PREAUTH`) or a continuation:
    /// the rest of the line is free text to imap-proto.
    Text,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Normal,
    /// After a CR outside a string.
    Cr,
    Quoted,
    QuotedEscape,
    /// Inside `{digits`: the length so far and the number of digits.
    Count {
        length: u64,
        digits: u32,
    },
    /// After `+` in `{n+`.
    CountPlus {
        length: u64,
    },
    /// After `}`: a literal only if CRLF follows at once.
    Announced {
        length: u64,
    },
    AnnouncedCr {
        length: u64,
    },
    /// Inside a literal: the bytes left.
    Literal {
        left: u64,
    },
}

fn refused(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

impl DepthGuard {
    /// The last tagged completion received since the previous call.
    pub(crate) fn take_reply(&mut self) -> Option<TaggedReply> {
        self.reply.take()
    }

    /// Checks the next bytes from the server. An error means the
    /// connection must not be read further.
    pub(crate) fn scan(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut index = 0;
        while index < bytes.len() {
            if let State::Literal { left } = self.state {
                // Skip what the literal still holds in this read.
                let available = (bytes.len() - index) as u64;
                let skipped = left.min(available);
                index += skipped as usize;
                self.state = if skipped == left {
                    State::Normal
                } else {
                    State::Literal {
                        left: left - skipped,
                    }
                };
                continue;
            }
            self.byte(bytes[index])?;
            index += 1;
        }
        Ok(())
    }

    fn byte(&mut self, byte: u8) -> io::Result<()> {
        if byte != b'\r' && byte != b'\n' {
            self.reply.byte(byte);
        }
        if self.line != Line::Data && self.line != Line::Text {
            self.classify(byte);
        }
        match self.state {
            State::Normal => self.normal(byte),
            State::Cr => self.after_cr(byte),
            State::Quoted => {
                self.state = match byte {
                    b'\\' => State::QuotedEscape,
                    b'"' => State::Normal,
                    // imap-proto refuses CR in a quoted string, so the
                    // response ends here as far as the count goes.
                    b'\r' => State::Cr,
                    _ => State::Quoted,
                };
                Ok(())
            }
            State::QuotedEscape => {
                self.state = State::Quoted;
                Ok(())
            }
            State::Count { length, digits } => self.count(byte, length, digits),
            State::CountPlus { length } if byte == b'}' => {
                self.state = State::Announced { length };
                Ok(())
            }
            State::Announced { length } if byte == b'\r' => {
                self.state = State::AnnouncedCr { length };
                Ok(())
            }
            State::AnnouncedCr { length } if byte == b'\n' => self.start_literal(length),
            // Not a literal after all: the bytes so far were plain text.
            State::CountPlus { .. } | State::Announced { .. } | State::AnnouncedCr { .. } => {
                self.state = State::Normal;
                self.normal(byte)
            }
            State::Literal { .. } => Ok(()),
        }
    }

    /// After a CR outside a string: CRLF ends the line.
    fn after_cr(&mut self, byte: u8) -> io::Result<()> {
        if byte == b'\n' {
            self.end_line();
            Ok(())
        } else {
            self.state = State::Normal;
            self.normal(byte)
        }
    }

    /// Inside `{digits`: one more digit, `+`, `}`, or not a literal.
    fn count(&mut self, byte: u8, length: u64, digits: u32) -> io::Result<()> {
        match byte {
            b'0'..=b'9' if digits < MAX_LITERAL_DIGITS => {
                self.state = State::Count {
                    length: length * 10 + u64::from(byte - b'0'),
                    digits: digits + 1,
                };
                Ok(())
            }
            b'0'..=b'9' => Err(refused("literal too long")),
            b'+' if digits > 0 => {
                self.state = State::CountPlus { length };
                Ok(())
            }
            b'}' if digits > 0 => {
                self.state = State::Announced { length };
                Ok(())
            }
            _ => {
                self.state = State::Normal;
                self.normal(byte)
            }
        }
    }

    /// `{n}` and CRLF: the next `n` bytes are skipped, unless the line is
    /// free text, where imap-proto would not read a literal.
    fn start_literal(&mut self, length: u64) -> io::Result<()> {
        if self.line == Line::Text {
            return Err(refused("a literal in free text"));
        }
        self.state = if length == 0 {
            State::Normal
        } else {
            State::Literal { left: length }
        };
        Ok(())
    }

    /// Outside strings and literals.
    fn normal(&mut self, byte: u8) -> io::Result<()> {
        match byte {
            b'(' => {
                self.depth += 1;
                if self.depth > MAX_PAREN_DEPTH {
                    return Err(refused("nested too deep"));
                }
            }
            b')' => self.depth = self.depth.saturating_sub(1),
            b'\r' => self.state = State::Cr,
            // Free text has no strings: a quote there could hide what
            // follows from the count.
            b'"' if self.line == Line::Data => self.state = State::Quoted,
            // Literals are announced in data; in free text the
            // announcement is refused once its CRLF arrives.
            b'{' if matches!(self.line, Line::Data | Line::Text) => {
                self.state = State::Count {
                    length: 0,
                    digits: 0,
                };
            }
            _ => {}
        }
        Ok(())
    }

    fn end_line(&mut self) {
        self.reply.end_line();
        self.depth = 0;
        self.state = State::Normal;
        self.line = Line::Start;
    }

    /// Learns the kind of line from its start, as imap-proto would: `+` is
    /// a continuation, and `* WORD` or `tag WORD` is a status when the word
    /// starts with `OK`, `NO`, `BAD`, `BYE` or `PREAUTH` (case-insensitive).
    fn classify(&mut self, byte: u8) {
        self.line = match self.line {
            Line::Start if byte == b'+' => Line::Text,
            Line::Start | Line::Tag if byte != b' ' => Line::Tag,
            Line::Start | Line::Tag => Line::Word {
                letters: [0; 7],
                len: 0,
            },
            Line::Word { mut letters, len } if byte.is_ascii_alphabetic() && len < 7 => {
                letters[usize::from(len)] = byte.to_ascii_uppercase();
                Line::Word {
                    letters,
                    len: len + 1,
                }
            }
            Line::Word { letters, len } => {
                let word = &letters[..usize::from(len)];
                let status = ["OK", "NO", "BAD", "BYE", "PREAUTH"]
                    .iter()
                    .any(|status| word.starts_with(status.as_bytes()));
                if status { Line::Text } else { Line::Data }
            }
            line => line,
        };
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::CoreError;
    use pulse_core::model::{FetchLimits, FetchedContent};
    use pulse_core::ports::MailSession;

    use super::*;
    use crate::imap::session::tests::{FULL, SELECT_INBOX, scripted};

    const LIMIT: usize = MAX_PAREN_DEPTH as usize;

    /// Feeds `chunks` to one guard, as consecutive reads.
    fn scan(chunks: &[&[u8]]) -> Result<u32, ()> {
        let mut guard = DepthGuard::default();
        for chunk in chunks {
            guard.scan(chunk).map_err(|_| ())?;
        }
        Ok(guard.depth)
    }

    fn deep(depth: usize) -> Vec<u8> {
        format!("* 1 FETCH {}", "(".repeat(depth)).into_bytes()
    }

    #[test]
    fn depth_is_counted_and_reset_at_the_end_of_a_line() {
        assert_eq!(scan(&[b"* 1 FETCH (A (B) (C (D"]), Ok(3));
        assert_eq!(scan(&[b"* 1 FETCH (A (B\r\n* 2 FETCH (C"]), Ok(1));
        assert_eq!(scan(&[&deep(LIMIT)]), Ok(MAX_PAREN_DEPTH));
        assert_eq!(scan(&[&deep(LIMIT + 1)]), Err(()));
    }

    #[test]
    fn parentheses_in_quoted_strings_and_literals_do_not_count() {
        let quoted = format!("* 1 FETCH (X \"{}\\\"(\" Y)", "(".repeat(100));
        assert_eq!(scan(&[quoted.as_bytes()]), Ok(0));
        let literal = format!("* 1 FETCH (BODY[] {{102}}\r\n{}\r\n)", "(".repeat(100));
        assert_eq!(scan(&[literal.as_bytes()]), Ok(0));
        // `{n+}` and `~{n}` are literals too.
        assert_eq!(scan(&[b"* 1 FETCH (X {3+}\r\n((( Y ~{2}\r\n(( (Z"]), Ok(2));
    }

    #[test]
    fn a_line_break_inside_a_literal_does_not_reset_the_depth() {
        let literal = b"* 1 FETCH (A (B {4}\r\n\r\n\r\n (C";
        assert_eq!(scan(&[literal]), Ok(3));
        // Nor does the line break that ends the literal's announcement.
        assert_eq!(scan(&[b"* 1 FETCH (A {0}\r\n (B"]), Ok(2));
    }

    #[test]
    fn the_state_carries_across_reads() {
        assert_eq!(scan(&[b"* 1 FETCH (A \"((", b"(\" (B"]), Ok(2));
        assert_eq!(
            scan(&[b"* 1 FETCH (BODY[] {1", b"0}\r", b"\n((((((", b"(((( (C"]),
            Ok(2)
        );
        assert_eq!(scan(&[b"* 1 FETCH (A (B\r", b"\n(C"]), Ok(1));
        let mut chunks: Vec<&[u8]> = Vec::new();
        let line = deep(LIMIT + 1);
        chunks.extend(line.chunks(1));
        assert_eq!(scan(&chunks), Err(()));
    }

    /// In a status line the server's text is free text to the parser, so
    /// `{n}` there is not a literal; announcing one is refused rather than
    /// trusted, or the bytes after it would escape the count.
    #[test]
    fn a_literal_in_free_text_is_refused() {
        assert_eq!(scan(&[b"* OK [ALERT] see {12}\r\n"]), Err(()));
        assert_eq!(scan(&[b"a1 NO see {5}\r\n"]), Err(()));
        assert_eq!(scan(&[b"+ {5}\r\n"]), Err(()));
        // Braces that do not announce a literal are just text.
        assert_eq!(scan(&[b"* OK quota {90%} (of it\r\n"]), Ok(0));
        // Quotes are text there too: they cannot hide what follows.
        assert_eq!(scan(&[b"* OK \"((\r\n* 1 FETCH (A"]), Ok(1));
    }

    /// Runs `test` on a thread with the 2 MiB stack of a tokio worker or a
    /// test thread, in a runtime of its own.
    fn on_a_2_mib_thread<F: Future<Output = ()>>(test: impl FnOnce() -> F + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(test());
            })
            .unwrap()
            .join()
            .unwrap();
    }

    /// A FETCH response whose deepest parenthesis is `depth` levels down:
    /// the FETCH list, `depth - 3` nested multiparts, the text part and its
    /// parameter list.
    fn nested_fetch(depth: usize) -> &'static str {
        let levels = depth - 3;
        let leaf = r#"("TEXT" "PLAIN" ("CHARSET" "utf-8") NIL NIL "7BIT" 10 1)"#;
        let body = format!(
            "{}{leaf}{}",
            "(".repeat(levels),
            " \"MIXED\")".repeat(levels)
        );
        let reply = format!(
            "* 2 FETCH (UID 6 BODY[HEADER] {{16}}\r\nSubject: big\r\n\r\n BODYSTRUCTURE {body})\r\n{{tag}} OK done\r\n"
        );
        Box::leak(reply.into_boxed_str())
    }

    async fn fetch_nested(depth: usize) -> (pulse_core::CoreResult<FetchedContent>, bool) {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                (
                    "UID FETCH 6:6 (UID FLAGS INTERNALDATE RFC822.SIZE)",
                    "* 2 FETCH (UID 6 FLAGS () INTERNALDATE \"17-Dec-2026 10:00:00 +0000\" RFC822.SIZE 5000)\r\n{tag} OK done\r\n",
                ),
                (
                    "UID FETCH 6 (UID BODY.PEEK[HEADER] BODYSTRUCTURE)",
                    nested_fetch(depth),
                ),
            ],
            None,
        )
        .await;
        let content = session
            .fetch_messages("INBOX", 6..=6, FetchLimits::per_message(1000))
            .await
            .map(|mut batch| batch.messages.remove(0).content);
        let closed = session.list_folders().await.is_err();
        server.abort();
        (content, closed)
    }

    /// A stranger's mail can nest MIME parts as deep as it likes; the
    /// parser below async-imap recurses once per level and would overflow
    /// the stack. The guard refuses the response first.
    #[test]
    fn a_hostile_nesting_depth_fails_cleanly() {
        on_a_2_mib_thread(|| async {
            let (content, closed) = fetch_nested(10_000).await;
            let error = content.unwrap_err();
            assert!(matches!(error, CoreError::Protocol(_)), "{error:?}");
            assert!(closed, "the session must be closed");
        });
    }

    /// Real mail fits: the limit itself still parses, on the same stack.
    #[test]
    fn a_structure_at_the_depth_limit_parses() {
        on_a_2_mib_thread(|| async {
            let (content, _) = fetch_nested(LIMIT).await;
            let FetchedContent::HeaderOnly { parts, .. } = content.unwrap() else {
                panic!("expected the header only");
            };
            assert_eq!(parts.len(), 1);
            assert_eq!(parts[0].path, vec!["1"; LIMIT - 3].join("."));
        });
    }
}
