# 0017. Photos in the chat

Status: accepted, 2026-12-23.

## Context

The design (P13) shows photos inside bubbles. Pulse stores no attachment
until the user asks for it, and the window is a web view: whatever picture
it is given, WebKit decodes.

## Decision

- Photos (JPEG, PNG, GIF, WebP, up to 15 MiB) of the messages on screen are
  downloaded without asking, from the user's own mail server. The sender
  learns nothing. They live in the attachment cache under the user's limit.
- `MimeCodec::photo_preview` decodes the file in Rust (the `image` crate, no
  `unsafe` of ours) under a memory limit, turns it upright, makes it at most
  800 pixels and encodes it anew. Only that copy reaches the web view, as a
  `data:` URL. Metadata (place, author) and colour profiles are dropped.
- Previews are kept in memory only (the last 200, at most 64 MiB); nothing
  new is stored. One photo is drawn at a time.
- What cannot be drawn (HEIC, damaged, too large) stays a file card. If the
  server cannot be reached or refuses the sign-in, it is left alone and the photos are asked for again when the
  conversation next changes.
- The files of one message are taken from one fetch, for forwards too.

## Consequences

- Opening a chat with photos uses the network and may push older downloads
  out of the cache; they download again when opened.
- Animated GIFs stand still; wide-gamut photos look slightly duller than the
  file itself, which *Open* shows.
