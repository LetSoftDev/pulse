# pulse-mime

The MIME codec of Pulse (spec §3, §5). The crate directory is
`crates/mime-parser`; the package is `pulse-mime`. `MailCodec` implements
`pulse_core::ports::MimeCodec`:

- `parse` — raw mail → `IncomingMessage`: decoded headers and addresses
  (RFC 2047), bodies in any charset `encoding_rs` knows (`mail-parser`'s
  `full_encoding`: KOI8-R, Windows-1251, ISO-8859-5, CP866, x-mac-cyrillic,
  Shift_JIS, GBK, Big5, EUC-KR, …), the plain text (from `text/plain`,
  else converted from the HTML), the new text split from a trailing quote
  (in text: `>` lines with their "On … wrote:" line, Outlook header blocks
  and separators; in HTML-only mail: the markup Gmail, Apple Mail,
  Thunderbird and Outlook put around the quote, in `class`, `id`, `type`
  or `style` values, or a trailing `<blockquote>` right after an "On …
  wrote:" line; when in doubt, nothing is split; forwards, by subject or by their "Forwarded message"
  line, are never split), the HTML (without its `data:` images; HTML over
  2 MiB is not kept and `html_omitted` is set, so the UI offers the
  original .eml), attachments with IMAP part numbers and
  safe file names (inline photos included; images the HTML shows through
  `cid:` are left to the HTML), and the list headers the kind rules read. A missing Message-ID
  stays `None`: the core derives the fallback id.
- `encrypted_content`, `parse_content` — PGP/MIME (RFC 3156, ADR 0025): the
  encrypted part of a message (`src/encrypted.rs`), and what a decrypted one
  says, read by itself: never join it with the message around it. An encrypted
  message parsed as it is has no text and no files, and says that it is encrypted.
  `parse` also reads the key of an `Autocrypt` header that names the sender
  (`src/autocrypt.rs`).
- `build_content`, `build_encrypted` — the way back (ADR 0027,
  `src/protected.rs`): what is to be encrypted, with the real headers inside,
  and the message around the encrypted part, whose subject is `[...]`.
- Reactions (ADR 0038, `src/reaction.rs`): `parse` and `parse_content` tell an
  emoji put on a message, in Gmail's form and in that of RFC 9078, from other
  mail: with a text or a file beside it, it is an ordinary message. `build` and
  `build_content` write both forms.
