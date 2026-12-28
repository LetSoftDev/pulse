# 0024. OpenPGP with rPGP

Status: accepted, 2026-12-26.

## Context

The specification asks for end-to-end encryption that works with other mail
programs (§08). That means OpenPGP. In Rust there are two complete
implementations: Sequoia and rPGP. The rules so far named Sequoia "later".

## Decision

- **rPGP (`pgp` 0.23).** It is pure Rust, so it builds for the iPhone and
  Android like the rest; it is MIT/Apache-2.0; it was audited in 2019 and twice
  in 2024; Delta Chat has used it for years. The release in the tree has no
  open RustSec advisory.
- **A crate of its own, `pulse-openpgp`,** which depends on `pulse-core` only.
  No type of `pgp` appears in its API, so the library can be replaced.
- **What is accepted is Pulse's decision,** in one file (`policy.rs`). rPGP
  checks signatures but does not say what they are worth: it reads RSA keys of
  any length, does not look at expiry, revocation, key flags or the strength of
  a hash, and refuses a whole key for one signature by someone else. Pulse
  keeps only what a key proves about itself and works from closed lists.
- **Accepted:** version 4 keys; RSA from 2048 bits, Ed25519, NIST P-256/384/521
  to sign; RSA, Curve25519 and the same NIST curves to encrypt; SHA-256, 384 and
  512, SHA-3.
  Refused: DSA, ElGamal, Brainpool, SHA-1, MD5. A key that relies on them is
  shown as unsupported, not silently used.
- **Own keys are Autocrypt Level 1:** Ed25519 and Curve25519 in the old v4 form,
  which every program reads.
- **Messages use the older container** (SEIPD v1 with AES-256). A message is
  checked whole before a byte of it is used, so the known weakness of
  programs that showed text first (EFAIL) does not apply.
- **Always signed, with the readers named in the signature.** A reader cannot
  pass the signed text on as if it had been written to someone else.
- **A message is unpacked layer by layer, and counted before it is parsed**
  (`packets.rs`). rPGP reads all signature packets into memory first, so a
  message of 85 KB took a gigabyte. Only one shape is opened: a text with
  signatures around it, packed at most once.
- **Limits:** 64 MiB a message, encrypted or unpacked; 1 MiB a key; 1000
  readers; 17 packets inside, which is 8 signatures of up to 64 KiB.

## Alternatives

- **Sequoia:** its rules on keys are better than rPGP's and would have saved
  `policy.rs`. But it is LGPL, its default cryptography is a C library
  (Nettle) that has to be built for every phone, and its pure Rust backend is
  marked by its authors as not ready for use.
- **Calling GnuPG:** the user would have to install it, and phones have none.
- **A format of our own:** nobody else could read it.

## Consequences

- `policy.rs` is ours to maintain and the first thing an independent audit
  (AC-04) must read. Until then the feature is called experimental.
- 87 more crates in the lock file, three of them pre-releases
  (`ed448-goldilocks`, `x448`, `sha1-checked`). Pulse refuses 448-bit curves.
  SHA-1 stays where the format itself needs it: v4 fingerprints and the check
  code inside SEIPD v1. No signature is trusted because of it.
- Decrypted text is wiped from Pulse's own buffers, but rPGP leaves copies of
  its own in memory.
- A revocation by another key, which an owner may appoint for that, is not
  recognized.
- Keys made by old programs, with SHA-1 signatures over themselves, cannot be
  used until their owner renews them.
- `cargo xtask test-integration` also exchanges letters with GnuPG in a
  container.
