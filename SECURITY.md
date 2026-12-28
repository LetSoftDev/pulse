# Security policy

Please report vulnerabilities **privately** through GitHub's
*Report a vulnerability* button on the repository's **Security** tab
(private vulnerability reporting). Do not open a public issue.

If the button is missing, open a minimal public issue asking for a private
channel, with no details about the vulnerability.

Do not include real mail content, addresses or credentials in reports; use
`*.example` placeholders.

Include what you found, how to reproduce it and the impact you expect. We
acknowledge reports within 5 working days and coordinate a fix and
disclosure date with you.

Supported versions: only `main` until the first release.

In scope: everything in this repository — the core, cryptography
integration, storage encryption, mail handling and the client.
The threat model is in [`docs/threat-model.md`](docs/threat-model.md).
