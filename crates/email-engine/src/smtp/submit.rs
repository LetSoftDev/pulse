//! One SMTP transaction, classified so that a message that may have been
//! delivered is never reported as safe to retry (spec §5, AC-01).

use std::time::Duration;

use mail_send::SmtpClient;
use mail_send::smtp::message::Parameters;
use pulse_core::model::{Envelope, SendOutcome};
use pulse_core::ports::SendAttempt;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

use super::classify;
use crate::TransportConfig;

/// The body is written in pieces of this size, each under the command
/// timeout: a large message over a slow link fails only if a piece stalls.
const BODY_CHUNK: usize = 64 * 1024;
/// `QUIT` after an accepted message is a courtesy; it cannot change the
/// outcome, so it gets little time.
const QUIT_TIMEOUT: Duration = Duration::from_secs(2);

/// The body as SMTP carries it (RFC 5321 §2.3.8, §4.5.2): every line end
/// CRLF (a bare CR or LF becomes CRLF, so no server can see a line end we
/// did not escape), and a `.` that starts a line doubled. Returns the body
/// and the end-of-data marker (with a line break first when the body does
/// not end with one).
pub(crate) fn dot_stuff(message: &[u8]) -> (Vec<u8>, &'static [u8]) {
    let mut out = Vec::with_capacity(message.len() + message.len() / 64 + 8);
    let mut line_start = true;
    let mut bytes = message.iter().copied().peekable();
    while let Some(byte) = bytes.next() {
        if byte == b'\r' || byte == b'\n' {
            if byte == b'\r' && bytes.peek() == Some(&b'\n') {
                bytes.next();
            }
            out.extend_from_slice(b"\r\n");
            line_start = true;
            continue;
        }
        if line_start && byte == b'.' {
            out.push(b'.');
        }
        out.push(byte);
        line_start = false;
    }
    let marker: &'static [u8] = if out.ends_with(b"\r\n") {
        b".\r\n"
    } else {
        b"\r\n.\r\n"
    };
    (out, marker)
}

/// `MAIL FROM`, every `RCPT TO`, `DATA`, the body and the end-of-data
/// marker, on an authenticated client.
///
/// - Any refusal before `DATA` resets the transaction (`RSET`) and fails
///   the whole message: 4xx `Transient`, 5xx `Permanent`. Nothing is sent
///   to anyone (ADR 0007).
/// - A failure while writing the body, or a piece of it that stalls for
///   the command timeout, is `Transient`: without the marker the server
///   cannot accept the message.
/// - If `attempt` is stopped before the marker, no marker is sent:
///   `Stopped`.
/// - From the first byte of the marker on, only a 2xx/4xx/5xx reply is
///   conclusive; a lost connection, a timeout or another reply is
///   `Unknown`.
pub(crate) async fn submit<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut SmtpClient<S>,
    envelope: &Envelope,
    mime: &[u8],
    attempt: &SendAttempt,
    config: &TransportConfig,
) -> SendOutcome {
    if let Err(refused) = send_envelope(client, envelope).await {
        return refused;
    }
    let (body, marker) = dot_stuff(mime);
    if let Err(failed) = send_body(client, &body, attempt, config).await {
        return failed;
    }
    if !attempt.commit() {
        return SendOutcome::Stopped;
    }
    end_data(client, marker, config).await
}

/// `MAIL FROM`, every `RCPT TO` and `DATA`, up to the server's 354. Any
/// refusal is the message's outcome: nothing was sent to anyone.
async fn send_envelope<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut SmtpClient<S>,
    envelope: &Envelope,
) -> Result<(), SendOutcome> {
    let mut parameters = Parameters::default();
    let non_ascii = std::iter::once(envelope.from())
        .chain(envelope.recipients())
        .any(|address| !address.as_str().is_ascii());
    if non_ascii {
        parameters.add("SMTPUTF8");
    }
    if let Err(error) = client
        .mail_from(envelope.from().as_str(), &parameters)
        .await
    {
        return Err(classify::before_data(&error));
    }
    for recipient in envelope.recipients() {
        if let Err(error) = client
            .rcpt_to(recipient.as_str(), &Parameters::default())
            .await
        {
            let _ = client.rset().await;
            return Err(classify::before_data(&error));
        }
    }
    match client.cmd(b"DATA\r\n").await {
        Ok(reply) if reply.code() == 354 => Ok(()),
        Ok(reply) => Err(classify::by_code(reply.code(), &reply.to_string())),
        Err(error) => Err(classify::before_data(&error)),
    }
}

