# 0040. Stars on messages

Status: accepted, 2026-12-31. Builds on [0016](0016-two-way-read-marks.md).

## Context

People mark the messages they want to find again. IMAP has a flag for that, `\Flagged`,
which Gmail, Apple Mail, Outlook and phones show as a star or a flag. Pulse neither showed
nor set it.

## Decision

A star in Pulse **is** `\Flagged`. It is not a mark of Pulse's own: a star nobody else sees
would have to be put again on the phone.

### One way to keep marks

Read marks already do what stars need: a queue for marks made offline, the server's last known
flag at every location, and a merge that tells a change by another client from a flag that
was refused (ADR 0016). So there is no second mechanism. `ReadMarkRepo` became `MarkRepo`,
which knows the two marks (`Mark::Read`, `Mark::Star`), and one pass pushes both. A new
flag is a new variant and its columns.

Stars differ in three points:

- Outgoing messages take one, too.
- They count nothing. The chat list and the badge stay as they are.
- A copy that appears without the star gets it. For read marks an unread copy after a read
  one means that the message came back (a snooze); a star has no such case.

### In the app

The menu of a message has *Star* and *Remove star*, and a starred message shows a star beside
its time. A message that was not sent yet has no copy on a server, so it takes none.

A button beside the search field leaves only starred messages. It works without a word:
the list then has every chat with a starred message, and the search inside a chat lists
the starred messages there. No list of its own was added: starred messages are searched for,
like messages with files.

## Consequences

- After the upgrade (migration 0028) the flags of the newest 1 000 messages of each folder are
  read once, so stars put elsewhere before show on those. An older one shows its star only
  after its flags change again, on a server with CONDSTORE.
- Read marks take the same turn: those another client changed on older mail since the last
  pass are not heard. Migration 0013 did the same.
- Mail that another program files in a folder Pulse does not sync brings its flags along once,
  when Pulse finds it there. What changes there later is not followed.
- A reaction is not a message to come back to: it takes no star, and no search finds it
  ([0038](0038-reactions.md)).
- A star taken off in Pulse just after another client moved the message comes back: a server
  accepts the change at the old place without effect, and Pulse then reads the star at the
  new one.
- A folder that does not keep `\Flagged` refuses the star. It stays in Pulse.
- Stars are not part of an export: they come back from the server with the mail.
