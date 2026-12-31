# 0035. Meeting invitations

Status: accepted, 2026-12-31.

## Context

An invitation from Google Calendar, Outlook or Apple Calendar is a message with
a calendar file (`text/calendar`, RFC 5545, 5546 and 6047). Pulse listed the
file as `invite.ics`. What people want to know is when the meeting is, and to
get it into their calendar.

The file is untrusted. A calendar file can carry alarms that open a file or
send mail, links to attachments that a calendar app loads, guests a calendar
app answers by itself, and rules that repeat a meeting every second.

## Decision

- **A card instead of the file.** The chat shows the title, the time in the
  user's time zone, how it is repeated, the place and who invites. The
  message's text stays below. Whatever Pulse cannot read with certainty stays
  a file card: several meetings, a title or time given twice, somebody's answer
  (`METHOD:REPLY`), a rule or a time that does not parse, a file over 1 MiB or
  not in UTF-8. Of one message, at most 10 calendar files are looked into, and
  a file has at most 500 dates and 64 KiB about time zones, so reading it is
  quick.
- **Read on view, stored nowhere.** The calendar files of the messages on
  screen are fetched like photos (ADR 0017): from the user's own mail server,
  into the attachment cache, message by message in one loop with the photos, so
  a refused sign-in is tried once. Old mail works, and the database does not
  change.
- **Pulse writes the file it hands over.** *Open in calendar* gives macOS a
  new file made of the listed properties only (`copy.rs`): no alarms,
  attachments, links, guests or organizer, and no rule by the hour, minute or
  second, neither for the meeting nor for its time zone. The app that opens `.ics` files asks
  the user where to save it; Pulse has no access to the calendar. The sender's
  own file stays download-only: `ics` is not on the list of types *Open*
  takes.
- **Newer versions.** The same `UID` with a higher `SEQUENCE` from the same
  sender address marks the older card as changed; with the same number, the
  later message does if it says something else. Another sender's never does:
  in a thread, anybody could call off a meeting that is not theirs.
- **Time zones.** The zone's usual name first, by the zone database of the
  system (`jiff`), then the rules the file brings (`VTIMEZONE`, Outlook). If
  neither says, the card shows the time as written and says that the zone is
  unknown.
- **Our own reader** of about 500 lines, instead of a new dependency: Pulse
  needs one component and about a dozen properties, refuses what it does not
  know, and has to write the file anew anyway.

## Consequences

- Opening a chat with an invitation downloads that file.
- `From` and the organizer are not proven: the card says "Invited by" with the
  address, as the file says it.
- The card does not say when a repeated meeting ends.
- A cancellation that does not say when the meeting was stays a file, and the
  earlier card keeps its button (RFC 5546 allows it).
- A message with photos and an invitation is fetched once for each kind.
- "Changed" is known only for the messages that are loaded.
- Pulse does not answer invitations, look for free time, or notice that a
  meeting is in the calendar already. Answering (`METHOD:REPLY`) is a step of
  its own.
- `pulse-mime` reads the system's time zone database, its one use of files.
