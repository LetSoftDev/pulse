# 0027. Sending encrypted mail

Status: accepted, 2026-12-26. Builds on [0024](0024-openpgp.md) and
[0025](0025-reading-encrypted-mail.md).

## Context

The third step of end-to-end encryption (technical specification §08): what the
user writes goes out encrypted. This step decides who chooses that and for how
long, what happens when it is not possible, and what mail providers still see.

## Decision

- **A lock per chat** (`conversations.lock`). The user's choice stands until the
  user changes it. Without one, the first encrypted message, received or sent,
  closes it: the store writes that down with the message, in one transaction.
  Until then it is closed if everybody in the chat asks for encryption
  (`prefer-encrypt=mutual`), whatever becomes of their keys (ADR 0028). An
  account without a key of its own closes nothing; making the key closes the chats that hold encrypted mail.
- **A closed lock outlives what closed it.** Deleting the messages does not open
  it, and deleting the chat leaves it behind as a pending choice (ADR 0013) for
  the next chat with the same people. Nor does a lost key: after an import
  without it, a closed lock holds mail back until the user opens it.
- **Pulse never opens the lock.** Closed, with somebody whose key is missing,
  nothing goes out and the composer says why. Only the user opens it, after a
  question. The rules are in one place, `rules/lock.rs`.
- **What was shown is what is sent.** The UI says with
  `SendRequest::encrypted` what the user saw. The core looks at the lock again:
  a message in the clear is refused if the lock closed meanwhile, an encrypted
  one if a key went missing. The user reads why (`EncryptionError`), and the lock
  on the screen is read again. *Send* waits until the lock is known.
- **`MailWriter` (core) is the counterpart of `MailReader`.** It has the codec
  write the content (`MimeCodec::build_content`), `OpenPgp` sign and encrypt it,
  and the codec put it into an envelope (`build_encrypted`): PGP/MIME, RFC 3156.
  It then reads the result with the user's own key. What cannot be read back as
  signed is not sent, and what was read is the copy the chat shows.
- **The envelope says as little as mail allows:** sender, addressees, date, the
  ids of the thread, and the subject `[...]`. The subject, the text, the names
  and types of files are inside (RFC 9788 header protection, with the older
  `protected-headers="v1"` for the programs that know only that).
- **A message for later is signed as of its time,** with keys that are valid
  then. Its date and its signature agree, and neither tells when it was written.
  Stopped and sent again, it waits for that time again.
- ***Try again* looks at the lock too.** A message in the clear that failed is
  not sent again once the lock is closed. One that is already on its way or
  scheduled goes out as the user saw it when they sent it.
- **Taking a message back stops it first,** then reads its files. If those
  cannot be decrypted, it stays in the chat as not sent. An encrypted message
  that comes back closes the lock, even if the user opened it since.
- **Every message of the account brings the user's public key** in an
  `Autocrypt` header once encryption is on, also mail in the clear: that is how
  others get it. The header does not ask for encryption.
- **No hidden copies in encrypted mail.** The message names the keys it is for.
- **Forwarding an encrypted message stays encrypted** where the new reader has a
  key. Otherwise it needs the switch of ADR 0025.

## Alternatives

- **Falling back to clear text when a key is missing:** what most mail programs
  did, and how secrets got out.
- **A lock per message:** one forgotten click sends an answer in the clear.
- **Asking for encryption in the header:** others would then encrypt everything,
  and the user could not read it on a phone or in webmail, where Pulse is not.
- **Working the lock out from the stored messages each time:** it needs no
  column, but the lock opens by itself once the last encrypted message is gone.
- **Separate messages for hidden copies:** several sends for one message, each
  with an outcome of its own. It can come when somebody misses it.
- **Encrypting when the outbox sends, not when the user does:** a scheduled
  message would notice a key that changed, but it would also fail hours later
  with nobody there.

## Consequences

- The first key seen for a person stays. If they lose it, mail goes to a key
  they cannot use until the user accepts the new one (ADR 0028).
- A chat with an encrypted message from somebody whose key never came has a
  closed lock that holds everything back. It takes one question to open. Anybody
  can cause that by sending something encrypted.
- The address of a deleted chat stays in the database if its lock was closed,
  until the account is removed.
- The user needs their key in the keychain to send. If the keychain refuses it,
  the message is not sent.
- Mail providers see who writes to whom, when, how much, and that it is
  encrypted.
- An encrypted message is about a third larger than its content; what exceeds
  the limit of the parser (32 MiB) is refused before it is sent,
  with the advice to try smaller files.
- Migration 0019 adds the lock and the wish of each peer for encryption, and
  closes the chats that already hold encrypted mail. Exports keep the lock.
