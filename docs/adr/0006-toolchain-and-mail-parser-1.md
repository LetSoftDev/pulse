# 0006. Toolchain policy, and `mail-parser` 1.x for hostile MIME

- Status: Accepted
- Date: 2026-12-17

## Context

Pulse parses mail from anyone. A message built to nest thousands of levels
deep must not crash or stall the app: a crash aborts the whole process, and
the sync engine would hit the same message again at every start.

`mail-parser` 0.11.9, the last release that built with our toolchain (Rust
1.93), could not be made safe from outside:

- It builds attached messages as a tree and drops the tree recursively, so
  deep nesting overflows the stack. We guarded it with a pre-scan that
  counted `multipart/` and `message/` media types. Review found four ways
  past the scan (a media type spelled `message"/rfc822`, a transfer
  encoding written as an RFC 2047 word, `base64` in another header, and a
  later `= =` that confused the quoted-printable decoder). Each one aborts
  the process.
- It decodes a base64 or quoted-printable attached message, parses it
  again, and copies the rest of the decoded buffer into every nested
  message. Memory and time grow with the square of the size: 128 KiB of
  quoted-printable nesting took 600 MB.
- The alternative to predicting the parser was to run it on a thread whose
  stack grows with the input. Measuring the stack per input byte for each
  construction (up to 31 bytes of stack per input byte) needed the
  quadratic memory above, so even that bound could not be checked safely.

`mail-parser` 1.x (1.0.0, October 2026) is a rewrite: it parses
iteratively into flat vectors (no recursion, no recursive drop) and has
configurable limits for depth, parts, encoded nesting and headers. It needs
Rust 1.98.

## Decision

- **Toolchain.** `rust-toolchain.toml` pins Rust 1.100.1, the current
  stable release; the workspace `rust-version` is 1.100.
- **Toolchain policy.** The pin moves by a pull request of its own that
  changes only the toolchain and the mechanical fixes new lints ask for,
  with `cargo xtask ci` green. Reasons to move: a dependency we need
  requires it (as here), or a security fix in the compiler or standard
  library. Otherwise we follow stable at most once per quarter, so a
  contributor's `rustup` download stays rare. `rust-version` follows the
  pin: we test one toolchain and do not claim more.
- **Parser.** `pulse-mime` uses `mail-parser` 1.0.6 with `full_encoding`
  (Apache-2.0 OR MIT, in the `cargo deny` allowlist), configured in one
  place, `crates/mime-parser/src/parser.rs`:
  - messages over 32 MiB are refused (`MimeError::TooLarge`, permanent);
  - at most 32 nested containers and 2,000 parts; the content past a limit
    stays in one flagged part (`PartFlags::LIMIT_REACHED`), raw, MIME
    headers and boundaries included. That part is neither listed as an
    attachment nor read as body text: a text body nested deeper than 32
    levels, or after the 2,000th part, is dropped, and its message shows
    the text it has (or none);
  - transfer-encoded attached messages are not parsed
    (`max_encoded_nesting(0)`): Pulse shows an attached message as one
    attachment and never reads inside it;
  - at most 10,000 header fields, 512 KiB per header block and 50,000
    parsed header values.
- `tests/limits.rs` parses every construction that broke 0.11, and
  the wide ones (headers, addresses, parameters, parts), on the 2 MiB stack
  of a `spawn_blocking` thread and on an eighth of it, within a time bound.

## Alternatives considered

- **Patch 0.11.9** (vendor it, make the drop iterative and share decoded
  buffers): a fork of a parser we would have to maintain and audit, for a
  version upstream no longer develops.
- **Parse on a thread with a stack sized from the input, with a size cap**:
  turns a crash into a bounded cost, but the bound comes from
  measurements that change with the compiler and the parser, the quadratic
  memory stays, and a wrong measurement is still a crash.
- **Stay on 0.11 with a stricter pre-scan**: the scan has to predict every
  way the parser reads a header; the four bypasses showed it cannot.

## Consequences

- Nesting can no longer exhaust the stack, and memory and time are linear
  in the message: a 32 MiB message of any construction we know peaks at
  about 150 MB and 0.5 s (release build).
- `nesting.rs` and `MimeError::TooComplex` are gone. Nothing is refused for
  its structure any more; only size is refused.
- 1.x uses `unsafe` in its SIMD scanners and its UTF-8 module (0.11 had
  none). Our crates still forbid `unsafe`; the parser is a vetted
  dependency like SQLCipher, and every hostile input above runs through
  it in the tests.
- Contributors need Rust 1.100.1; `rustup` installs it from
  `rust-toolchain.toml`.
- 1.x follows RFC 8621 for body lists, which no longer counts an inline
  photo as an attachment. `pulse-mime` lists those itself (fixture
  `inline_photo.eml`), except images the HTML shows through `cid:`.
