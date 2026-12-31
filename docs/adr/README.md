# Architecture decision records

An ADR records one decision that shapes the code, the options we rejected,
and what follows from it, so that later contributors know *why* things are
the way they are.

## Index

- [0001. Ports and adapters with a facade for the UI](0001-ports-and-adapters.md)
- [0002. SQLCipher, the key hierarchy, and FTS5 inside the encrypted database](0002-sqlcipher-and-key-hierarchy.md)
- [0003. Conversations keyed by peer or thread root, never by subject](0003-conversation-keying.md)
- [0004. The outbox never automatically re-sends mail whose result is unknown](0004-outbox-and-uncertain-sends.md)
- [0005. Search folds `ё`/`е` and Greek accents through an indexed view](0005-search-folding.md)
- [0006. Toolchain policy, and `mail-parser` 1.x for hostile MIME](0006-toolchain-and-mail-parser-1.md)
- [0007. Mail transport: rustls with aws-lc-rs, and SMTP DATA written by Pulse](0007-mail-transport.md)
- [0008. OAuth sign-in: PKCE in the system browser, loopback redirect, build-time client ids](0008-oauth-sign-in.md)
- [0009. Drafts live in their own table, one per conversation](0009-drafts.md)
- [0010. Desktop notifications through macOS UserNotifications](0010-desktop-notifications.md)
- [0011. On-demand IMAP sessions: one lingering connection per account, run by the supervisor](0011-on-demand-sessions.md)
- [0012. Desktop client: a headless UI crate and a thin macOS binary](0012-desktop-client-crates.md)
- [0013. Export files: versioned JSON inside the `PLSP` passphrase envelope](0013-encrypted-export-files.md)
- [0014. Showing original HTML: a budgeted tree, `ammonia`, and a sandboxed frame](0014-showing-original-html.md)
- [0015. One `unsafe` file: the notification click delegate](0015-notification-click-delegate.md)
- [0016. Read marks follow the server both ways](0016-two-way-read-marks.md)
- [0017. Photos in the chat](0017-photo-previews.md)
- [0018. Finding the mail servers of an address](0018-finding-mail-servers.md)
- [0019. Mail deleted by another program leaves Pulse](0019-mail-deleted-elsewhere.md)
- [0020. Unsubscribing from newsletters](0020-unsubscribing.md)
- [0021. Reminders](0021-reminders.md)
- [0022. Sending later](0022-sending-later.md)
- [0023. Search filters and the Files tab](0023-search-filters-and-files.md)
- [0024. OpenPGP with rPGP](0024-openpgp.md)
- [0025. Reading encrypted mail](0025-reading-encrypted-mail.md)
- [0026. Themes and accents colour the whole app](0026-colour-themes.md)
- [0027. Sending encrypted mail](0027-sending-encrypted-mail.md)
- [0028. Whose key it is, and what happens when it changes](0028-trusting-keys.md)
- [0029. A signature counts only where it was made for](0029-signatures-that-fit.md)
- [0030. Pulse in the menu bar and at login](0030-menu-bar-and-login.md)
- [0031. The user's other addresses, and a signature](0031-own-addresses-and-signature.md)
- [0032. Buttons in notifications](0032-notification-buttons.md)
- [0033. Pulse as the default mail app](0033-default-mail-app.md)
- [0034. Blocking a sender](0034-blocking-a-sender.md)
- [0035. Meeting invitations](0035-meeting-invitations.md)
- [0036. One person with several addresses](0036-one-person-several-addresses.md)
- [0037. Names and photos from the address book](0037-names-from-the-address-book.md)
- [0038. Reactions to messages](0038-reactions.md)
- [0039. A known name on a new address](0039-known-names-on-new-addresses.md)
- [0040. Stars on messages](0040-stars.md)
- [0041. The app lock](0041-app-lock.md)

## When to write one

Write an ADR when a change adds or changes a dependency edge between
crates, an on-disk or wire format, a security property, or a rule that is
hard to reverse once users have data (`docs/ENGINEERING.md` §7).

## Status values

- **Proposed**: under discussion in a pull request.
- **Accepted**: in force.
- **Superseded by NNNN**: replaced by a later ADR. Keep the old file and
  link to the new one; do not delete or rewrite accepted ADRs.

## Template

Copy this into `docs/adr/NNNN-short-title.md`, using the next free number.
Keep the details that change with the code (exact rules, byte layouts,
flag lists) in rustdoc and link to it; the ADR holds the decision and its
reasons.

```markdown
# NNNN. Title stating the decision

- Status: Proposed
- Date: YYYY-MM-DD

## Context

What problem or force makes a decision necessary.

## Decision

What we do, in a few bullets. Link to the code that implements it.

## Alternatives considered

- **Option**: why it was rejected.

## Consequences

What becomes easier, what becomes harder, and what follow-up work this
creates.
```
