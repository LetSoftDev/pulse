# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org).

## [Unreleased]

### Added

- An app lock: *Settings → General → Lock Pulse*, off until you turn it on. Pulse then opens
  only with Touch ID or the password of the Mac: when it starts, after 1, 5, 15 or 60
  minutes without use, and after *Lock Pulse* (⌘L). Mail goes on coming and going; notifications
  say only that something came. What you were writing is still there afterwards.
- Stars: *Star* in the menu of a message marks it, here and in Gmail and other programs, and a
  star put there shows in Pulse. The star beside a search field shows only starred messages,
  in every chat or in the open one. For mail Pulse has already, the stars of the newest
  1 000 messages in each folder come after the update.
- Templates: texts you send often, made in *Settings → Templates*. Type / in an empty
  message, or choose *Insert Template…* in the *Chat* menu, find one by its name or text
  and press Enter: it goes into the message, which you send yourself. They stay on this Mac,
  in the encrypted database, and are part of an export.
- Printing: *Print…* in the menu of a message prints its text with who, when and the names
  of its files; in *Show original* (also ⌘P) it prints the message as its sender laid it
  out. macOS's print window saves it as a PDF too. Blind copies are not printed.
- A warning if somebody writes from a new address under the name of a person you know: one you
  wrote to, or have in macOS Contacts. The chat shows both addresses and asks who it is:
  *It's the same person* merges them, *It's fine* ends the warning, and so does an answer. The
  chat list says *New address*, and the notification starts with the address. Names of
  one word are not checked.
- *Show original* counts tracking pictures (tiny or hidden ones) and never loads them, also
  after *Load remote images* and for senders whose images you always load.
- Reactions: an emoji somebody puts on a message in Gmail, Fastmail or another program that
  follows RFC 9078 stands on the message instead of coming as a mail of its own. It moves
  the chat up, but is nothing unread. Put your own from the row that appears over a message;
  *+* there, or *React…* in the message's menu, opens all emoji, with a search in English and
  Russian, the ones you used last and a skin tone. *Undo* is there for a few seconds. People
  whose mail program knows no reactions get a short mail: "Anna reacted 👍 to: …". On an encrypted message only a signed reaction is shown, and yours goes out
  encrypted. Works for mail that arrives from now on.
- Names and photos from macOS Contacts: *Settings → General*, off until you turn it on, and
  then macOS asks for the permission. People have the names you gave them, in the chat list,
  the chat, *People* and notifications; the address stays next to the name. *New chat* also
  finds contacts who never wrote. Pulse only reads the contacts, keeps them in memory and
  never puts these names into mail.
- One chat for a person with several addresses: *Merge with…* in the chat's menu or on the
  person's card. The mail of both addresses is then in one chat, old mail too, and a line
  shows where the address changes. *To* above the message says which address the answer
  goes to and changes it. *Separate* on the card in *People* undoes it. Nothing changes on
  the mail server.
- Meeting invitations show as a card in the chat: what, when in your time zone, where and
  who invites. *Open in calendar* hands the meeting to your calendar app, without the
  sender's alarms and attachments; you save it there yourself. A cancelled meeting and one
  changed by a newer message say so.
- Blocking a sender: *Block…* in the chat's menu, or in the menu of a message to several
  people. New mail from the address goes straight to the archive, without notifications,
  and so does the chat. Nothing changes on the mail server and the sender does not know.
  *Unblock* in the chat or in Settings brings the chats back.
- *Copy code* under a message with a sign-in code: the button shows the code and puts it
  on the clipboard. It is there only if the message itself calls the number
  a code; in any doubt there is no button.
- Keys for the open chat, in the new *Chat* menu: ⌥⌘↓ and ⌥⌘↑ go to the next and the
  previous chat of the list, ⌘R to the message field, ⌃⌘A archives the chat or brings
  it back, ⇧⌘U marks it unread or read. ⌘, opens Settings.
- The subject in a chat: a line over the message where it changes, so one conversation is
  told from the next. Newsletters and forwarded messages show theirs too.
- Pulse can be the Mac's default mail app: *Settings → General*. A link to an email
  address then opens *New chat* with the address and the text filled in. No link sends
  anything by itself.
- Buttons in the notification of a new message: *Reply* without opening the window,
  *Mark as read* and *Archive*. *Reply* is there only if the notification shows the
  message's text. A reply that cannot go out is kept in the chat's draft.