/// The dot-stuffed body, in pieces that must each move within the command
/// timeout. A failure is `Transient`: without the marker the server cannot
/// accept the message.
async fn send_body<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut SmtpClient<S>,
    body: &[u8],
    attempt: &SendAttempt,
    config: &TransportConfig,
) -> Result<(), SendOutcome> {
    let mut sent = 0;
    for piece in body.chunks(BODY_CHUNK) {
        let written = tokio::time::timeout(config.command_timeout, async {
            client.stream.write_all(piece).await?;
            client.stream.flush().await
        })
        .await;
        if !matches!(written, Ok(Ok(()))) {
            return Err(SendOutcome::Transient(
                "the connection failed while the message was being sent".into(),
            ));
        }
        sent += piece.len() as u64;
        attempt.advance(sent);
    }
    Ok(())
}

/// The end-of-data marker and the server's verdict. From the marker's
/// first byte on, only a 2xx/4xx/5xx reply is conclusive.
async fn end_data<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut SmtpClient<S>,
    marker: &[u8],
    config: &TransportConfig,
) -> SendOutcome {
    let reply = tokio::time::timeout(config.data_end_timeout, async {
        client
            .stream
            .write_all(marker)
            .await
            .map_err(mail_send::Error::Io)?;
        client.stream.flush().await.map_err(mail_send::Error::Io)?;
        client.read().await
    })
    .await;
    match reply {
        Ok(Ok(reply)) if (200..300).contains(&reply.code()) => {
            // Accepted is final from here; QUIT is best effort.
            let _ = tokio::time::timeout(QUIT_TIMEOUT, client.cmd(b"QUIT\r\n")).await;
            SendOutcome::Accepted
        }
        Ok(Ok(reply)) if (400..600).contains(&reply.code()) => {
            classify::by_code(reply.code(), &reply.to_string())
        }
        Ok(Ok(reply)) => SendOutcome::Unknown(format!(
            "unexpected reply {} after the message was sent",
            reply.code()
        )),
        Ok(Err(_)) => {
            SendOutcome::Unknown("the connection was lost after the message was sent".into())
        }
        Err(_) => SendOutcome::Unknown("no answer after the message was sent".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_servers::{AfterDot, SmtpScript, smtp_server};
    use pulse_core::testing::fixtures::addr;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

    /// Generous timeouts: only the silence case waits for one, and it
    /// shortens `data_end_timeout` itself.
    fn config() -> TransportConfig {
        TransportConfig {
            command_timeout: Duration::from_secs(10),
            data_end_timeout: Duration::from_secs(10),
            ..TransportConfig::default()
        }
    }

    fn envelope() -> Envelope {
        Envelope::new(addr("anna@pulse.example"), [addr("ben@pulse.example")]).unwrap()
    }

    const MESSAGE: &[u8] = b"Subject: hi\r\n\r\n.hidden\r\nbye\r\n";

    async fn send_to(script: SmtpScript) -> (SendOutcome, Vec<u8>) {
        send_with(script, config()).await
    }

    async fn send_with(script: SmtpScript, config: TransportConfig) -> (SendOutcome, Vec<u8>) {
        let attempt = SendAttempt::new(MESSAGE.len() as u64);
        send_attempt(script, config, &attempt).await
    }

    async fn send_attempt(
        script: SmtpScript,
        config: TransportConfig,
        attempt: &SendAttempt,
    ) -> (SendOutcome, Vec<u8>) {
        let (port, server) = smtp_server(script).await;
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let mut client = SmtpClient {
            stream,
            timeout: config.command_timeout,
        };
        let outcome = submit(&mut client, &envelope(), MESSAGE, attempt, &config).await;
        drop(client);
        (outcome, server.await.unwrap())
    }

    #[tokio::test]
    async fn accepted_after_250_with_the_body_dot_stuffed() {
        let (outcome, body) = send_to(SmtpScript::accepting()).await;
        assert_eq!(outcome, SendOutcome::Accepted);
        assert_eq!(body, b"Subject: hi\r\n\r\n..hidden\r\nbye\r\n");
    }

    /// The AC-01 cases: after the final dot only a reply is conclusive.
    #[tokio::test]
    async fn a_lost_connection_or_silence_after_the_dot_is_unknown() {
        let (outcome, _) = send_to(SmtpScript {
            after_dot: AfterDot::Drop,
            ..SmtpScript::accepting()
        })
        .await;
        assert!(matches!(outcome, SendOutcome::Unknown(_)), "{outcome:?}");
        let quick = TransportConfig {
            data_end_timeout: Duration::from_millis(200),
            ..config()
        };
        let (outcome, _) = send_with(
            SmtpScript {
                after_dot: AfterDot::Silence,
                ..SmtpScript::accepting()
            },
            quick,
        )
        .await;
        assert!(matches!(outcome, SendOutcome::Unknown(_)), "{outcome:?}");
        let (outcome, _) = send_to(SmtpScript {
            after_dot: AfterDot::Reply("199 what\r\n"),
            ..SmtpScript::accepting()
        })
        .await;
        assert!(matches!(outcome, SendOutcome::Unknown(_)), "{outcome:?}");
    }

    /// The marker is never sent, so the server cannot accept the message.
    #[tokio::test]
    async fn a_stopped_attempt_sends_no_marker() {
        let attempt = SendAttempt::new(MESSAGE.len() as u64);
        assert!(attempt.stop());
        let (outcome, body) = send_attempt(SmtpScript::accepting(), config(), &attempt).await;
        assert_eq!(outcome, SendOutcome::Stopped);
        assert!(!body.ends_with(b".\r\n"), "{body:?}");
    }

    /// The bytes sent are reported piece by piece, the whole only with
    /// the marker.
    #[tokio::test]
    async fn the_attempt_follows_the_body() {
        let (client_side, mut server_side) = tokio::io::duplex(BODY_CHUNK);
        let mut client = SmtpClient {
            stream: client_side,
            timeout: Duration::from_secs(10),
        };
        let body = vec![b'a'; 3 * BODY_CHUNK];
        let attempt = SendAttempt::new(body.len() as u64);
        let sending = async {
            send_body(&mut client, &body, &attempt, &config())
                .await
                .unwrap();
        };
        let reading = async {
            let mut piece = vec![0_u8; BODY_CHUNK];
            let mut seen = Vec::new();
            for _ in 0..3 {
                let last = seen.last().copied().unwrap_or(0);
                seen.push(attempt.moved_past(last).await);
                server_side.read_exact(&mut piece).await.unwrap();
            }
            seen
        };
        let ((), seen) = tokio::join!(sending, reading);
        let chunk = BODY_CHUNK as u64;
        assert_eq!(seen, [chunk, 2 * chunk, 3 * chunk - 1]);
    }

    #[tokio::test]
    async fn replies_after_the_dot_are_classified_by_code() {
        let (outcome, _) = send_to(SmtpScript {
            after_dot: AfterDot::Reply("451 try later\r\n"),
            ..SmtpScript::accepting()
        })
        .await;
        assert!(matches!(outcome, SendOutcome::Transient(_)), "{outcome:?}");
        let (outcome, _) = send_to(SmtpScript {
            after_dot: AfterDot::Reply("554 rejected\r\n"),
            ..SmtpScript::accepting()
        })
        .await;
        assert!(matches!(outcome, SendOutcome::Permanent(_)), "{outcome:?}");
    }

    #[tokio::test]
    async fn a_lost_connection_at_data_is_transient() {
        let (outcome, _) = send_to(SmtpScript {
            data_reply: None,
            ..SmtpScript::accepting()
        })
        .await;
        assert!(matches!(outcome, SendOutcome::Transient(_)), "{outcome:?}");
    }

    #[tokio::test]
    async fn a_refused_recipient_fails_the_message_before_data() {
        let (outcome, body) = send_to(SmtpScript {
            rcpt_reply: "550 no such user\r\n",
            ..SmtpScript::accepting()
        })
        .await;
        assert!(matches!(outcome, SendOutcome::Permanent(_)), "{outcome:?}");
        assert!(body.is_empty());
        let (outcome, _) = send_to(SmtpScript {
            rcpt_reply: "451 greylisted\r\n",
            ..SmtpScript::accepting()
        })
        .await;
        assert!(matches!(outcome, SendOutcome::Transient(_)), "{outcome:?}");
    }

    /// The body write fails before the marker: the peer has gone and the
    /// in-memory pipe refuses writes.
    #[tokio::test]
    async fn a_write_failure_before_the_dot_is_transient() {
        let (client_side, server_side) = tokio::io::duplex(64);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server_side);
            let mut read = BufReader::new(read);
            for reply in ["250 ok\r\n", "250 ok\r\n", "354 go\r\n"] {
                let mut line = String::new();
                read.read_line(&mut line).await.unwrap();
                write.write_all(reply.as_bytes()).await.unwrap();
            }
            let mut first = [0_u8; 8];
            read.read_exact(&mut first).await.unwrap();
        });
        let mut client = SmtpClient {
            stream: client_side,
            timeout: Duration::from_secs(10),
        };
        let body = vec![b'a'; 64 * 1024];
        let attempt = SendAttempt::new(body.len() as u64);
        let outcome = submit(&mut client, &envelope(), &body, &attempt, &config()).await;
        assert!(attempt.stop(), "never completed");
        server.await.unwrap();
        assert!(matches!(outcome, SendOutcome::Transient(_)), "{outcome:?}");
    }

    #[test]
    fn dot_stuffing_and_the_marker() {
        assert_eq!(
            dot_stuff(b".a\r\n.\r\nb"),
            (b"..a\r\n..\r\nb".to_vec(), &b"\r\n.\r\n"[..])
        );
        assert_eq!(dot_stuff(b"a\r\n").1, b".\r\n");
        assert_eq!(dot_stuff(b"").1, b"\r\n.\r\n");
    }

    /// A bare CR or LF is a line end to some servers: it becomes CRLF
    /// before dot-stuffing, so `\r.\r\n` cannot end the data early.
    #[test]
    fn bare_line_ends_become_crlf_before_stuffing() {
        assert_eq!(dot_stuff(b"a\r.\r\nb").0, b"a\r\n..\r\nb");
        assert_eq!(dot_stuff(b"a\n.\nb\n").0, b"a\r\n..\r\nb\r\n");
        assert_eq!(dot_stuff(b"a\r\r\n").0, b"a\r\n\r\n");
    }

    /// Evidence for ADR 0007: `mail-send`'s own `send` reports the same
    /// error for a connection lost at DATA (nothing sent) and one lost
    /// after the final dot (maybe delivered), so it cannot classify.
    #[tokio::test]
    async fn the_high_level_send_cannot_tell_before_from_after_the_dot() {
        async fn high_level(script: SmtpScript) -> String {
            let (port, _server) = smtp_server(script).await;
            let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            let mut client = SmtpClient {
                stream,
                timeout: Duration::from_secs(10),
            };
            let message = mail_send::smtp::message::Message::new(
                "anna@pulse.example",
                ["ben@pulse.example"],
                b"Subject: x\r\n\r\nx\r\n".as_slice(),
            );
            format!("{:?}", client.send(message).await.unwrap_err())
        }
        let before = high_level(SmtpScript {
            data_reply: None,
            ..SmtpScript::accepting()
        })
        .await;
        let after = high_level(SmtpScript {
            after_dot: AfterDot::Drop,
            ..SmtpScript::accepting()
        })
        .await;
        assert_eq!(before, after);
    }
}
