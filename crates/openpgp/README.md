# pulse-openpgp

Encrypted and signed mail in the OpenPGP format (technical specification §08).
rPGP (`pgp`) does the cryptography and reads the format; this crate decides
what is good enough to be used. `PgpEngine` (`src/port.rs`) implements the
`OpenPgp` port of `pulse-core` and runs the work on blocking threads.

- **Own key** (`SecretKey`): Ed25519 to sign, Curve25519 to encrypt, no expiry
  date. To and from `Secret` for the keychain.
- **The own keys over time** (`KeyRing`): the one in use and those it replaced,
  which are revoked and only read old mail. One secret holds them all.
- **Other people's keys** (`PublicKey`): one key (`parse`) or all of a file
  (`parse_file`), reduced to what it proves about itself. `merged` puts two
  copies together, so that no revocation gets lost. `check` says whether it can
  be written to, and if not, why (`KeyProblem`).
- **Messages**: `encrypt` always signs, and always encrypts to the sender's own
  key too. `decrypt` returns nothing of a message that was changed, and says
  who signed it (`SignatureCheck`).
- **Hostile input**: a message is unpacked one layer at a time and its parts
  are counted and measured before `pgp` parses them (`src/packets.rs`).
- **The rules** are in one file, `src/policy.rs`: closed lists of algorithms
  and hashes, expiry, revocation, which subkey is for what. An audit starts
  there.

May depend on: `pulse-core`, `pgp`, `rand`, `zeroize`, `tokio` (`rt`). Must not: use the
network or the disk, log, read passwords from the user, or pass on an error of
`pgp` (its text may hold names and addresses).

Slow for large messages, and its input is untrusted: call it on a blocking
thread.

Test: `cargo test -p pulse-openpgp`. Mail to and from the real GnuPG needs
Docker: `cargo xtask test-integration`. The public keys in `tests/fixtures/`
were made by GnuPG with `make.sh`; there are no secret keys among them.
