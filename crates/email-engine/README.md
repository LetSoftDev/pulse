# pulse-email

The mail transport of Pulse (spec §2.2, §4, §5; ADR 0007). The crate
directory is `crates/email-engine`; the package is `pulse-email`.
`EmailTransport` implements `pulse_core::ports::MailTransport`.

- **TLS only:** rustls with the aws-lc-rs provider, TLS 1.2/1.3, the OS
  trust store (`rustls-platform-verifier`, which checks revocation as
  Mail.app does: ADR 0007). Implicit TLS or STARTTLS; a server that
  refuses STARTTLS is an error, never a plaintext session. An untrusted
  certificate is `Protocol`; any other TLS failure is `Network`, for IMAP
  and SMTP alike. `TlsTrust::Pinned` exists only with the `test-pinning`
  feature, for the GreenMail tests; the app never enables it, and a
  build without debug assertions refuses to compile with it.
- **SMTP:** `mail-send` connects, upgrades and authenticates (PLAIN/LOGIN
  or XOAUTH2); Pulse runs `MAIL`/`RCPT`/`DATA` itself, so the outcome is
  classified as spec §5 requires: a failure from the first byte of the
  end-of-data marker on is `Unknown`, never retried. Connect and sign-in
  failures are errors of `send`, not outcomes. EHLO says `[127.0.0.1]`,
  never the machine's name.
- **IMAP:** `async-imap`. Sessions keep one folder selected and close
  themselves after a connection error. `IDLE` ends with `DONE`, so the
  session stays usable.
- **Moving messages** (`move_messages`, for "delete on the provider"):
  `UID MOVE` when the server has `MOVE`; else `UID COPY` and `\Deleted`,
  then `UID EXPUNGE` of exactly those UIDs with `UIDPLUS`. Without
  `UIDPLUS` the originals stay flagged: a plain `EXPUNGE` would also
  remove messages another client flagged. A missing target
  (`[TRYCREATE]`, `[NONEXISTENT]`) is `NotFound`; it is never created.
  Any other refusal is `Protocol`. Without `MOVE` the steps are not
  atomic: if the copy succeeds and a later step fails, the original
  stays, and retrying the delete puts a second copy in Trash.
- **Finding servers** (`ServerDiscovery`, a `ServerFinder`; ADR 0018):
  reads the settings file the address's domain publishes, over verified
  HTTPS, and tries the usual host names. Only that domain is contacted; no
  address, login or password is sent.
- **Unsubscribing** (`UnsubscribeClient`, an `Unsubscriber`; ADR 0020):
  the one-click request of RFC 8058 to the host a newsletter names. Only
  `https` on port 443 of a named public host, no login in the address, no
  cookies, no redirects, 15 seconds at most.
- **Nesting guard:** imap-proto parses parenthesised lists recursively,
  so every byte received passes a small lexer first (`imap/depth.rs`). A
  response nested deeper than 40 levels is refused (`Protocol`) and the
  session closes, instead of the stack overflowing. Real mail needs about
  36 for 32 MIME levels.
- **Timeouts are for silence:** an IMAP command fails when no byte moves
  for `command_timeout`; SMTP applies it per 64 KiB piece of the body.
  Long transfers over slow links keep going.

**May depend on:** `pulse-core`, `async-imap`, `mail-send`, `rustls`,
`tokio-rustls`, `rustls-platform-verifier`, `tokio`, `reqwest` and
`html5ever` (finding servers, unsubscribing). **Must not:** depend
on other adapter crates, keep or log server replies, addresses, folder
names or credentials. Errors carry fixed text only. The `log` dependency
exists to cap `log`'s level at compile time: async-imap traces every
command, passwords included.

**Known limits:**
- `mail-send` builds the SMTP `AUTH` line, and `async-imap` the `LOGIN`
  command, in plain `String`s that are not zeroized.
- SMTP reply text is kept in `SendOutcome` (shown to the user, stored as
  the outbox job's error in the encrypted database). It may contain
  addresses.
- Folder names stay in modified UTF-7, as `SELECT` needs them.

**Test:** `cargo test -p pulse-email` (scripted IMAP and SMTP servers on
127.0.0.1, self-signed certificates from `rcgen`). Against GreenMail in
Docker: `cargo xtask test-integration`.
