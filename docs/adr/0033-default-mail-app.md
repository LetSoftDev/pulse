# 0033. Pulse as the default mail app

Status: accepted, 2026-12-29. Builds on [0030](0030-menu-bar-and-login.md) and
[0032](0032-notification-buttons.md).

## Context

A link to an email address (`mailto:`, RFC 6068) opens the Mac's default mail app. Any
website or program can make one and put a recipient, more recipients, a subject and a
text into it. Pulse has no subject field, writes to one person and has no empty letter to
fill in: everything belongs to a chat.

## Decision

### Becoming the default

`Pulse.app` says in its `Info.plist` that it opens `mailto:`. It becomes the default only
when the user presses the button in Settings; Pulse never asks for it by itself. macOS may
ask the user once more. There is a button and no switch, as macOS knows no "none": to stop,
the user picks another app. An app that is not installed (`cargo run`, or one macOS runs
from a random folder after the download) does not show the row.

### Following a link

`MailtoLink::parse` in the core decides what is taken. The link opens *New chat* with the
address and the text filled in. The user sees who they write to, picks the address to write
from and starts the chat; only then is the text added to the chat's draft
(`DraftKeeper::append`), after what is there.

- **Not straight into a chat.** A stray click would leave an empty chat behind, and an
  address chosen by a website would be seen last.
- **The subject is the first line of the text.** That is where a new chat's subject comes
  from anyway. In a chat that goes on, the message keeps the subject of the conversation.
- **One recipient.** Of several the first is taken, and the pane says that not everyone is
  filled in, blind copies included. An address with characters that are not seen, or too
  long to be read in the field, is not taken: it could look like another.
- **Nothing else.** Other fields are ignored, `attach` above all. What cannot be seen
  is removed from the text, long gaps and long texts are cut.
- With no account yet the link waits until there is one.
- While a dialog waits for an answer the link only shows the window.

### How it arrives

`tao` reports the link as `Event::Opened`. The client reads it in the event loop's handler,
not in a component, as the link that starts Pulse comes before the window is there. A
`watch` channel keeps the last one until the UI reads it, as for clicks on notifications.

## Consequences

- No link sends anything.
- Links to addresses inside an original (ADR 0014) come back to Pulse once it is the default.
- A form that is open in the right pane is replaced, as it is by *New chat* in the menu.
- Asking macOS and following a real link are checked by hand (`apps/client/README.md`):
  both need the built app.
