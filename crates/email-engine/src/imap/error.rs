//! How IMAP failures become [`EmailError`]s without keeping their text.

use super::reply::{ReplyStatus, TaggedReply};
use crate::EmailError;

/// The response code of a tagged `NO`.
#[derive(Clone, Copy)]
enum Code<'a> {
    /// No code.
    None,
    /// A code imap-proto does not parse, as RFC 5530's are.
    Rfc5530(&'a str),
    /// `[TRYCREATE]`: the target folder does not exist (RFC 3501 §6.3.11).
    TryCreate,
    /// Another code imap-proto parses (`[ALERT]`, `[READ-ONLY]`, …).
    Other,
}

/// async-imap 0.12 keeps a `NO` as one string, in one of two shapes:
/// `code: {code:?}, info: {text:?}` or `outcome: Outcome { code: …,
/// information: … }`. imap-proto parses RFC 3501's codes into `code`;
/// RFC 5530's stay at the start of the text, as `[NONEXISTENT] …`. Only
/// the code is read here: the rest is the server's and is never kept.
fn response_code(no: &str) -> Code<'_> {
    let Some((code, text)) = no.split_once("info") else {
        return Code::None;
    };
    if code.contains("Some(TryCreate)") {
        return Code::TryCreate;
    }
    if !code.contains("code: None") {
        return Code::Other;
    }
    let Some((_, text)) = text.split_once("Some(\"[") else {
        return Code::None;
    };
    match text.split_once(']') {
        Some((code, _))
            if !code.is_empty()
                && code
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte == b'-') =>
        {
            Code::Rfc5530(code)
        }
        _ => Code::None,
    }
}

/// RFC 5530's codes for "try again later".
fn is_busy(code: Code<'_>) -> bool {
    matches!(
        code,
        Code::Rfc5530("UNAVAILABLE" | "INUSE" | "LIMIT" | "SERVERBUG")
    )
}

impl EmailError {
    /// Classifies an async-imap error without keeping any of its text.
    pub(crate) fn from_imap(error: &async_imap::error::Error) -> Self {
        use async_imap::error::Error;
        match error {
            Error::Io(io) => Self::from_io(io),
            Error::ConnectionLost => Self::ConnectionLost,
            Error::No(_) | Error::Bad(_) | Error::Append => Self::Refused,
            Error::Validate(_) => Self::InvalidInput("a name or value IMAP cannot carry"),
            _ => Self::Malformed,
        }
    }

    /// Classifies a refused `SELECT` or `STATUS` by its RFC 5530 response
    /// code, never by its text: `[NONEXISTENT]` or no code is a missing
    /// folder; `[UNAVAILABLE]`, `[INUSE]`, `[LIMIT]` and `[SERVERBUG]` are
    /// worth retrying later; any other code is a plain refusal.
    pub(crate) fn from_folder_refusal(error: &async_imap::error::Error) -> Self {
        use async_imap::error::Error;
        let Error::No(text) = error else {
            return Self::from_imap(error);
        };
        match response_code(text) {
            Code::None | Code::Rfc5530("NONEXISTENT") => Self::NoSuchFolder,
            code if is_busy(code) => Self::ServerBusy,
            Code::Rfc5530(_) | Code::TryCreate | Code::Other => Self::Refused,
        }
    }

    /// Checks the tagged completion of a `FETCH`, `STORE` or `LIST`,
    /// whose stream async-imap ends without looking at it (`reply.rs`).
    /// No completion means the connection closed mid-answer. The sync
    /// engine isolates a message only on `Protocol` (spec §4 "poison
    /// messages"), so every code that blames the server must be
    /// `Network`: `[UNAVAILABLE]`, `[INUSE]`, `[LIMIT]`, `[SERVERBUG]`,
    /// `[ALERT]` and `[EXPUNGEISSUED]` become `ServerBusy`. A `NO` without
    /// a code stays `Refused`: servers use it both for an outage and for a
    /// message they cannot serve, and only the latter must not stall a
    /// folder for good. The sync engine tells them apart: it isolates a
    /// message only when its neighbours can be fetched, and fetches what
    /// it recorded again later.
    pub(crate) fn check_reply(reply: Option<TaggedReply>) -> Result<(), Self> {
        let Some(reply) = reply else {
            return Err(Self::ConnectionLost);
        };
        match reply.status {
            ReplyStatus::Ok => Ok(()),
            ReplyStatus::No
                if matches!(
                    reply.code.as_str(),
                    "UNAVAILABLE" | "INUSE" | "LIMIT" | "SERVERBUG" | "ALERT" | "EXPUNGEISSUED"
                ) =>
            {
                Err(Self::ServerBusy)
            }
            ReplyStatus::No | ReplyStatus::Bad => Err(Self::Refused),
        }
    }

    /// Classifies a refused `APPEND` by its code: `[TRYCREATE]`,
    /// `[NONEXISTENT]` or no code is a missing folder, the busy codes are
    /// worth retrying later, any other code (`[OVERQUOTA]`, …) is refused.
    pub(crate) fn from_append_refusal(error: &async_imap::error::Error) -> Self {
        use async_imap::error::Error;
        let Error::No(text) = error else {
            return Self::from_imap(error);
        };
        match response_code(text) {
            Code::None | Code::TryCreate | Code::Rfc5530("NONEXISTENT") => Self::NoSuchFolder,
            code if is_busy(code) => Self::ServerBusy,
            Code::Rfc5530(_) | Code::Other => Self::Refused,
        }
    }

