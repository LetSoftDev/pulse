# 0028. Whose key it is, and what happens when it changes

Status: accepted, 2026-12-26. Builds on [0024](0024-openpgp.md),
[0025](0025-reading-encrypted-mail.md) and
[0027](0027-sending-encrypted-mail.md).

## Context

The fourth step of end-to-end encryption (technical specification §08). Keys
come with mail, and anybody can write someone else's address into a message with
a key of their own. This step decides what Pulse does when a second key comes,
how the user finds out whose key it is, and how they replace their own.

## Decision

### Keys of other people

- **The first key is taken on its word, a second one never is.** A newer message
  with another usable key only *offers* it (`PeerKey::offered`). The key in use
  stays, and nothing goes out encrypted to this person until the user decides.
  The lock does not open meanwhile. Nor does anything else that becomes of a key
  (accepted, revoked, expired) open a lock that is closed because the person asks
  for encrypted mail.
- **Only a newer message raises the question.** Each key keeps the date of the
  message that first brought it, so old mail that is loaded later asks nothing. A
  date in the future counts as now. Later mail with the key in use does not move
  that date: a forged one could hide the owner's new key.
- **Only the user ends the question.** No mail takes it back or puts another key
  in its place: the user may be asking the person right now, and whoever has a
  stolen old key could keep sending it. Further keys wait behind it (up to 8 in
  all) and are asked about next, so a forged key does not hide the real one. What
  comes when 8 wait is asked about with the next message that brings it. Only the
  owner can withdraw an offered key, by revoking it; then only a file without the
  revocation could bring it back.
- **What the user decided against does not come back with mail,** neither the
  declined keys (the last 32) nor those that were replaced. Someone with two mail
  programs would otherwise raise the question with every message. A file brings
  it back: there the user asks for it.
- **An answer names the key the user saw** (`KeyDecision` holds its number). If
  another one came since, the answer is refused.
- **The owner's own changes to a key are taken over:** a later expiry, a new
  subkey, a revocation. Copies are put together (ADR 0029), so a revocation holds
  whatever copy comes later.
- **Comparing the numbers is a mark on one key.** The dialog shows both numbers,
  and the user says that they match. The mark changes nothing in what Pulse
  sends; it goes when another key is accepted.
- **A key can come from a file** (`.asc`). It has to name the person's address.
  If another key is known, the question is the same as with mail. A file that
  holds the key in use as well brings only a newer one.
- **A key from mail may have 64 KB,** one from a file 1 MB: reading a large one
  with every message costs time.

### Mail that waits

- **Before an encrypted message leaves the outbox, Pulse looks at whose keys it
  is for.** If somebody it goes to uses another key by now, has none that is
  valid, or has a question open, it stays as *Not sent* with the reason, and
  *Edit* writes it again. The keys are read from the message itself.

### The user's own key

- **Replacing makes a new key and revokes the old one,** which still reads old
  mail. All of them are one secret in the keychain, the newest first, so that
  removing an account, *Delete all data* and the export need no change. Which one
  signs is said by the database, not by the order.
- **Not while mail waits to be sent:** it brings the old public key along.
- **The public key can be saved as a file,** the revoked ones with it. That is
  the only way a revocation gets to others: `Autocrypt` has no place for it.

## Alternatives

- **Taking the newest key, as Autocrypt does:** one forged message would then
  redirect everything the user writes.
- **Trusting a new key that the old one signed:** whoever stole the old key can
  sign too.
- **Asking about every key, the first one included:** the user would learn to
  click the question away before it matters.
- **Key servers:** they learn whom the user writes with, and prove nothing about
  who a key belongs to.
- **Comparing by QR code:** Pulse runs on Macs only so far. It can come with a
  phone.

## Consequences

- Whoever controls the mail from the first message on can put their key in. Only
  comparing the numbers finds that out, and the texts say no more than that.
- Anybody can hold encrypted mail to a person back by sending a key in their
  name. Each forged key costs the user one click and does not come back.
- Someone who really changes their key has to be asked. Until then the user
  cannot write to them encrypted.
- A revocation or a later expiry in a message that is no newer than the one that
  first brought the key is not seen.
- Marks of comparison and keys loaded from files are not in the export: after an
  import keys come with mail again.
- A message signed with a key before it was accepted stays marked as signed by an
  unknown one, and so does the user's own old mail if it is read again after a
  replacement: only the key in use is known.
- If Pulse is killed between the keychain and the database while it replaces the
  key, the database still names the old one. It is revoked in the keychain by
  then, so encrypted mail is not sent until the user replaces the key again.
- A message that is being written while the key is replaced may still bring the
  old one along.
- A revoked key does not stop those who have not got the file from writing to it.
  Pulse still reads that mail.
- Migration 0020 adds the date, the mark and the declined keys, and a table for
  the offered ones.
