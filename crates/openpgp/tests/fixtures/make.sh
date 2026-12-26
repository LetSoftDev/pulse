#!/bin/sh
# Makes the public keys in this folder with GnuPG, for the tests of what
# Pulse accepts. Only public parts are written; the secret ones go with the
# container. Run from this folder:
#
#   docker run --rm -v "$PWD":/out alpine:3.25 \
#     sh -c "apk add --no-cache gnupg && sh /out/make.sh"
#
# Every run makes new keys, so commit all files together.
set -e
export GNUPGHOME=/tmp/g; mkdir -m 700 $GNUPGHOME
g() { gpg --batch --quiet --no-tty --pinentry-mode loopback --passphrase '' "$@"; }
out=/out
T=20260101T000000
gen() { # name algo usage expire
  g --faked-system-time $T! --quick-generate-key "<$1@pulse.example>" "$2" "$3" "$4"; }
fpr() { g --with-colons --list-keys "$1@pulse.example" | awk -F: '/^fpr/{print $10; exit}'; }
sub() { g --faked-system-time $T! --quick-add-key $(fpr $1) "$2" "$3" "$4"; }
save() { g --armor --export "$1@pulse.example" > $out/$1.asc; }
gen anna ed25519 cert,sign never; sub anna cv25519 encr never; save anna
gen rsa rsa3072 cert,sign never; sub rsa rsa3072 encr never; save rsa
gen nist nistp256 cert,sign never; sub nist nistp256 encr never; save nist
gen brainpool brainpoolP256r1 cert,sign never; sub brainpool brainpoolP256r1 encr never; save brainpool
gen short rsa1024 cert,sign never; sub short rsa1024 encr never; save short
gen short-subkey ed25519 cert,sign never; sub short-subkey rsa1024 encr never; save short-subkey
gen sign-only ed25519 cert,sign never; save sign-only
gen expired ed25519 cert,sign 30d; sub expired cv25519 encr never; save expired
gen expired-subkey ed25519 cert,sign never; sub expired-subkey cv25519 encr 30d; save expired-subkey
# The owner gave it more time later.
gen prolonged ed25519 cert,sign 30d; sub prolonged cv25519 encr never
g --faked-system-time 20260115T000000! --quick-set-expire $(fpr prolonged) 0; save prolonged
gen revoked ed25519 cert,sign never; sub revoked cv25519 encr never
sed 's/^:---/---/' $GNUPGHOME/openpgp-revocs.d/$(fpr revoked).rev | g --import; save revoked
gen revoked-subkey ed25519 cert,sign never; sub revoked-subkey cv25519 encr never
printf 'key 1\nrevkey\ny\n0\n\ny\nsave\n' | gpg --no-tty --quiet --pinentry-mode loopback --passphrase '' --command-fd 0 --edit-key revoked-subkey@pulse.example >/dev/null 2>&1; save revoked-subkey
g --faked-system-time $T! --cert-digest-algo SHA1 --allow-weak-key-signatures --quick-generate-key "<sha1@pulse.example>" ed25519 cert,sign never
g --faked-system-time $T! --cert-digest-algo SHA1 --allow-weak-key-signatures --quick-add-key $(fpr sha1) cv25519 encr never; save sha1
# Someone else's signature on a key.
gen signed-by-anna ed25519 cert,sign never; sub signed-by-anna cv25519 encr never
g --yes -u anna@pulse.example --quick-sign-key $(fpr signed-by-anna)
save signed-by-anna
g --armor --export $(fpr rsa) $(fpr nist) > $out/two-keys.asc
