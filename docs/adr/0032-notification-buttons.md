# 0032. Buttons in notifications

Status: accepted, 2026-12-29. Builds on [0010](0010-desktop-notifications.md),
[0015](0015-notification-click-delegate.md) and [0030](0030-menu-bar-and-login.md).

## Context

A short answer, or none at all, should not need the window. macOS can show buttons in
a notification, one of them with a text field. Such an answer is written where Pulse
shows nothing: no recipients, no address, no lock.

## Decision

### Which buttons

A notice of one new message has *Reply*, *Mark as read* and *Archive*. The last two act
on the whole chat, as in the app.

- *Reply* is there only if the notice shows the message's text. Text that the settings
  hide, or that was encrypted, cannot be answered unread.
- In a group it is called *Reply to all*: the notice names the sender only.
- Every button asks for an unlocked Mac (`AuthenticationRequired`).
- Summaries, reminders and send problems have no buttons.

### What a reply is

`Pulse::reply` sends the text as the chat's composer would: to the same people, from
the same address, signed if it is the first message, and with the time to take it back.
The rules live in the core, so no caller can skip them.

- **The lock decides, and stays.** A closed one encrypts the reply. If that is not
  possible, nothing goes out: a notification cannot ask whether to open the lock.
- The chat's draft is something else and stays.
- Once the reply is queued, the chat is marked read. A failure of that is ignored: an
  error would have the text kept and sent twice.
- If it is not queued, a notice says *Not sent*, without the text, and the client puts
  the text into the chat's draft, after what is there.

### Who does the work

macOS returns the button's identifier and the notice's. `OnNoticeResponse` replaces
`OnNoticeClick`: a click still goes to the window, a button into a queue, which a task
on Pulse's own runtime empties. Not the UI: it stands still while its window is closed.
The queue also keeps the button that started Pulse.

A composer that shows the draft would save its own older text over a reply put back.
`DraftKeeper` therefore remembers which composers are behind their stored draft. They
are neither edited nor saved nor sent until they have loaded it again. The page of a
closed window may stand still while it holds the draft lock. So putting a reply back
waits for the lock five seconds at most, and no other button waits for that.

## Consequences

- The delegate stays the one file with `unsafe`; the bindings' calls for buttons are
  safe.
- The buttons are registered before each notice, in the language of that moment. This
  also renames those on notices shown before.
- A reply goes to whoever the newest message in the group names, as in the composer,
  even if that message came after the notice.
- If the chat is gone when the user answers, the notice says *Not sent* and the text is
  lost: there is no draft to keep it in.
- A button pressed while Pulse is not running starts it, with its window. If Pulse
  cannot start, or quits in the moment after a press, what was pressed is lost.
- How the buttons look is up to macOS. Real ones are checked by hand
  (`apps/client/README.md`): the framework needs an app bundle.
