# pulse-mime

The MIME codec of Pulse (crate directory `crates/mime-parser`, package
`pulse-mime`). It implements `pulse_core::ports::MimeCodec`: it parses
received mail into `IncomingMessage` and builds outgoing mail.

May depend on: `pulse-core`, `mail-parser`, `mail-builder`. Must not: do
I/O, depend on other adapter crates, or log mail content.

Test: `cargo test -p pulse-mime`.
