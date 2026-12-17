# Pulse

Pulse is a local-first messenger on top of the email you already have.
Conversations with people look like chats; the other side can answer from
any ordinary mail client. Your mail, contacts, passwords and keys stay on
your device and with your mail provider — Pulse has no server that sees them.

> **Status:** pre-alpha. Milestone 1 of the MVP (domain core, encryption,
> encrypted storage, search) is in place; mail sync and the desktop app come
> in milestones 2 and 3. Nothing here is ready for daily use yet.

## The data boundary

Letsoft, the company behind Pulse, never receives mail content, names,
addresses, contacts, passwords, OAuth tokens, keys or company data. The
personal client works without any Letsoft server. Pulse is designed so that
all local data is encrypted (SQLCipher for the database, XChaCha20-Poly1305
for files) with keys kept in the operating system's keychain. The encrypted
storage exists; keychain integration arrives with milestone 2. See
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

## Repository layout

| Path | What it is |
|---|---|
| `crates/core` | Domain model, rules, ports (traits), services. No I/O. |
| `crates/crypto` | Key hierarchy and authenticated encryption. |
| `crates/storage` | Encrypted SQLite (SQLCipher) store and encrypted blob files. |
| `crates/search` | Full-text search over the encrypted store. |
| `xtask` | `cargo xtask` chores. |
| `docs` | Architecture, decisions (ADR), threat model, engineering rules. |

More crates (mail transport, sync, the desktop app) arrive in the next
milestones.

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