    /// Classifies a refused `MOVE` or `COPY` by its code: only
    /// `[TRYCREATE]` and `[NONEXISTENT]` mean the target folder is missing.
    /// Unlike `APPEND`, a `NO` without a code is a plain refusal (a quota,
    /// a read-only source, a server policy): the folder may well exist.
    pub(crate) fn from_move_refusal(error: &async_imap::error::Error) -> Self {
        use async_imap::error::Error;
        let Error::No(text) = error else {
            return Self::from_imap(error);
        };
        match response_code(text) {
            Code::TryCreate | Code::Rfc5530("NONEXISTENT") => Self::NoSuchFolder,
            code if is_busy(code) => Self::ServerBusy,
            Code::None | Code::Rfc5530(_) | Code::Other => Self::Refused,
        }
    }

    /// Classifies a refused `LOGIN` or `AUTHENTICATE`: `AuthFailed` (the
    /// user must act), unless the RFC 5530 code says the server is busy
    /// (`[UNAVAILABLE]`, `[INUSE]`, `[LIMIT]`, `[SERVERBUG]`), which is worth
    /// retrying later, as SMTP's 4xx replies are.
    pub(crate) fn from_login_refusal(error: &async_imap::error::Error) -> Self {
        use async_imap::error::Error;
        match error {
            Error::No(text) if is_busy(response_code(text)) => Self::ServerBusy,
            Error::No(_) | Error::Bad(_) => Self::AuthFailed,
            other => Self::from_imap(other),
        }
    }

    /// Whether the connection is unusable after this error, so the session
    /// must not send another command.
    pub(crate) fn closes_session(&self) -> bool {
        matches!(
            self,
            Self::Unreachable
                | Self::ConnectionLost
                | Self::Timeout
                | Self::SessionClosed
                | Self::Malformed
                | Self::Tls
        )
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;
    use pulse_core::CoreError;

    /// async-imap embeds server bytes in parse errors and server text in
    /// `No`: none of it may reach the error.
    #[test]
    fn imap_errors_lose_the_server_text() {
        let leaked = "Subject: secret plans for anna@pulse.example";
        for error in [
            async_imap::error::Error::No(leaked.into()),
            async_imap::error::Error::Bad(leaked.into()),
            async_imap::error::Error::Io(io::Error::other(leaked)),
            async_imap::error::Error::Io(io::Error::new(io::ErrorKind::InvalidData, leaked)),
        ] {
            let core = CoreError::from(EmailError::from_imap(&error));
            assert!(!format!("{core:?}").contains("secret"), "{core:?}");
        }
    }

    #[test]
    fn folder_refusals_are_classified_by_code_alone() {
        use async_imap::error::Error;
        let no = |text: &str| Error::No(text.to_owned());
        let cases = [
            (
                r#"code: None, info: Some("[NONEXISTENT] No such mailbox")"#,
                "NoSuchFolder",
            ),
            (
                r#"code: None, info: Some("Mailbox does not exist")"#,
                "NoSuchFolder",
            ),
            (
                r#"code: None, info: Some("[UNAVAILABLE] Try later")"#,
                "ServerBusy",
            ),
            (r#"code: None, info: Some("[INUSE] Locked")"#, "ServerBusy"),
            (r#"code: None, info: Some("[NOPERM] Not yours")"#, "Refused"),
            (r#"code: Some(TryCreate), info: Some("no")"#, "Refused"),
            (
                r#"outcome: Outcome { code: None, information: Some("[NONEXISTENT] x") }"#,
                "NoSuchFolder",
            ),
            (
                r#"outcome: Outcome { code: None, information: Some("[LIMIT] x") }"#,
                "ServerBusy",
            ),
        ];
        for (text, expected) in cases {
            let error = EmailError::from_folder_refusal(&no(text));
            assert_eq!(format!("{error:?}"), expected, "{text}");
        }
    }

    /// A refused `FETCH` is a poison signal (`Protocol`) only without a
    /// code; every code that blames the server is `Network`, and a missing
    /// completion is a lost connection.
    #[test]
    fn fetch_replies_blame_the_server_unless_they_have_no_code() {
        use super::super::reply::{ReplyStatus, TaggedReply};
        use ReplyStatus::{Bad, No};
        let reply = |status, code: &str| {
            let reply = Some(TaggedReply {
                status,
                code: code.to_owned(),
            });
            match EmailError::check_reply(reply) {
                Ok(()) => "Ok".to_owned(),
                Err(error) => format!("{error:?}"),
            }
        };
        for code in [
            "UNAVAILABLE",
            "LIMIT",
            "SERVERBUG",
            "INUSE",
            "EXPUNGEISSUED",
            "ALERT",
        ] {
            assert_eq!(reply(No, code), "ServerBusy", "{code}");
        }
        assert_eq!(reply(No, ""), "Refused");
        assert_eq!(reply(No, "NOPERM"), "Refused");
        assert_eq!(reply(Bad, "UNAVAILABLE"), "Refused");
        assert_eq!(reply(ReplyStatus::Ok, ""), "Ok");
        assert_eq!(
            format!("{:?}", EmailError::check_reply(None)),
            "Err(ConnectionLost)"
        );
        assert!(matches!(
            pulse_core::CoreError::from(EmailError::ServerBusy),
            pulse_core::CoreError::Network(_)
        ));
    }

    /// async-imap `trace!`s every command it sends, `LOGIN` passwords and
    /// `AUTHENTICATE` tokens included. The workspace's `log` features cap
    /// the level at compile time, so those calls are not in the binary.
    #[test]
    fn protocol_trace_logging_is_compiled_out() {
        assert!(log::STATIC_MAX_LEVEL <= log::LevelFilter::Info);
    }
}
