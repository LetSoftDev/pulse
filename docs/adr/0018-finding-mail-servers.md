# 0018. Finding the mail servers of an address

Status: accepted, 2026-12-23.

## Context

Pulse guessed `imap.<domain>` and `smtp.<domain>`. That is wrong for many
services, and the user then had to find out host names, ports and
securities. Other mail programs ask a company's catalogue (Mozilla,
Microsoft), which tells that company the domain of each new account.

## Decision

`Pulse::find_servers(address)` looks in this order:

1. A short table of large services in the core (`rules/known_servers.rs`).
   No network.
2. The settings file the domain publishes in Mozilla's *autoconfig* format:
   `https://autoconfig.<domain>/mail/config-v1.1.xml`, then
   `https://<domain>/.well-known/autoconfig/mail/config-v1.1.xml`. HTTPS
   with a verified certificate only, also after a redirect; at most 64 KiB
   and a few seconds.
3. The usual names (`imap.`, `smtp.`, `mail.` and the domain itself) that
   greet as a mail server, over TLS with a certificate in their name. 2 and
   3 run at the same time; the file wins.

The rules around it:

- Only the address's own domain is contacted, and whom its settings file
  redirects to over HTTPS. They learn the domain, not the address. No catalogue of a third party, no Letsoft server.
- No password is sent while looking. If the servers belong neither to the
  domain nor to the table, Pulse shows them and waits for a second *Connect*.
- Servers without TLS, or that take only OAuth, are skipped.
- What the user typed is never replaced. If nothing is found, the old guess
  stays and its error shows; the next *Connect* looks again.
- `html5ever`'s tokenizer reads the file: it is already part of Pulse and
  takes any input; the size limit bounds its work. The XML crate at hand
  (`quick-xml` 0.38) has two denial-of-service advisories
  (RUSTSEC-2026-0194 and -0195).

## Consequences

- A domain whose mail is hosted elsewhere and that publishes no file is not
  found. Its MX record would tell, but the system resolver gives no MX
  records: that needs a DNS crate, and is left for later.
- The table must be kept up to date by hand.
