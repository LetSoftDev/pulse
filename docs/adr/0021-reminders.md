# 0021. Reminders

Status: accepted, 2026-12-25.

## Context

Users want to see a chat again later, and to learn that nobody answered
them. Other programs have two features for that, snoozing and follow-ups,
often with guesses about which mail needs an answer.

## Decision

- **One mechanism.** *Remind me…* puts a chat away until a time. New mail
  brings it back earlier. If the last message is the user's own, that is
  waiting for an answer: the chat comes back marked *No reply*. Nothing is
  guessed.
- **One field**, `Conversation::reminder` (`at`, `set_at`, and `came_at` once
  it came), next to `archived`: archived with a reminder is waiting, in the
  list with one it has come and is marked. *Unarchive* ends it in both states, so there is no
  second command to clear it.
- **What ends it** is decided in `Conversation` (`come_back_for`): incoming
  mail newer than `set_at` or than the last message, read or not; once it
  came, also the user's own mail dated after `at`. Old mail that sync loads
  late does not, even unread, nor does the user's own mail while the chat
  waits.
- **A look every 30 seconds** (`pulse-sync`, `reminders.rs`) instead of a
  timer for the next reminder. After a start or a sleep sync gets 30 seconds
  first, so an answer that arrived meanwhile ends its reminder before
  anybody says *No reply*. Timers stand still while
  the Mac sleeps, and a timer must hear about each change. The look is one
  query on a partial index.
- `Notice::Reminder` ignores a mute and the category settings: the user asked
  for this one. The setting for what a notice may show still applies.
- The UI computes the times in the user's time zone; the core gets a moment.

## Consequences

- A reminder needs Pulse to run. One that passed meanwhile comes within a
  minute of the next start or waking, others at most 30 seconds late. If sync
  needs longer (offline, a slow server), *No reply* may still be said before
  the answer is loaded.
- Other mail programs know nothing about reminders; nothing is sent.
- An automatic answer ("out of office") brings the chat back.
- The time is a moment: after a change of time zone 9:00 is no longer 9:00.
- A reply taken back with *Undo* has already ended the reminder of a chat that
  came back: the mark does not return.
- The list is ordered by the later of the last message and `came_at`, so the index over the list holds that expression (migration 0016).
