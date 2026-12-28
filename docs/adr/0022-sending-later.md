# 0022. Sending later

Status: accepted, 2026-12-25.

## Context

Users want to write a message now and have it go out in the morning. Pulse has
no server that could send it while the computer is off, and few mail servers
hold mail back themselves (RFC 4865), each with limits of its own.

## Decision

- **The outbox holds it.** The message is built and queued at once, due at the
  chosen time (`OutboxJob::send_at`). The outbox already waits, survives a
  restart, waits for the network and gives a message back to the composer.
  What goes out, and to whom, is what the user saw.
- **Late, but not very late.** Pulse may be closed at that time. Up to 12 hours
  after it (`LATE_LIMIT`) the message still goes out by itself, later it becomes
  `Failed` with a reason of its own, and the user decides. This counts waiting
  for the network too. *Try again* means now: it forgets the time.
- **Closing Pulse does not send it.** Closing sends what waits only for the undo
  window (ADR 0004, `OutboxJob::is_held`); a chosen time is not that.
- **An answer does not cancel it.** Pulse does not guess whether it is still
  wanted.
- **Dates.** The `Date` header is the chosen time. The local message keeps the
  time it was written until its time comes, or the chat would lead the list with
  a date in the future; with the job's first step after that it moves to the
  chosen time (`message_date`), whether it went out or not.
- **Nobody sees it early.** A message written meanwhile takes its quote,
  subject, thread and recipients from the newest message others have: one that
  waits for its time or was not sent is passed over
  (`OutboxJob::is_kept_back`).
- **It answers a reminder when it goes out** (ADR 0021): one that came before
  its time ends then. A message sent at the very time of a reminder is not yet
  "No reply".
- **It is not a problem of its account.** Only mail that is due keeps "cannot
  send" on the account.
- **No new state and no new call.** `SendRequest::send_at` is the whole
  interface; a job that waits is a queued one.

## Consequences

- Nothing goes out while the computer is off or Pulse is closed; the dialog
  says so.
- The time is a moment: after a change of time zone 9:00 is no longer 9:00.
- To change such a message, take it back and send it again.
- An export leaves it out, like all unsent mail; a second computer would send
  it twice.
- A message sent again after it missed its time carries the time it missed as
  its date: the same bytes go out, as with every retry.
- If the sign-in cannot be renewed at that time (offline, OAuth), the message
  keeps the time it was written until the next attempt.
- If the clock of the computer is wrong, so is the time.
