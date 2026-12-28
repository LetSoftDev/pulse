# 0019. Mail deleted by another program leaves Pulse

- Status: Accepted
- Date: 2026-12-23

## Context

The provider is the source of truth for mail (spec §03). Pulse took over
new mail and flags, but a message deleted on the phone or in webmail
stayed in Pulse for ever.

IMAP says only that a UID is no longer in a folder. The message may have
been deleted, or filed in a folder Pulse does not sync, or the server may
be holding mail back. A wrong guess removes mail the user still has from
their view; keeping a deleted message is the smaller harm.

## Decision

- **When.** On the first pass of a connection, and when the folder's count
  grew by less than its UIDNEXT. Then Pulse asks for every UID of the
  folder and compares it with what is stored. A list shorter than the
  folder's own count is ignored.
- **Where did it go.** Each missing message is searched by Message-ID in
  the folders the server lists now:
  - in any folder but Trash and Junk: it was filed. It stays, and Pulse
    remembers the new place (its files are fetched from there);
  - only in Trash or Junk: it was deleted;
  - nowhere: deleted, if every folder answered and the same search finds
    a message known to be in the folder. Never at Gmail, which can hide
    older mail from IMAP ("Limit IMAP folders to contain no more than").
  - Anything else is not known: it stays, and is asked about again on the
    next connection.
- **Never deleted this way:** a message with a send of its own that is not
  finished, and one without a usable Message-ID.
- **What goes.** The message, its files here, and the chat if it is empty
  and holds no draft. Nothing is changed on the server.
- **Bounded.** 25 messages per pass, so new mail does not wait; the next
  pass follows at once.

## Alternatives considered

- **Follow every EXPUNGE:** filing mail would delete it here, and what
  happened while Pulse was closed would be missed.
- **QRESYNC (RFC 7162) VANISHED:** few servers have it, and it says no
  more about where the message went. It could later replace the UID list.
- **Mark messages as deleted and keep them:** more state and more copy in
  the UI, for mail the user threw away.
- **Sync every folder:** answers the question exactly, but downloads all
  filed mail; the spec syncs INBOX and Sent.

## Consequences

- Mail deleted later from a folder Pulse does not sync stays.
- Mail that left while the folder was numbered anew (UIDVALIDITY) stays:
  its old UIDs say nothing.
- The last message of a folder, deleted for good without passing Trash,
  stays: there is nothing left to try the search on.