- Several addresses in one mailbox: add them in the account's settings, *Other
  addresses*. Pulse answers from the address that was written to, *From* above the
  message changes it, and old messages move from false groups into the right chats.
  Encrypted messages still go out from the main address only.
- A signature for each account. It goes under your first message in a chat, and the
  message field shows it before you send.
- Pulse stays in the menu bar when its window is closed: a softly blinking dot on
  the icon says that there are new messages, its menu how many. The dot stands still
  with *Reduce motion* in the system settings. *Quit Pulse* there or ⌘Q ends
  it.
- Pulse starts when you log in, without its window. *Open at login* in Settings
  turns that off.
- Colours in Settings, *Appearance*: three light themes (Classic, Mono, Sky),
  three dark ones (Graphite, Midnight, Ink) and twelve accents, with a preview.
  Both colour the whole app, the logo in it included.
- An accent of your own: the first circle under *Accent colour* opens a picker
  with a plane of hues, the brightness and the code of the colour. Your messages
  can have a colour of their own there, or a gradient of two. Text turns dark on
  bright colours, and Pulse changes a shade a little where it would be hard to
  read.
- End-to-end encryption, experimental and off until you turn it on in Settings:
  Pulse makes a key for the account and reads mail encrypted for it (OpenPGP),
  with its files. A message says that it was encrypted and whose key signed it;
  one that cannot be read says why and offers *Decrypt*. Forwarding such a
  message asks first, and notifications never show its text. The key is part of
  the encrypted export.
- Encrypted messages can be sent too. Once encryption is on, your public key goes
  along with every message, and once Pulse has a person's key a lock stands next
  to the text. Closed, it encrypts the text, the subject and the files, and stays
  closed until you open it: if a key is missing, nothing goes out and Pulse says
  why. An encrypted message is forwarded encrypted where that is possible.
- A person's card shows how things stand with their encryption key: compare the
  numbers with them, or load their key from a file. If another key comes, nothing
  goes out to them encrypted until you say which one is right. In Settings you
  can save your public key as a file and replace your key; the old one still reads
  old mail.
- Encrypted chats notice more forgeries: an old signed message sent again, or put
  into another message, has a wrong signature, and a message that came without
  encryption says so. An answer quotes an encrypted message only to those it was
  written to.
- Search shows the message it found, with its date, and opens the chat at it.
  Every chat is listed once, so one full of matches hides no other.
- Search filters: whose messages (yours or one of those who wrote what was
  found), from when, and only with files.
- A *Files* tab: the files of every chat, sent and received, by month, with a
  search by name and sender. Open or save a file, or show it in its chat.
- *Send later*: the clock next to *Send* holds a message until this evening,
  tomorrow or Monday morning, or a day and time you pick. It stands in the chat
  with the time it goes out and *Undo*. It goes out only while Pulse is running:
  missed by up to 12 hours it goes at the next start, later than that it waits
  for you as *Not sent*. Removing an account warns about such messages.
- *Remind me…* in the chat menu puts a chat away until this evening, tomorrow,
  in three days, in a week or on a day you pick. It comes back on time with a
  notification, marked *Reminder*, or *No reply* if the last message is yours;
  new mail brings it back earlier. Exports keep reminders.
- *Unsubscribe* in the chats of newsletters. Pulse finds out from the
  newsletter's own mail how to leave it, shows which site the request goes
  to, and sends it only after you agree. If the newsletter wants you on a
  web page, Pulse opens it in your browser.
- The menu bar speaks the app's language and has *New Chat* (⌘N), *Search*
  (⌘F: in the open chat, or in all of them) and *Search All Chats* (⇧⌘F).
- The Dock icon shows how many unread messages your chats have; archived
  and muted chats, other mail and newsletters are not counted.
- Drop files anywhere on an open chat to attach them, or paste a screenshot
  or copied files into the message.
- Chats can be pinned to the top of their list and muted, from the chat menu.
  A muted chat shows no notifications, and its unread count is grey. Exports
  keep both.
- Undo send: a message goes out 5 seconds after you send it, and *Undo* under
  it brings it back into the composer, also while it waits for the network.
  Closing Pulse sends it at once. Settings can turn the wait off.
- A right click on a chat in the list opens its menu: mark as read or
  unread, archive, move, delete. Deleting from there names the chat, and a
  failure shows above the list.
- People shows when you last wrote with someone, lists programs that send
  automatic mail apart, and has a card for each person: since when you
  write, their address with a copy button, and the files you exchanged.
