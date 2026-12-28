# 0007. Mail transport: rustls with aws-lc-rs, and SMTP DATA written by Pulse

- Status: Accepted
- Date: 2026-12-18

## Context

AC-01 ("no duplicates") rests on one distinction (ADR 0004): an SMTP
attempt that failed *before* the end-of-data marker sent nothing and may be
retried; one that failed *after* it may have been delivered and must never
be retried automatically. The transport must report which.

We also need TLS with certificate validation the user can trust, IMAP with
IDLE, CONDSTORE and SPECIAL-USE, and no secret in any log.

## Decision

- **SMTP: `mail-send` 0.7 for the connection, Pulse for the transaction.**
  `mail-send` connects, upgrades with STARTTLS (failing if it is not
  offered), and authenticates (PLAIN/LOGIN, XOAUTH2). Pulse then sends
  `MAIL FROM`, every `RCPT TO` and `DATA`, writes the dot-stuffed body and,
  from the first byte of the end-of-data marker on, treats a lost
  connection, a timeout or a non-2xx/4xx/5xx reply as `Unknown`.
  Connect, TLS and sign-in failures are errors of `send` (`Network`,
  `Auth`, `Protocol`), not outcomes: no transaction started. The body is
  normalised to CRLF before dot-stuffing.
  Rejected: `lettre` 0.11 and `mail-send`'s own `send`/`data`. Both write
  the marker and read the reply in one call and report a write error and a
  read error alike; a test (`the_high_level_send_cannot_tell_before_from_after_the_dot`)
  shows identical errors for both cases. `lettre` also cannot take our
  rustls config.
- **A refused recipient fails the whole message** (5xx `Permanent`, 4xx
  `Transient`), with `RSET` before `DATA`: sending to the others would make
  "Try again" duplicate their copy.
- **TLS: rustls 0.23 with the aws-lc-rs provider and
  `rustls-platform-verifier`.** `ring`'s provider is deprecated in rustls
  0.23.48+; aws-lc-rs is rustls' default and builds without cmake. The OS
  trust store honours user-installed CAs and revocation; `webpki-roots`
  (CDLA licence, no user CAs) was rejected. An untrusted certificate is
  `Protocol` for IMAP and SMTP alike: retrying cannot fix it. Any other
  TLS failure is `Network`. `TlsTrust::Pinned` exists only with the
  `test-pinning` feature, for test servers.
- **Accepted exception: revocation checks reach the certificate's CA.**
  Pulse otherwise talks only to the user's mail and OAuth providers
  (spec §7). The platform verifier (Security.framework on macOS) may
  fetch OCSP responses, CRLs and missing intermediates, exactly as
  Mail.app does. These requests reveal which mail server the user
  connects to, to that server's CA, and carry no user data. Turning
  revocation off would be worse; Pulse does not add requests of its own.
- **Timeouts are for silence.** IMAP commands fail only when no byte
  moves for the command timeout (a wrapper counts the stream's progress);
  SMTP applies it per 64 KiB piece of the body. Large messages over slow
  links are not cut off.
- **IMAP: `async-imap` 0.12** (tokio). Its errors carry server text and raw
  bytes, so they are mapped to fixed messages (a refused `SELECT`/`STATUS`
  by its RFC 5530 code alone); it `trace!`s every command,
  passwords included, so `log`'s level is capped at `info` at compile time
  (`max_level_info`, `release_max_level_info`), checked by a test.
- **A nesting guard before the parser.** imap-proto parses parenthesised
  lists recursively with no limit; measured on a 2 MiB stack, nested
  multiparts abort at about 350 levels in this workspace's debug build
  (dependencies at `opt-level = 2`) and about 50 with dependencies
  unoptimised. Since a message over the size limit is fetched with its
  `BODYSTRUCTURE`, a stranger could abort Pulse on every sync. Every byte
  received passes a streaming lexer (`imap/depth.rs`) that refuses a
  response nested deeper than 40 levels; 32 MIME levels need about 36.
- **Testing:** scripted servers in unit tests; GreenMail
  (`greenmail/standalone:2.1.18`, pinned by digest) through
  `cargo xtask test-integration` and a CI job.
- **Advisories:** `pin-utils` (via async-imap) and `chrono` (via
  async-imap and oauth2) are flagged unmaintained, with no vulnerability.
  They are ignored in `deny.toml` with reasons, to be revisited on each
  release of those crates.

## Consequences

- `pulse-email` owns about 80 lines of SMTP transaction code that a
  library would otherwise hide, with tests for every outcome.
- The SMTP reply text reaches `SendOutcome` and the outbox job's
  `last_error` (shown to the user, stored encrypted), never a log.
- GreenMail has no SPECIAL-USE and no CONDSTORE: those paths are tested
  against scripted servers only until a real-provider test account
  exists (planned later; its credentials stay out of CI logs).
- Certificate revocation checks contact CAs (see the exception above).
- Two unmaintained transitive crates stay until async-imap and oauth2 move
  on.