- `attachment_content` — the decoded bytes of one part, by part number.
- `decode_part` — the decoded bytes of one part fetched on its own, from
  its Content-Transfer-Encoding (`decode_transfer`; an encoding other than
  RFC 2045's five comes back as it is).
- `clean_html` — a message's stored HTML made safe to show in "Show
  original" (ADR 0014, `src/sanitize.rs`): built within the budget below,
  then cleaned by `ammonia` with an allow-list. No scripts, handlers,
  forms, frames, stylesheets, `id` or `class`; `style` keeps only CSS
  properties that cannot load anything; links only to `http`, `https`
  and `mailto` (with `rel="noopener noreferrer"`); images (`img src` and
  table `background`) only from `http` and `https`, and only when the
  user allowed remote images, otherwise removed and counted; tiny and
  hidden ones are trackers (`src/trackers.rs`): never kept, counted; `cid:`
  images as `data:` URLs of the pictures given (`src/image_urls.rs`),
  otherwise removed and counted apart. HTML too complex for the budget
  is refused (`Validation`).
- `embedded_images` — the pictures of a raw message that its HTML shows
  through `cid:` (`src/embedded.rs`): PNG, JPEG, GIF and WebP by their
  first bytes, at most `MAX_EMBEDDED_BYTES` and `MAX_EMBEDDED_IMAGES`.
- `unsubscribe_headers` — what `List-Unsubscribe` and
  `List-Unsubscribe-Post` offer (`src/unsubscribe.rs`): the `https`
  addresses as written, at most `MAX_UNSUBSCRIBE_LINKS`; the hosts are
  checked by `pulse-email`.
- `photo_preview` — a small copy of a photo for the chat (ADR 0017,
  `src/photo.rs`): decoded by `image` within `MAX_PHOTO_PIXEL_BYTES`,
  turned upright, at most `PREVIEW_EDGE` pixels, encoded anew, so nothing
  but pixels leaves the crate.
- `read_invitation` — the meeting in a calendar file (ADR 0035,
  `src/calendar/`): one meeting, with the dates of it that differ, and the file for
  the calendar app, written anew from a list of properties. What is not certain is `None`,
  so the file stays a file.
- `build` — `OutgoingMessage` → MIME with `mail-builder`: the typed text,
  then the quote of a reply ("On <date>, <sender> wrote:" and `> ` lines)
  or the header block of a forward; attachments with safe names and
  checked MIME types. The local copy of a sent message is these bytes
  parsed back.

Every function is CPU work on untrusted input: async callers run the codec
through `spawn_blocking`. Hostile input is bounded:

- **Structure.** `mail-parser` 1.x parses without recursion, so no
  nesting can overflow the stack, and within limits set in one place,
  `src/parser.rs`: 32 nested containers, 2,000 parts, 10,000 header
  fields, 512 KiB per header block, 50,000 header values. What lies past a
  limit stays in one unparsed part, which is not listed as an attachment;
  the rest of the message reads. Base64 or quoted-printable attached
  messages are not parsed: an attached message is one attachment. Messages
  over `MAX_MESSAGE_BYTES` (32 MiB) are refused with `MimeError::TooLarge`
  (`Protocol`). It is permanent: the sync engine must store a placeholder
  and move on, not retry. `tests/limits.rs` checks every known hostile
  construction (ADR 0006).
- **HTML.** Ingest never runs an HTML parser: the text comes from
  `mail-parser`'s converter and the quote from one pass over the tags,
  both linear in the input, with text never longer than the HTML. A
  tree-building parser takes time in the square of the nesting, which
  stray end tags, comments, attribute values and scripts hide from any
  cheap check. HTML over 2 MiB without its `data:` URLs is not stored
  (`html_omitted`); the UI offers "Save original (.eml)".
- **HTML for display** ("Show original", ADR 0014) is parsed once with
  `html5ever` (a fragment in a `<div>`, as `ammonia` parses) into Pulse's
  own arena tree (`src/html_tree.rs`), through a sink that charges a
  budget as it builds (`src/html_sink.rs`, `src/html_budget.rs`):
  `MAX_HTML_ELEMENTS` elements (the tree builder's copies of open
  formatting elements included), `MAX_HTML_MARKUP_BYTES` of names and
  attributes, `MAX_HTML_TREE_WORK` units of attribute merging, adoption
  moves and the comparisons `ammonia`'s own parse will make
  (`src/html_reparse.rs`), and `MAX_HTML_PARSE_TIME`, checked every 256
  bytes. Within budget the tree is written back out, well-formed and
  bounded (`src/html_write.rs`); past it the HTML is refused as too
  complex. Comments and `<template>` contents are dropped. The hostile
  cases are in-crate tests (`src/html_hostile.rs`).
- **Text.** The stored text body and quote together are cut to
  `MAX_BODY_TEXT_BYTES` (1 MiB) at a character boundary, from the end, and
  the cut one ends with `BODY_CUT_MARKER`, which the UI replaces with a
  localized notice. Text parts past the structure limits are dropped, not
  read as raw MIME.

May depend on: `pulse-core`, `mail-parser`, `mail-builder`, `base64`,
`percent-encoding`, `jiff` (time zones of invitations), `ammonia` and
`html5ever` (the last two pinned;
`html5ever` is the version `ammonia` uses, which `cargo test -p xtask`
checks in `Cargo.lock`). Must not: do I/O (but for the system's
time zone database, which `jiff` reads), depend on other adapter
crates, or log mail content.

Known limits:

- The attribution line of a reply's quote is always English ("On <date>,
  <sender> wrote:"), and its date is in UTC: the core has no locale or time
  zone yet.
- A forward carries the original's text, not its attachments.
- File names lose zero-width joiners with every other invisible character,
  so a few Persian and Indic names and emoji sequences look slightly
  different.
- `cid:` references are read from the raw HTML: one written with character
  references (`cid:a&#64;b`), or whose id has a quote, a bracket or a
  space, is not matched. The picture is then listed as a file, and *Show
  original* says it cannot show it.
- Text from HTML has no list bullets or indentation, and images lose
  their alt text; quotes found in HTML have no `> ` prefixes.
- An HTML quote is split only when it ends the message: replies written
  between quoted parts keep the whole text in the body.
- `mail-parser` 1.x follows RFC 8621, which does not count inline media
  shown in the body (a pasted photo) as an attachment. Pulse lists those
  parts anyway, except images the HTML shows through `cid:`.

Test: `cargo test -p pulse-mime` (the HTML time limit itself:
`cargo test --release -p pulse-mime -- --ignored`). Fixtures are synthetic
`.eml` and `.html` files in
`tests/fixtures/` using only `*.example` addresses; add one for every new
kind of mail the parser must handle.