- Settings are grouped into cards, each choice says what it does, an
  account's actions are in its menu, and deleting all data has a place of
  its own.
- The welcome screen shows what a mail conversation looks like in Pulse.
- Mail deleted in another program, or moved to Trash or Junk there, leaves
  Pulse too. Mail that was only filed in another folder stays.
- *It arrived* on a message whose status is unknown, when you know that it
  got through.
- Settings say how many messages of an account Pulse could not read.
- A report that your mail was not delivered shows up in Chats, not among
  the newsletters.
- Choose how much mail an account downloads: 30 or 90 days, a year, or all
  of it.
- *Edit* on an account in Settings changes your name, the history, the
  password and the servers. New servers are tried before they are saved;
  more history is downloaded from where it ended.
- A chat shows the address behind the name, a thread says who wrote each
  message, and the composer names everyone who gets the answer. A name that
  holds someone else's address is not shown as a name.
- Messages in a chat stay one thread, with a subject, in the other person's
  mail program.
- Mail that reuses the Message-ID of another message is shown, not taken for
  a copy.
- Mail is checked at once when the computer wakes from sleep.
- *Send again* on a message that may have gone out looks into Sent first, so
  it is not sent twice.
- Adding an account checks the outgoing server too, and says so when only
  that one refuses. An account whose mail cannot go out shows it above the
  chats and in Settings; a message that was not sent says why, and one that
  waits for another try no longer claims to be on its way. Signing in again
  sends what waited at once.
- Pulse finds the mail servers of an address: it knows the large services,
  reads the settings a mail service publishes for its domain, and tries the
  usual server names. Servers of another company are shown before the
  password goes there.
- A file being sent shows how much of it is out, and can be cancelled until
  the mail server has the whole message: it goes back into the composer.
- Photos show in the chat: JPEG, PNG, GIF and WebP up to 15 MB are loaded
  from your mail server and drawn small, in messages and in the composer. A
  click opens the photo, the corner button saves it.
- New screens for connecting mail: choose the provider, wait for the
  browser (open it again or cancel), or sign in with a password. A refused
  password is marked at its field, and the server settings open by
  themselves when a server cannot be reached.
- The message you are answering is outlined; a message with many files
  shows the first two and *Show more files*.
- Forward a message: choose who to, add your own text if you like; its
  files go along.
- Delete a whole chat from the server: after a question, its messages go
  to Trash there and the chat leaves Pulse. Never while a message in it is
  not sent yet.
- Mark a chat as unread, here and on the server. Mail you mark unread in
  another mail app becomes unread in Pulse too.
- Pulse.app has its icon.
- Cargo workspace, engineering rules, CI.
- Mail is grouped into conversations: one chat per person, and threads for
  mail with several people. Subjects are never used to group mail.
- Automatic categories (Chats, Other mail, Newsletters); a category you
  choose yourself stays until you reset it.
- The same message seen in several folders, or synced again, is stored once.
- Sending rules: temporary failures are retried with backoff; mail whose
  result is unknown (the connection dropped after sending, or Pulse stopped
  mid-send) gets an "uncertain" status and is never sent again
  automatically, so you are not surprised by duplicates.
- All local data is encrypted at rest; a wrong key or a tampered file is
  reported as an error.
- The data directory and the files in it are readable only by your OS
  user account.
- A message with a malformed `References` header is stored with its valid
  references instead of stopping the folder's sync.
- Offline full-text search across all messages, with prefix matching and
  Latin accents ignored (`cafe` finds `café`). `е` and `ё` count as the same
  letter (`отчет` finds `Отчёт`), and so do Greek letters with and without
  accents. Search can be limited to one account.
- Received mail is read correctly: encoded headers, Cyrillic charsets
  (KOI8-R, Windows-1251, ISO-8859-5, CP866, Mac Cyrillic) and Asian ones,
  HTML-only mail, attachments (with safe file names), mailing lists, and
  mail without a Message-ID. A reply shows only what its sender wrote; the
  quoted history from Gmail, Outlook and Apple Mail is kept separately.
- Replies thread under the original and quote it; forwards carry the
  original message. Sent mail is queued in a persistent outbox and shows
  "Sending" until the server accepts it.
- Mail built to crash or stall the app (very deep nesting, hostile HTML)
  is read within limits, messages over 32 MiB are refused, and a message's
  stored text is capped at 1 MiB. HTML over 2 MiB (without inline images)
  is not kept; the original .eml is offered instead.
