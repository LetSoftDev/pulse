# 0029. A signature counts only where it was made for

Status: accepted, 2026-12-26. Builds on [0025](0025-reading-encrypted-mail.md),
[0027](0027-sending-encrypted-mail.md) and [0028](0028-trusting-keys.md).

## Context

The fifth step of end-to-end encryption: attacks. Encryption and signature were
sound, but only for the text. The date, the addressees and the thread stand
outside, where whoever carries the mail can write. Going through the known
attacks on encrypted mail showed four ways to use that.

## Decision

- **An old message sent again has a bad signature.** The date in the signature
  and the `Date` of the message may be a day apart, not more. Otherwise a server
  could bring last year's "yes" as today's answer.
- **So has one put into another message.** The sender, the readers (`To` and `Cc`
  together), `In-Reply-To` and the first of `References`, by which a thread is
  filed, must be outside as the inside says (`ProtectedHeader::fits`). This finds
  a signed text that its reader passed on in the author's name, a reader somebody
  added, and an answer moved into another thread.
- **What the inside does not say** counts as "there was none" only if the sender's
  program says that it wrote the whole header: with `HP-Outer`, which lists what
  stands outside (and so names the sender), or with the parameter `hp` (RFC 9788). Pulse writes both.
  Otherwise it says nothing.
- **What counts is the header that is shown,** the stored one. *Decrypt* fetches
  the message again, and a server could send the real one just then
  (`MailReader::read_again`).
- **Both are `BadSignature`,** the state for a signature "made for someone else".
  The text is shown, with a red line that it does not fit this message. Of the
  states only `Signed` is ever lowered: the others claim nothing.
- **An answer repeats the text and the subject of an encrypted message only to
  those it was written to** (`Message::quotable`), encrypted answers included.
  Somebody who caught a message to the user can send it on as their own, or add
  themselves to its readers. They cannot read it, but the user's encrypted answer
  would have quoted it to them. So the signature must be right, and either the
  readers stand inside or the user is the only one.
- **A message in the clear says so in a chat whose lock is closed,** the user's own
  ones included: anybody can write in the user's name, too. It is the easiest
  forgery there, and the closed lock beside it would vouch for it.
- **Copies of a key are put together** (`PublicKey::merged`), not exchanged. What
  the owner said in any copy holds, so nobody can leave out that a part of the
  key was revoked. Nothing around the keys and signatures is protected, so keys are
  told apart by their fingerprints and signatures by their values, and what
  nobody signed is dropped (`unsigned.rs`). A merged key may have 256 KB.

## Alternatives

- **Showing the header from inside instead of comparing** (RFC 9788): the chat
  would then be filed by what only the reader's key can open, and mail that was
  not decrypted yet would move once it is. Many programs write no such header.
- **A state of its own for "signed, but not for this":** another line for the user
  to tell apart, and what to do about it is the same.
- **Comparing the Message-ID:** some providers write their own over it, and every
  message through them would be called forged.
- **Refusing to show such a message:** a wrong clock at the sender would lose mail.

## Consequences

- A message signed long before it was sent (written offline, sent two days later
  with a new date) has a bad signature.
- A server can still send a message again within a day, and move one inside its
  chat by as much. If the sender's program writes no header inside, the readers
  and the thread are not checked; if it writes one without saying that it is
  whole, what is missing there is not.
- A program that puts `To` inside but leaves `Cc` out would make every message with
  a `Cc` look forged. None is known to do so; to be tried with Thunderbird and
  Proton.
- A sender who hides the date (another one outside, more than a day off, named in
  `HP-Outer`) looks forged, too.
- No quote goes into an encrypted answer to a message without a right signature,
  nor to one to several people whose program does not write them inside.
- Messages stored before this change keep the state they had, but are not quoted.
- What is known and left is in `docs/encryption-threats.md`.
