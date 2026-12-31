# pulse-sync

Pulse's background work (spec §4, §5): one sync worker per account, the
outbox worker, the reminder task, the on-demand IMAP sessions, and the
`Supervisor` that runs them and implements `pulse_core::ports::WorkerControl`
and `MailSessions`. The crate directory is `crates/sync-engine`; the package
is `pulse-sync`.

- **Sync worker:** connects, lists folders (fallback roles without
  SPECIAL-USE), syncs the account's plan (Gmail: All Mail; others: Sent,
  then INBOX), waits in IDLE, reconnects with backoff. New mail in explicit
  UID ranges; history backfilled downward to the account's window; a
  UIDVALIDITY change resets the folder; `\Seen` and `\Flagged` from the server
  mark mail read and starred; drafts on the server are skipped. A message the server refuses,
  leaves out or the codec cannot read is isolated (bisection) and recorded
  as unreadable, then fetched again on a schedule: three more tries within
  a day once the message is blamed; mail the server held back
  (`Unavailable`) within minutes, then hourly, without using up a try.
  The worker leaves IDLE when a record is due. Nothing is recorded while the server fails every fetch of a
  folder: that is an outage, retried with backoff. Mail over the fetch
  limit is stored from its header, its text part and its part list.
  Each pass first pushes the read marks and stars made in Pulse (`\Seen`
  and `\Flagged` set or removed, queued in the store, so a mark made offline or before a quit
  is not lost); a mark the server refuses, or whose folder or UIDVALIDITY
  changed, is dropped. It ends with taking over the marks other clients
  changed (ADR 0016, 0040), and with messages that are missing from the folder
  (`vanished.rs`, `whereabouts.rs`): one that another program filed in
  another folder stays, one it deleted goes here too, and one whose
  whereabouts the server does not tell stays (ADR 0019).
- Mail is read through `MailReader` of `pulse-core`, which decrypts what is
  encrypted for the user (ADR 0025).
- **Outbox worker:** recovers jobs a crash left in `Sending` as
  `Uncertain`, sends due jobs of started accounts, never re-sends an
  `Uncertain` one, checks Sent for uncertain jobs where the provider saves
  sent mail, and appends the copy to Sent on generic IMAP (once, checked
  by Message-ID). A failure pauses only its account or job: connecting
  and sign-in errors put the job back without using up an attempt.
  Bcc recipients go into the SMTP envelope only.
- **Notices:** mail that arrives (new mail, and late mail found among
  arriving mail) and jobs that become `Failed` or `Uncertain` go to
  `NoticeService` and the `Notifier` port; never history backfill. A
  notice that cannot be shown is logged at `debug` and dropped.
- **Send later** (ADR 0022): a job with a chosen time is sent when it is due;
  more than 12 hours late it becomes `Failed` before any server is asked.
  Closing Pulse (`Supervisor::send_held`) leaves it queued.
- **Reminder task:** every 30 seconds brings back the chats whose reminder
  is due (ADR 0021) and shows a notice; no account has to be running.
  After a start or a sleep it leaves sync that time first, so an answer
  that arrived meanwhile ends its reminder.
- **Supervisor:** spawns every worker on the runtime it was created in
  (so a worker started from the UI's runtime still gets the runtime's
  large stacks), and restarts a worker that panicked after a backoff,
  logging only that it did (never the payload). The outbox worker's
  restart recovers a job left `Sending` as `Uncertain`.
- **On-demand sessions** (ADR 0011): IMAP work the user asked for runs
  on a second connection per account, never the sync worker's IDLE one.
  It opens with the first task, closes after `on_demand_linger` without
  work, runs tasks one at a time from a queue of 16, limits each to
  `on_demand_timeout`, and stops with the account: running and queued
  tasks then end with `Network`, later ones are refused (`Validation`).
  A logout gets two seconds, so a server that stopped answering holds up
  neither the queue nor a stop.
- **Time:** delays are tokio timers; timestamps come from the `Clock`
  port. Jitter is derived from ids, not random.

**May depend on:** `pulse-core`, `tokio`, `tokio-util`, `tracing`,
`async-trait`, `futures-util` (`catch_unwind`); in tests, `pulse-core`'s
`testing` feature. **Must not:**
depend on adapter crates (not even in tests), log mail content,
addresses, folder names or server replies (log domain types with `?`), or
spawn work outside the `Supervisor`.

**Tests:** `cargo test -p pulse-sync` runs the workers against
`pulse-core`'s in-memory fakes on tokio's paused clock (no real sleeps).
The end-to-end test against GreenMail, with the real adapters, lives in
`pulse-e2e` (`crates/e2e-tests`); run it with `cargo xtask test-integration`.
