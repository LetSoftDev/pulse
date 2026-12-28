# 0004. The outbox never automatically re-sends mail whose result is unknown

- Status: Accepted
- Date: 2026-12-17

## Context

If the connection drops after the end of SMTP `DATA`, the server may or may
not have accepted the message. Retrying risks a duplicate in the recipient's
inbox; not retrying risks a silent loss. AC-01 asks for no duplicates, and
"sent" in Pulse means "accepted by the server", never "delivered".

The same question comes up when Pulse itself stops mid-send: if the app
quits, crashes or the machine loses power while a job is `Sending`, the
attempt's result is lost.

## Decision

The rules live in one state machine, `OutboxJob` in
`crates/core/src/model/outbox.rs`. The mail transport (milestone 2)
classifies each SMTP attempt as `Accepted`, `Transient`, `Permanent` or
`Unknown`.

- **Transient** (4xx, network error or timeout *before* the end of DATA):
  the job goes back to `Queued` with backoff (30 s, doubling, capped at
  15 min). After 5 automatic attempts it becomes `Failed`.
- **Permanent** (5xx, authentication failure, all recipients refused):
  `Failed` at once.
- **Unknown** (connection lost or timeout *after* the end of DATA):
  `Uncertain`. For Gmail and Outlook, which save sent mail themselves, Pulse
  looks for the `Message-ID` in Sent 1, 5 and 15 minutes later and marks the
  job `Accepted` if found. Otherwise, and for every other provider, the job
  stays `Uncertain` until the user decides ("Send again", with a warning
  that the message may arrive twice).
- **Interrupted by a restart:** a job found in `Sending` when Pulse starts
  goes through `OutboxJob::recover_interrupted`, which records it as an
  `Unknown` outcome. It becomes `Uncertain` (and is checked against Sent
  where the provider saves sent mail), **never** `Queued`. Re-queueing would
  be simpler but could send the mail twice.
- Only a `Queued` job may start sending; there is no transition from
  `Uncertain` to `Sending`. The user's "Try again" / "Send again"
  (`retry_by_user`) is the only way from `Failed` or `Uncertain` back to
  `Queued`, and it resets the attempt counter.
- The user's "It arrived" (`confirm_by_user`, since 2026-12-23) takes an
  `Uncertain` job to `Accepted`: they know better, for example because the
  other person answered. Nothing goes out again.
- Cancelling is allowed only while `Queued` or `Failed`; while `Sending` or
  `Uncertain` the mail may already be out. (Since 2026-12-23 a send in
  progress can be stopped first, see the last section.)

## Alternatives considered

- **Retry automatically and rely on the Message-ID as a dedupe hint.** The
  re-sent copy keeps the same `Message-ID`, and some mail systems hide a
  second copy with an id they already have. Many do not, so recipients
  would still see duplicates, and Pulse cannot tell which case applies. Rejected: AC-01 asks for no duplicates.
- **Re-queue a job interrupted by a restart.** Simpler recovery, but the
  interrupted attempt may have completed, so this is the same duplicate risk
  as above.
- **Always mark an unknown result as failed.** Honest about the error, but
  "Try again" would then invite a duplicate without warning. `Uncertain`
  keeps the warning attached.

## Consequences

- No silent duplicates; the user sees an honest "Status unknown" instead.
- Some messages that did go out will wait for the user, in particular with
  generic IMAP providers, where there is nothing to look for in Sent.
- Every allowed and forbidden transition has a unit test, including
  "an uncertain job is never sent again automatically" and both recovery
  paths. Milestone 2 adds the persistence (`OutboxRepo`) and the worker that
  calls `recover_interrupted` for every `Sending` job at startup, before it
  sends anything.

## Update (M2.3): failures before the transaction, and sign-in refused

- **Nothing sent, nothing counted.** `Network`, `Auth` and storage errors
  from `MailTransport::send` mean no SMTP transaction started: the job goes
  back to `Queued` (`OutboxJob::release`) without counting an attempt, and
  only that account's outbox pauses with backoff. Other accounts keep
  sending.
- **Sign-in refused.** An OAuth token is refreshed once and the send
  retried; if the server still refuses, the job stays `Queued` and the
  account's outbox waits (the sync worker shows `NeedsSignIn`). The job is
  not marked `Failed`: the mail is fine, the credentials are not. The UI
  (M3) shows the reason on the message, so a queued bubble never waits
  without explanation.
- **Bcc** addresses go into the envelope only; the stored and transmitted
  MIME, and the copy in Sent, never carry them.

## Update (M2.4): a panicked worker

The supervisor restarts an outbox worker that panicked, after a backoff.
The new worker starts like one after a crash: a job left `Sending` becomes
`Uncertain` (`recover_interrupted`), so a panic in the middle of a send
can never send the message twice. A job that becomes `Failed` or
`Uncertain` raises a desktop notice (ADR 0010).

## Note (M2.5): deleting

The job is the only record that mail may be out, so the delete paths
respect it: `delete_messages` (and `delete_on_provider` before it moves
anything) refuses a message whose job is `Sending` or `Uncertain`.
`begin_account_deletion` refuses only while a job is `Sending` (stop
the workers first); an account with `Uncertain` sends can be removed,
after the UI's warning (`uncertain_sends`).

## Update (2026-12-23): stopping a send

A large file takes minutes, and the design (P13) gives it a bar with a
*Cancel* button. A server may deliver a message only after the end-of-data
marker, so a send can be stopped safely until the marker's first byte.

- `SendAttempt` (a core type, passed to `MailTransport::send`) carries the
  bytes sent and decides, in one atomic step, between `stop()` (the user) and
  `commit()` (the transport, right before the marker). Only one can win.
- The worker drops the transport's future as soon as the attempt is stopped,
  so a silent server is left at once. An OAuth refresh in between is not cut
  short: the new token must be stored.
- A stopped job becomes `Failed` (`SendOutcome::Stopped`), without a notice,
  and `SendService::cancel` then takes it back into the draft. If Pulse quits
  between the two, the message waits as *Not sent*; it is never sent.
- Too late to stop: `Validation`, and the send goes on.
- Progress goes to the UI as `CoreEvent::OutboxProgress`, once per percent.
  It counts bytes handed to the system, which may be a little ahead of the
  network. `sent == total` only once the send can no longer be stopped.

## Update (2026-12-25): undo send

- With *undo send* on, a new job is due `SendService::UNDO_WINDOW` (5 s)
  after it is queued. There is no state for it: the job is `Queued` with a
  later `next_attempt_at` (`OutboxJob::is_held`).
- The job keeps what the user typed and the message they chose to answer
  (`Typed`, migration 0015). The local copy would not do: it is the MIME
  parsed back, with the quotes moved out of the text. A forward keeps none.
- Closing Pulse sends held jobs at once (`Supervisor::send_held`) and waits
  for the result, at most `stop_grace`. An account that cannot send (offline,
  no password) is not waited for. Whatever is not out by then is stopped and
  queued again, so a network that hangs does not leave it `Uncertain`; only an
  attempt that is past `commit()` does. A wipe sends nothing.
- No *Undo* on a message sent again after `Uncertain`: it may have arrived.
