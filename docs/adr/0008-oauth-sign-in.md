# 0008. OAuth sign-in: PKCE in the system browser, loopback redirect, build-time client ids

- Status: Accepted
- Date: 2026-12-18

## Context

Gmail and Outlook require OAuth 2.0 for IMAP/SMTP unless the user creates
an app password. Pulse is a native app with no server of its own
(`ENGINEERING.md` §2): it cannot keep a client secret, and nothing may
pass through Letsoft.

## Decision

- **Authorization code with PKCE (S256) in the system browser** (RFC 8252):
  the user signs in on the provider's own page; Pulse never sees the
  password. No embedded web view (providers block them and users cannot
  check the address bar).
- **Loopback redirect** `http://127.0.0.1:<random port>/` (RFC 8252 §7.3).
  The listener binds only the loopback interface, reads connections
  concurrently, checks `state` first (a mismatch gets a 400 and the wait
  goes on), answers other paths with 404, bounds each request (8 KiB,
  5 s) and the whole wait (5 min).
- **LetSoft registers the clients; their values are build-time**
  (`PULSE_GOOGLE_CLIENT_ID`, `PULSE_MICROSOFT_CLIENT_ID`; `option_env!`),
  never in the repository. A build without them offers password and
  app-password sign-in only (`Authenticator::supports` is false).
  Google's "Desktop app" clients also need a client secret at the token
  endpoint; Google documents it as not confidential for installed apps.
  `PULSE_GOOGLE_CLIENT_SECRET` is an optional build-time value, never
  logged; without it Gmail uses an app password. Outlook is a public
  client with no secret.
- **Tokens:** one keychain item per account holds the refresh token, the
  access token and its expiry (`pulse-oauth-v1`). `CredentialService`
  refreshes five minutes before expiry and once more after a server
  refuses a token, one refresh at a time per account; a refused refresh
  token (`invalid_grant`) asks the user to sign in again. Token-endpoint
  trouble (5xx, `temporarily_unavailable`) is transient.
- **Scopes:** Gmail `https://mail.google.com/` with `access_type=offline`
  and `prompt=consent`; Outlook `IMAP.AccessAsUser.All`, `SMTP.Send` and
  `offline_access`.

## Google's client secret and the specification (2026-12-24)

TZ §07 says not to embed provider secrets in the client, and AC-05 asks for
a build without secrets. Google's "Desktop app" client has a value called
`client_secret` that ships in the binary. The project owner decided to keep
it and to make the specification precise, because it is the simplest for
users (one button) and for contributors (no extra code):

- It is not confidential: anyone can read it out of any desktop app. PKCE
  protects the code exchange, and the secret alone opens no mailbox.
- It stays a build-time value, never in the repository or the log.

Rejected: app passwords only (hard for users: two-step verification and a
password made on Google's site); a secret kept on a Letsoft server (tokens
would pass through Letsoft, which TZ §04 forbids); another Google client type
with a custom URL scheme: the "iOS" type, which Google lets macOS apps use,
has no secret but needs a signed bundle and more code for the same
protection.

To try once the client is registered: Google's guide for native apps
(read 2026-12-24) lists `client_secret` as optional for this client type. If
sign-in and refresh work without it, leave it out of the build; Pulse then
has to offer browser sign-in with the client id alone (`providers.rs`).

## Registration notes (for whoever builds release binaries)

- Google Cloud console: OAuth client type "Desktop app"; the Gmail scope
  is restricted and needs Google's verification before public release.
  Until then (read 2026-12-24): a warning before consent, at most 100 users
  in total, and in the "Testing" status a new sign-in every 7 days. Google
  asks apps with restricted scopes for a yearly security assessment (CASA);
  its Gmail page ties that to data stored on or sent through servers, which
  Pulse does not do. No page says outright that a device-only app is exempt:
  ask Google when applying.
- Microsoft Entra: platform "Mobile and desktop applications", redirect URI
  `http://127.0.0.1` (the port is not part of the match for loopback
  URIs), "Allow public client flows" on, delegated permissions
  `IMAP.AccessAsUser.All`, `SMTP.Send`, `offline_access`.

## Consequences

- Release builds need the client ids in their environment; contributors'
  builds work without them.
- Anyone can extract the client id (and Google's secret) from a binary;
  that is inherent to native apps and why PKCE, not the secret, protects
  the code exchange.
- The redirect page is plain text; the browser tab stays open until the
  user closes it.
- Removing an account deletes its tokens from the keychain and does **not**
  revoke them at the provider: Google withdraws the permission for the whole
  app, so Pulse on the user's other computer would be signed out too. The
  user can withdraw it on the provider's account page.
- The browser is opened through AppKit (`webbrowser`), not `/usr/bin/open`:
  the URL holds the address, and arguments of a running program are visible
  to every user of the Mac.
