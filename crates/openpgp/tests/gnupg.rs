//! Mail between Pulse and GnuPG, both ways. Runs GnuPG in a container
//! without a network: `cargo xtask test-integration` builds its image and
//! sets `PULSE_GNUPG_IMAGE`.

#![allow(clippy::unwrap_used)]

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use common::now;
use pulse_core::EmailAddress;
use pulse_openpgp::{PublicKey, SecretKey, SignatureCheck, decrypt, encrypt};

const PEER: &str = "peer@pulse.example";
const TEXT: &str = "Привет!\r\nShall we meet at 10?\r\n";

/// A container with an empty GnuPG; removed when dropped.
struct GnuPg {
    container: String,
}

/// What a GnuPG command printed.
struct Output {
    stdout: Vec<u8>,
    /// The messages, and the `[GNUPG:]` lines meant for programs.
    stderr: String,
}

impl GnuPg {
    /// Starts it and makes a key for [`PEER`]: `sign` and `encrypt` are
    /// GnuPG's names of algorithms.
    fn with_key(sign: &str, encrypt: &str) -> Self {
        let image =
            std::env::var("PULSE_GNUPG_IMAGE").expect("run through `cargo xtask test-integration`");
        let output = Command::new("docker")
            .args(["run", "--detach", "--rm", "--network", "none"])
            .args([&image, "sleep", "300"])
            .output()
            .unwrap();
        assert!(output.status.success(), "cannot start {image}");
        let container = String::from_utf8(output.stdout).unwrap().trim().to_owned();
        let peer = Self { container };
        peer.run(
            &["--quick-generate-key", PEER, sign, "cert,sign", "never"],
            b"",
        );
        let listed = peer.run(&["--with-colons", "--list-keys", PEER], b"");
        let listed = String::from_utf8(listed.stdout).unwrap();
        let fingerprint = listed
            .lines()
            .find_map(|line| line.strip_prefix("fpr:"))
            .unwrap()
            .trim_matches(':')
            .to_owned();
        peer.run(
            &["--quick-add-key", &fingerprint, encrypt, "encr", "never"],
            b"",
        );
        peer
    }

    fn run(&self, args: &[&str], input: &[u8]) -> Output {
        let mut child = Command::new("docker")
            .args(["exec", "--interactive", &self.container, "gpg"])
            .args(["--batch", "--no-tty", "--status-fd", "2"])
            .args(["--pinentry-mode", "loopback", "--passphrase", ""])
            .args(["--trust-model", "always"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "gpg {args:?}: {stderr}");
        Output {
            stdout: output.stdout,
            stderr,
        }
    }

    fn public_key(&self) -> PublicKey {
        PublicKey::parse(&self.run(&["--armor", "--export", PEER], b"").stdout).unwrap()
    }
}

impl Drop for GnuPg {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "--force", &self.container])
            .output();
    }
}

/// Letters both ways with a peer whose key uses these algorithms.
fn exchange(sign: &str, encrypt_with: &str) {
    let gnupg = GnuPg::with_key(sign, encrypt_with);
    let peer = gnupg.public_key();
    let address = EmailAddress::parse("me@pulse.example").unwrap();
    let me = SecretKey::generate(&address).unwrap();

    // GnuPG takes Pulse's key and finds nothing wrong with it.
    let armored = me.public_key().to_armored().unwrap();
    gnupg.run(&["--import"], armored.as_bytes());
    let listed = gnupg.run(
        &["--with-colons", "--check-sigs", "<me@pulse.example>"],
        b"",
    );
    let listed = String::from_utf8(listed.stdout).unwrap();
    let good = listed
        .lines()
        .filter(|line| line.starts_with("sig:!"))
        .count();
    assert_eq!(good, 2, "{listed}");

    // From Pulse to GnuPG.
    let sent = encrypt(TEXT.as_bytes(), &me, std::slice::from_ref(&peer), now()).unwrap();
    let read = gnupg.run(&["--decrypt"], sent.as_bytes());
    assert_eq!(read.stdout, TEXT.as_bytes());
    let mine = me.public_key().fingerprint();
    for said in ["DECRYPTION_OKAY", "GOODMDC", "GOODSIG"] {
        assert!(read.stderr.contains(said), "no {said}: {}", read.stderr);
    }
    assert!(read.stderr.contains(&format!("VALIDSIG {}", mine.as_str())));

    // From GnuPG to Pulse: as it does it by default, with the reader's key
    // hidden, and not in text form, with a lot of text.
    let long = TEXT.repeat(60_000);
    let ways: [(&[&str], &str); 3] = [
        (&["--armor"], TEXT),
        (&["--armor", "--throw-keyids"], TEXT),
        (&["--compress-algo", "zlib"], &long),
    ];
    for (options, text) in ways {
        let mut args = options.to_vec();
        args.extend(["--recipient", "<me@pulse.example>", "--sign", "--encrypt"]);
        args.extend(["--local-user", PEER]);
        let received = gnupg.run(&args, text.as_bytes());
        let opened = decrypt(
            &received.stdout,
            std::slice::from_ref(&me),
            std::slice::from_ref(&peer),
            now(),
        )
        .unwrap();
        assert_eq!(&*opened.content, text.as_bytes(), "{options:?}");
        assert_eq!(
            opened.signature,
            SignatureCheck::Valid(peer.fingerprint()),
            "{options:?}"
        );
    }
}

#[test]
#[ignore = "needs Docker: cargo xtask test-integration"]
fn letters_with_a_curve25519_key() {
    exchange("ed25519", "cv25519");
}

#[test]
#[ignore = "needs Docker: cargo xtask test-integration"]
fn letters_with_an_rsa_key() {
    exchange("rsa3072", "rsa3072");
}

#[test]
#[ignore = "needs Docker: cargo xtask test-integration"]
fn letters_with_a_nist_key() {
    exchange("nistp256", "nistp256");
}
