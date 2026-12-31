# Pulse

Pulse is a local-first messenger on top of the email you already have.
Conversations with people look like chats; the other side can answer from
any ordinary mail client. Your mail, contacts, passwords and keys stay on
your device and with your mail provider — Pulse has no server that sees them.

> **Status:** pre-alpha, macOS only. The Personal client works end to end:
> it adds accounts, syncs and sends mail, searches, and shows notifications.
> There are no signed releases yet, and it has been tested against test
> servers more than against real mailboxes. Don't rely on it for daily use.

## What works

- Any mail account over IMAP and SMTP with a password or an app password;
  Pulse finds the servers. Signing in to Gmail and Outlook in the browser
  needs a build with registered OAuth client ids.
- Chats with people, threads with several people, and newsletters, each in
  its own list. Replies, forwards, files, photos, drafts and Bcc.
- Sending that survives a lost connection, and never sends twice on its own.
- Offline full-text search over everything on your Mac.
- Read marks and deletions follow your mailbox, both ways.
- Export and import of your settings, contacts, templates and drafts, and deleting
  everything.

End-to-end encryption (OpenPGP) is experimental: it is off until you turn it on
in Settings, and nobody independent has audited it yet. Other platforms and the
mobile apps come later.

## The data boundary

Letsoft, the company behind Pulse, never receives mail content, names,
addresses, contacts, passwords, OAuth tokens, keys or company data. The
personal client works without any Letsoft server: it connects to your mail
servers, to your provider's sign-in page and, when you unsubscribe from a
newsletter, to the address it names. Tests check which code may use the
network. All local data is encrypted (SQLCipher for the database,
XChaCha20-Poly1305 for files); the key, passwords and tokens are kept in the
macOS Keychain. Logs stay on your Mac and hold no mail. See
[`docs/architecture.md`](docs/architecture.md),
[`docs/threat-model.md`](docs/threat-model.md) and the
[architecture decision records](docs/adr/README.md).

## Building

You need Rust 1.100.1 (pinned) and a C compiler (SQLCipher is compiled
from source). `rustup` installs the pinned toolchain by itself;
[ADR 0006](docs/adr/0006-toolchain-and-mail-parser-1.md) says when it moves.
On macOS that is all: SQLCipher uses Apple CommonCrypto. On Linux also
install the OpenSSL development package (`sudo apt install libssl-dev
pkg-config` or `sudo dnf install openssl-devel`).

```sh
cargo build --workspace
cargo test --workspace
cargo xtask ci          # everything CI runs (needs `cargo install --locked cargo-deny`)
```

On macOS, build and start the app (signed for this Mac only):

```sh
cargo xtask bundle
open target/bundle/Pulse.app
```

[`apps/client/README.md`](apps/client/README.md) says how to run it with a
data folder of its own.

## Repository layout

| Path | What it is |
|---|---|
| `crates/core` | Domain model, rules, ports (traits), services. No I/O. |
| `crates/crypto` | Key hierarchy and authenticated encryption. |
| `crates/storage` | Encrypted SQLite (SQLCipher) store and encrypted blob files. |
| `crates/search` | Full-text search over the encrypted store. |
| `crates/email-engine` | IMAP, SMTP and finding mail servers. |
| `crates/mime-parser` | Reading and writing messages; making HTML safe. |
| `crates/authentication` | The keychain and OAuth sign-in. |
| `crates/openpgp` | Encrypted and signed mail (OpenPGP); experimental. |
| `crates/notifications` | macOS notifications. |
| `crates/contacts` | Names and photos from macOS Contacts, read only. |
| `crates/device-owner` | Touch ID or the Mac's password, for the app lock. |
| `crates/sync-engine` | Background sync and the outbox. |
| `crates/runtime` | Wires the parts together and runs them. |
| `crates/e2e-tests` | Tests of all of it against a real mail server. |
| `apps/ui` | Screens, components, texts (English and Russian). |
| `apps/client` | The desktop app, `pulse`. |
| `xtask` | `cargo xtask` chores. |
| `docs` | Architecture, decisions (ADR), threat model, engineering rules. |

## Contributing

Read [`CONTRIBUTING.md`](CONTRIBUTING.md) and the binding
[engineering rules](docs/ENGINEERING.md). Security issues: see
[`SECURITY.md`](SECURITY.md).

## License

The open-source parts of Pulse are licensed under the
[Mozilla Public License 2.0](LICENSE) (preliminary choice, pending legal
review). Pulse is developed as **open core**: commercial modules live in
separate repositories. The Pulse name and logo are trademarks and are not
covered by the code license.
