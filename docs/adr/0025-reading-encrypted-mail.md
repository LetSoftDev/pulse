# 0025. Reading encrypted mail

Status: accepted, 2026-12-26. Builds on [0024](0024-openpgp.md).

## Context

The second step of end-to-end encryption (technical specification §08): the
user makes a key, and Pulse reads mail encrypted for it. Sending comes next, so
this step fixes what the rest builds on: where a message is decrypted, what is
stored, whose key a signature is checked with, and what the user is told.

## Decision

- **Decrypted before it is parsed.** `MailReader` (core) stands between the
  sync engine and the MIME codec. It finds the encrypted part, has `OpenPgp`
  decrypt it and has the content parsed like any mail
  (`MimeCodec::parse_content`). Sanitizing, limits, quotes, files and search
  need no second path.
- **Inside and outside are never joined as bytes.** Whoever carries the message
  can write anything around the encrypted part. The content is parsed by
  itself; the sender, the addressees, the date and the ids are taken from the
  parsed outside, and what the message says from the inside
  (`IncomingMessage::with_content`). The key a signature is checked with is
  that of the sender shown. `crates/e2e-tests/tests/hostile_envelope.rs` holds
  the attacks.
- **Later downloads must match.** The SHA-256 of the decrypted content is
  stored (`messages.content_digest`); a file is taken only from the same
  content. *Decrypt* accepts only a message with the stored sender and
  Message-ID. Otherwise a server could put somebody else's text or file into a
  message the user takes for signed.
- **What is recognised:** PGP/MIME (RFC 3156), `multipart/encrypted` with
  `protocol="application/pgp-encrypted"`. Encrypted text pasted into a plain
  message is shown as it is.
- **The decrypted text is stored** in the same encrypted database as other
  mail, so search and scrolling work. Files stay on the server, encrypted; the
  whole message is fetched and decrypted when one is opened. *Save original*
  gives the encrypted message as it came.
- **One state per message** (`messages.encryption`): not read (`no_key`,
  `not_loaded`, `damaged`), or read (`unsigned`, `signed`, `unknown_signer`,
  `bad_signature`). Nothing of a message that fails its check is shown.
- **Off until the user makes a key** for the account. Without one, Pulse looks
  neither into encrypted mail nor at the keys other people send; it only says
  that a message is encrypted. There is no way to switch it off again but
  removing the account: old mail would become unreadable.
- **The secret key is in the keychain** (`pulse-openpgp-<account>`), written
  before the row about its public half: a crash in between leaves a key nobody
  has seen, not a key that reads nothing. Removing the account and wiping the
  data delete it.
- **Other people's keys come from `Autocrypt` headers.** The first key seen
  for an address stays. A different one that comes later is not taken over
  silently; what to do about it is in ADR 0028. A header must name the
  sender, and nobody can bring a key for the user's own address.
- **The words say what was checked:** "signed with this sender's known key",
  never "verified". That needs people to compare fingerprints.
- **The text does not leave by accident.** Notifications never show it. A reply
  carries no quote and takes its subject from the new text (an encrypted one only
  quotes what its reader signed, ADR 0029). Forwarding needs
  `SendRequest::reveals_encrypted`, which the user sets with a switch. The
  composer says that the answer goes out in the clear.
- **The copy of the key is the Pulse export** (ADR 0013), not a file of its
  own: one passphrase, one format, one place to restore from.

## Alternatives

- **Rebuilding one plain message from the outer header and the decrypted
  content:** the first version did. Two parsers never agree on where a header
  ends, so unprotected text got in front of the protected, and a hidden `From`
  changed the sender after the signature was checked.
- **Storing the encrypted message and decrypting on each view:** no search,
  slow scrolling, and the database is encrypted anyway.
- **Exporting the key as `.asc`:** a second file with a second passphrase for
  the user to keep. Moving to other programs can come with the fourth step.
- **Trusting the newest key:** whoever can send mail in someone's name could
  replace their key.

## Consequences

- A message over 2 MiB arrives without its content; the user presses *Decrypt*.
  Over 32 MiB it is not read at all.
- Migration 0018 marks encrypted mail that is already stored as not read (no key,
  or not loaded if it came without its body) and drops its two envelope parts from the files.
- A subject that stands only outside is shown, though nobody signed it: mail
  programs that do not hide the subject leave it there.
- Mail read before the sender's key was known keeps "unknown key".
- Of a message in several folders the first copy is decrypted. If a mailing
  list rewrote that one's sender, it is refused though another would do.
- Signatures of a signed message inside an encrypted one, and messages that
  Exchange rewrote, are not recognised.
- A valid signature does not show whom the message was written to when the
  sender's program leaves that out. Where it does not, ADR 0029 has it checked.
