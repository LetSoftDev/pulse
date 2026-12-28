# 0011. On-demand IMAP sessions: one lingering connection per account, run by the supervisor

- Status: Accepted
- Date: 2026-12-19

## Context

Some facade commands need the provider's IMAP server while the sync
worker of the account is waiting in IDLE: downloading an attachment,
"Save original (.eml)", and moving messages to Trash ("delete on the
provider", spec §2.3). The core may not spawn tasks or open connections
(`docs/ENGINEERING.md` §1); IMAP parsing recurses, so IMAP must run on the
runtime's threads with large stacks (M2.4); and before an account is
deleted, `stop_account` must end *all* IMAP work of that account, or a
download could write a file after its rows are gone.

## Options

1. **Reuse the sync worker's connection.** A request queue the sync loop
   checks between IDLE rounds. One connection per account, but every
   request interrupts IDLE (and some servers lose mail notifications
   around `DONE`), and a request waits behind a whole backfill pass.
2. **A connection per request.** Simple, but each download pays a TLS
   handshake and a login, and a burst of requests opens an unbounded
   number of connections; providers limit them (Gmail 15, others 10 or
   fewer).
3. **One extra connection per account, opened on first use and closed
   after a quiet period, owned by the supervisor.** Requests queue and
   run one at a time on it.

## Decision

Option 3. The core gets a port, `MailSessions::run(account, task)`, whose
task is an async closure over `&mut dyn MailSession`; `on_session` wraps
it to return a typed result. The work (which UIDs to fetch, how to decode
a part, which folder is Trash) stays in core services, tested against the
in-memory mail server; `pulse-sync`'s `Supervisor` implements the port
with one on-demand worker per running account:

- started by the first task, on the supervisor's runtime (large stacks);
- a bounded queue (16), tasks one at a time;
- the sync engine's `Connection`: credentials from `CredentialService`,
  one OAuth refresh on `Auth`, dropped after an error that ended it;
- closed after `on_demand_linger` (2 min) without work; a logout gets at
  most two seconds, and the one after the linger is abandoned when the
  account stops, so a server that stopped answering holds up neither the
  queue nor `stop_account`;
- each task limited to `on_demand_timeout` (15 min) on top of the
  transport's connect and inactivity limits; a timed-out or panicking
  task drops the connection and the caller gets an error;
- a task whose caller has gone is skipped;
- `stop_account` and `shutdown` stop it with the sync worker; tasks that
  were running or queued end with `Network`, and later tasks of a stopped
  account are refused with `Validation`. The worker's selects are biased
  with the stop first, so a stop wins over work that is ready at the same
  time.

Read marks (`\Seen`) do not use this path: they are queued in the
database and pushed by the sync worker, so a mark made offline or before
a quit still reaches the server. Only the
`UID STORE`'s own `NotFound` or `Protocol` drops a queued group; a
connect error leaves the marks queued. A mark that a UIDVALIDITY reset
dropped is queued again when the message is ingested at its new UID.

Services keep the work on the session safe to repeat or share: downloads
of one attachment take turns (a per-attachment lock in core, on tokio's
`sync` primitives), and the attachments being downloaded are never
evicted by another download's cache trim.

## Consequences

- An account uses up to three connections at once: sync (IDLE),
  on-demand, and the outbox's short-lived one for the Sent copy.
- A task waits behind the one before it; the UI shows progress per
  request, not a global lock.
- The closure type (`SessionTask`) is the one non-obvious construct; it
  lives in `ports/sessions.rs` with an example, and services call
  `on_session` rather than build it.
- A new on-demand operation is a core change only.
