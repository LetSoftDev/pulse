# pulse-auth

Credentials for Pulse (spec §1 FR-01, §6; ADR 0008). The crate directory
is `crates/authentication`; the package is `pulse-auth`.

- `KeyringSecretStore` implements `pulse_core::ports::SecretStore` over
  the OS keychain (`keyring-core`; on macOS the login keychain). Items
  have the service `Pulse` and an opaque account name (`pulse-<uuid>`,
  `pulse-master-key`), never an address. Calls run on tokio's blocking
  pool.
- `OAuthAuthenticator` implements `pulse_core::ports::Authenticator`:
  OAuth 2.0 authorization code with PKCE in the system browser, a
  loopback redirect on `127.0.0.1`, and refresh-token exchange, for Gmail
  and Outlook (Task 6 of M2.2).

**May depend on:** `pulse-core`, `keyring-core` (+ its Apple store),
`oauth2`, `reqwest`, `rustls`, `rustls-platform-verifier`, `tokio`.
**Must not:** depend on other adapter crates, call any Letsoft server, or
put a secret, token, address or provider response into a log or an error.
Keyring errors can carry the secret's bytes: they are mapped, never
formatted.

**Build-time OAuth clients.** LetSoft registers the Google "Desktop app"
client and the Microsoft Entra app; release builds read their values with
`option_env!`. Set them in the build environment, never in the repository:

    # .env.example: copy the names, never commit values
    PULSE_GOOGLE_CLIENT_ID=
    PULSE_GOOGLE_CLIENT_SECRET=
    PULSE_MICROSOFT_CLIENT_ID=

- Google requires a secret for Desktop clients even with PKCE and
  documents it as not confidential (it ships inside the app). It is still
  never logged. Without both Google values, Gmail OAuth is unavailable and
  Gmail accounts use an app password.
- Microsoft is a public client: no secret.
- Without a client id, `supports(provider)` is false, OAuth sign-in
  reports "not configured", and password accounts still work.

**Test:** `cargo test -p pulse-auth` (keychain through `keyring-core`'s
mock; OAuth against a local token endpoint and a scripted browser). The
real login keychain: `cargo test -p pulse-auth real_keychain -- --ignored`
on macOS.