- Building Pulse needs Rust 1.100.1 (ADR 0006).
- Accounts can log in with a user name that differs from the address, and
  their settings can be changed after setup.
- Architecture overview, decision records (ADR 0001–0004) and a threat
  model draft.
- Pulse can talk to mail servers: IMAP and SMTP over TLS only, checked
  against your system's trusted certificates. A server that refuses an
  encrypted connection is reported, never used unencrypted.
- Sign in to Gmail and Outlook in your browser (OAuth): Pulse never sees
  your password. Other servers use a password or an app password.
- Passwords and sign-in tokens are kept in the macOS Keychain, never in
  Pulse's files or logs.
- When the connection drops while a message is being sent, Pulse tells
  "not sent" (safe to retry) from "may have been sent" (never re-sent on
  its own).
- Mail syncs in the background: new mail arrives through IDLE, history is
  loaded back to the account's window, and mail read elsewhere becomes read.
- Large messages show their text and list their attachments instead of
  being skipped; messages that cannot be read are recorded and tried again
  a few times, never retried forever, and a server in trouble never makes
  Pulse skip mail.
- Sending works from the outbox: offline mail waits without using up
  retries, a cancelled message returns to the composer as a draft, and a
  copy is saved to Sent on servers that do not do it themselves.
- Blind copies (Bcc): recipients get the mail, but no copy of it shows
  them; Pulse keeps the list for you.
- Each conversation keeps a draft.
- Desktop notifications for new mail and for messages that were not
  sent: by default they show the sender and the start of the text; you
  can choose the sender only, or no content, and switch each category
  (Chats, Other mail, Newsletters) on or off. Many messages at once give
  one summary. macOS keeps shown notifications in its own unencrypted
  history, which is why the content can be limited.
- Settings for notifications and an attachment cache limit (2 GB by
  default).
- Pulse runs as one instance per data folder, opens its encrypted data
  with a key kept in the macOS Keychain, and tells apart a missing key, a
  wrong key and a keychain that refused access instead of starting
  over.
- Logs are kept in a local file for a week, without mail content,
  addresses or passwords; a crash records only where it happened.
- The chat list and conversations no longer wait for a long sync write.
- Attachments are downloaded when you ask, also from large mail that was
  stored without them, and kept encrypted within the attachment cache
  limit: the least recently used go first and can be downloaded again.
- The original of a message can be saved as an `.eml` file.
- Reading a conversation marks its mail read on the server too, also if
  Pulse was offline or restarted in between.
- Messages can be deleted on the provider: they are moved to its Trash
  (Gmail included), never while a send may still be going out.
- Removing an account shows its progress, hides the account at once, and
  finishes after a crash or restart.
- The macOS desktop app (`cargo run -p pulse-client`): a welcome screen,
  adding Gmail, Outlook or any IMAP account, chats in three categories
  (Chats, Other mail, Newsletters), search, conversations with day
  separators, a "New" marker and file cards, replies with a quote,
  sending text and files (up to 25 MB each), "Try again" for messages
  that were not sent, saving files and original messages to Downloads
  (never overwriting), signing in again when an account needs it, light,
  dark and system themes, and English and Russian. A conversation is
  marked read only while the window is in front. When Pulse cannot start
  (already running, keychain refused, key missing or wrong) it says why.
- The interface uses the bundled Inter font.
- New chat: write to anyone by name or email address (they don't need
  Pulse), and a People tab listing your contacts with search.
- A chat menu: archive and unarchive a chat (with an archive list under
  each category), move it to Chats, Other mail or Newsletters, or let
  Pulse sort it again.
- Delete from server on a single message, after a confirmation: it moves
  to the provider's Trash and leaves Pulse.
- Search inside a chat: choosing a hit scrolls back to the message and
  highlights it.
- Forwarded messages are shown as a card with the original sender, date
  and text.
- Show original: a message as its sender wrote it, cleaned of scripts and
  shown in an isolated frame; remote images stay off unless you load them
  for that message or always for its sender (Settings lists the senders).
  Pictures inside the message itself are shown.
- Open attachments in another app (documents and media only). The file is
  written to a private folder, marked as downloaded so macOS checks it,
  and removed when Pulse closes or starts.
- Settings: what notifications show and which categories notify, the
  attachment cache limit, removing an account (with progress and a
  warning about messages that may or may not have been sent), encrypted
  export of your settings, accounts (without passwords), contacts,
  categories and drafts, import of such a file on the welcome screen,
  and deleting all of Pulse's data on this Mac.
