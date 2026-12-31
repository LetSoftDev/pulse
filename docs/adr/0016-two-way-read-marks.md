# 0016. Read marks follow the server both ways

- Status: Accepted
- Date: 2026-12-23

## Context

The spec (§3.2, §4) asks for flags that sync both ways. Until now Pulse
pushed `\Seen` and took over `\Seen` set by another client, but never its
removal: mail marked unread on the phone stayed read in Pulse, and Pulse
could not mark mail unread at all.

An unread flag on the server is ambiguous. It can mean that the user
marked the message unread elsewhere, that Pulse's own mark is still on
its way, or that the server refused that mark (a read-only folder).
Taking the flag at its word would undo what the user did in Pulse, again
and again in the last case.

## Decision

- **A three-way merge per server copy.** `message_locations.server_seen`
  keeps the flag the server last had at each location; `NULL` is "not
  known". Only a *change* of it is taken over.
- **A mark waiting to be pushed wins.** While any copy of the message has
  `seen_pending`, the server's flag is recorded and changes nothing here.
- **The queue holds no direction.** What is pushed is the message's `seen`
  at that moment, so read-then-unread before a sync pushes only the last
  state. A mark changed while it was being pushed stays queued.
- **Pushed and refused differ.** A pushed mark becomes `server_seen`; a
  refused one leaves `server_seen` as it was (if it was not known: the
  opposite of the mark), so the message keeps its state here and hearing
  the old flag again changes nothing. A folder whose `PERMANENTFLAGS`
  leaves `\Seen` out drops the change without a word (RFC 3501 §7.1), so
  Pulse treats the mark as refused there and does not send it.
- **A flag heard for the first time only marks read**, as before: read
  somewhere is news, unread may just be Pulse's refused mark.
- **A known message at a new place** brings a flag too. Read there: it
  becomes read. Unread there while the folder has an older copy (a lower
  UID) last known as read: it came back unread (a snooze, or moved away
  and back), and becomes unread. Unread there otherwise: the folder was
  rebuilt or it is one more copy, so the read mark is pushed to it. The
  price: a genuine second copy arriving in the same folder after the first
  was read makes the message unread again.
- **"Mark as unread" marks the newest incoming message.** One unread
  message is what the badge and other clients need; marking all would
  lose which ones were read.
- **An open chat does not read again what was read during the visit**
  (`Visit` in `apps/ui/src/view/read_marks.rs`), or it would undo a mark
  made on the phone at once. The chat menu offers *Mark as read* then.
  New mail ends that: a chat is marked read as a whole.

All of it is one port, `ReadMarkRepo` (since [0040](0040-stars.md)
`MarkRepo`, which keeps stars the same way).

## Consequences

- After the upgrade (migration 0013) every location is "not known", and
  forgetting `highest_modseq` makes the next pass read the flags of the
  newest messages (`flag_window`, 1 000) once. For older mail the first
  "unread" from the server is only recorded; the next change counts.
- Without CONDSTORE another client's marks arrive with the periodic
  refresh (newest 1 000 messages). The wait in IDLE ends in time for it,
  so that is every 10 minutes also when nothing else happens.
- A folder whose UIDVALIDITY changes forgets its flags and queued marks.
  Mail read here is marked read there again; an unread mark that was not
  pushed yet is lost if the server has the message as read.
- A server that answers OK to `STORE`, names no `PERMANENTFLAGS` and does
  not keep the flag makes the message unread again at the next refresh.
  Nothing is done about that.
- Copies in several folders count one by one: the last change wins.