- Notifications are worded in the app's language and follow a language
  change at once.
- Clicking a notification opens its conversation.
- `cargo xtask bundle` builds an ad-hoc signed `Pulse.app`, so real
  notifications can be tried on the Mac that built it.
- Your messages show a small clock next to their status until they are sent, then a
  check mark.

### Fixed

- The people in *New chat* and *Forward* appear as mail comes in; the list stayed empty
  when it was opened during the first download.
- Fast typing, a password manager or dictation no longer lose letters in the text
  fields while Pulse is busy, nor after a password was refused.
- The menu of a message near the bottom of the chat is no longer cut off by the
  message field.
- After *Reply* you can type at once: the cursor is in the message field.
- Escape closes a menu that was opened with the mouse too.
- A person keeps their name when a mail program, Pulse included, writes their
  address in its place.
- The message about an unreachable mail server names the port too as a thing to
  check.
- The notes under the notification switches say what the categories hold: receipts
  and sign-in codes are in Newsletters, not in Other mail.
- A message deleted moments after it arrived is moved to Trash on the server too;
  sometimes it only disappeared from Pulse. Its files and its source open at the
  first try.
- Files in large messages show their own size, not the third larger one they have
  on the way.
- A message dated in the future no longer stays on top of the chat list until that
  date: it has the time at which the server received it.
- Text after a `<` that starts no tag, as in `I <3 you`, no longer disappears from
  messages written in HTML.
- The *+* next to the text opens a dialog in which files can be chosen, several at
  once; all of them were grey before.
- In the narrowest window the chat list and its tabs no longer disappear, and
  the mail server's name in the account settings is not cut off.
- A message taken back before it was sent still answers the message you were
  replying to.
- The menus behind *⋯* no longer close while the pointer moves to them. They
  close when you choose something, click beside them or press Escape.
- Mail that arrived in the instant Pulse began to wait for new mail could
  show up much later, at the next check.
- The log holds only Pulse's own lines: other parts could write a mail
  server's name into it.
- Pulse does not start over with an empty database when the old one was
  emptied or deleted: before, the next start removed the stored files too.
- Removing an account takes its notifications off the screen.
- Quitting while an account is being checked leaves no password in the
  keychain.
- Signing in to Gmail or Outlook no longer shows your address to other users
  of the Mac in the list of running programs.
- Pictures of originals, and cookies of their servers, are deleted from the
  disk when Pulse closes. They load over an encrypted connection only.
- Going back while a mail server does not answer ends the sign-in at once;
  before, the password stayed in the keychain until the timeout.
- Arrows and other special characters no longer show as `â–¾` in the window.
- A reply whose quoted mail is not in the chat now offers it under the text
  ("Quoted text"); a reply with no text of its own no longer looks empty.
- A server that refuses a search is asked again: before, an account's older
  mail could stay unloaded, and Sent could get a second copy.
- Long items of the chat menu no longer wrap into each other.
- Signing in through the browser no longer hangs when many other
  connections reached Pulse's sign-in page at the same moment.
- New mail that arrived just before Pulse started waiting for it no longer
  waits for the next change.
- One account that cannot send, or a queued message that cannot be read,
  no longer holds up the messages of other accounts.
- A server that refuses to send message data (throttled or over quota)
  no longer gets your mail marked as unreadable; Pulse waits and retries.
  Its connection is also no longer dropped and reopened after every refusal.
- Removing an account no longer hangs when its server stops answering
  in the middle of sending.
- A wrong password no longer makes the outbox retry signing in every few
  seconds, which could get the account locked.
- Text you typed while a message was being sent stays in the composer.
- A blind-copy list in mail someone else sent is not stored or shown.
- Encrypted files nothing refers to any more (left by a crash or an
  attachment never saved in a draft) are deleted at start.
- A message Pulse cannot read stops being retried after its last try,
  even if it is found again.
- Quitting while a message waits for the keychain or a sign-in refresh
  no longer marks it "uncertain": it is sent after the restart.
- A single message the server refuses to send no longer stops an
  account's sync; a folder the server will not serve no longer holds up
  the others.
- Mail a server held back during a short outage arrives within minutes
  instead of a day later.
- A background worker that crashes is started again; a message being
  sent at that moment is marked "may have been sent", never sent twice.
- Two settings changed quickly one after the other no longer undo each
  other.
- Text typed just before the window closes is kept in the draft.
