# Pulse architecture

Pulse is a local-first email messenger: mail stays on the user's device and
with their mail provider. This page is the map. The binding rules are in
[ENGINEERING.md](ENGINEERING.md) and the reasons behind the big choices in the
[architecture decision records](adr/README.md). What can and cannot go
wrong security-wise is in [threat-model.md](threat-model.md).

References used across the docs and code:

- **spec §N**, **TZ §NN** and **AC-NN** are sections and acceptance criteria of
  Letsoft's product documents, and **UNN** is a decision in one of its plans.
  They are not in this repository and only say where a rule comes from: what a
  contributor needs is here, in the ADRs and in the code.
- **Milestones**, in the order they were built:
  - M1 Foundation: workspace, domain core, crypto, encrypted storage, search.
  - M2 Mail, in three plans: 2.1 mail data (MIME codec, outbox store,
    folder roles, account-scoped and folded search), 2.2 IMAP/SMTP and
    authentication, 2.3 sync and the outbox, 2.4 the runtime, the facade
    and notifications, 2.5 on-demand server operations (attachment
    download, read-mark push, delete on the server) and storage housekeeping.
  - M3 Client, in two plans: 3.1 the Dioxus desktop app's daily loop
    (accounts, chats, conversations, composer, search, i18n); 3.2 the rest
    of the client: new chat and people, the chat menu and archive,
    search inside a chat, forwarded cards, *Show original*, opening
    attachments, full settings, encrypted export/import, deleting all
    local data, localized notifications and `cargo xtask bundle`.

## Crates

```
apps/client (pulse-client: the macOS binary, the WebView window)
   │  starts the runtime, hands the facade to the UI
   ├──────────────► apps/ui (pulse-ui: screens, components, tokens,
   │                  i18n, view logic; Dioxus without a renderer)
   │                     │  Pulse facade: commands, queries,
   │                     │  CoreEvent stream (and core types)
   ▼                     ▼
crates/runtime (composition root)
   │  opens the data, wires adapters into ports, owns the tokio runtime,
   │  the background tasks, logging and the panic hook
   ▼
adapters ─────────────────────────────► crates/core
  storage ──► crypto                      entities, rules, ports,
  search  ──► storage                     services, events
  mime-parser
  email-engine, authentication
  openpgp
  sync-engine
  notifications
  contacts

crates/e2e-tests (tests only) ──► every adapter
```

Adapters depend on `core` and never on each other, except the two edges
shown (ADR 0001, `ENGINEERING.md` §1). `pulse-crypto` depends on no other
Pulse crate. `pulse-e2e` holds only tests: it wires the real adapters
together against GreenMail, so no adapter needs another even as a
dev-dependency.

| Crate | Role |
|---|---|
| `pulse-core` | Domain model, filing rules, outbox state machine, ports (traits), services, events. No I/O. Feature `testing`: in-memory fakes and the contract suites. |
| `pulse-crypto` | Master key, HKDF purpose keys, XChaCha20-Poly1305 for blobs, Argon2id passphrase files. |
| `pulse-storage` | `open_data_dir` (opens everything below from the master key), `Database` (one SQLCipher connection), `SqliteStore` (the store ports), `FileBlobStore` (encrypted blob files), `PassphraseArchiveCodec` (export files: JSON in `pulse-crypto`'s passphrase envelope, ADR 0013), `delete_data_dir` (the wipe's file part). |
| `pulse-search` | `FtsSearch`: the `SearchIndex` port as FTS5 queries over the encrypted database, with `ё`/`е` and Greek accents folded (ADR 0005). |
| `pulse-mime` (`crates/mime-parser`) | `MailCodec`: the `MimeCodec` port. Parses received mail (bodies, quote splitting, attachments with IMAP part numbers and safe names, list headers), builds new mail, replies and forwards. Bounds the work hostile mail can cause (parser limits in one place, messages over 32 MiB refused, ADR 0006); ingest reads HTML only in linear passes, and `clean_html` (*Show original*) builds it into a budgeted tree and cleans it with `ammonia` (ADR 0014). CPU work: callers use `spawn_blocking`. |
| `pulse-email` | IMAP (async-imap) and SMTP (mail-send, with Pulse's own DATA handling) over rustls; implements `MailTransport`/`MailSession`. ADR 0007. Finds the servers of an address (`ServerFinder`). ADR 0018. Sends a newsletter's unsubscribe request (`Unsubscriber`). ADR 0020. |
| `pulse-auth` | The OS keychain (`SecretStore`) and OAuth sign-in with PKCE and a loopback redirect (`Authenticator`). ADR 0008. |
| `pulse-openpgp` | OpenPGP keys and encrypted messages over rPGP, with Pulse's own rules on what is accepted (`policy.rs`). ADR 0024. `PgpEngine` implements the `OpenPgp` port. |
| `pulse-sync` (`crates/sync-engine`) | Background work through `pulse-core` ports only: one sync worker per account, the outbox worker, the reminder task (ADR 0021), and the `Supervisor` that implements `WorkerControl` and restarts a worker that panicked. |
| `pulse-notifications` | `DesktopNotifier`: the `Notifier` port. Words a `Notice` with the current `SharedNoticeTexts` and hands it to macOS UserNotifications, only inside an app bundle (ADR 0010). Gives notices of new messages their buttons and reports what the user did, with the notice's conversation if it has one, through `OnNoticeResponse` (ADR 0015 and 0032). |
| `pulse-contacts` | `SystemAddressBook`: the `AddressBook` port. Reads names, email addresses and photos from macOS Contacts, only inside an app bundle and only with the user's permission (ADR 0037). |
| `pulse-device-owner` | `SystemOwnerCheck`: the `OwnerCheck` port. Has macOS ask for Touch ID or the password of the Mac (ADR 0041). |
| `pulse-runtime` | The composition root: `PulseRuntime::start`/`shutdown`/`wipe`, `Adapters` (the real ones from `Adapters::system`), `SystemClock`, the tokio runtime (8 MiB worker stacks, 16 blocking threads), `init_logging`, `install_panic_hook`. |
| `pulse-e2e` (`crates/e2e-tests`) | Tests only: sync and send end to end against GreenMail with the real adapters, by hand and through `PulseRuntime` and the facade. |
| `pulse-ui` (`apps/ui`) | The desktop UI without a renderer (ADR 0012): design tokens (`assets/tokens.css`), typed English and Russian strings, view logic as plain functions (dates, chat rows, the timeline, the add-account form, the composer), components, screens, and the containers in `src/app/` that call the facade. Tested headless with `dioxus-ssr` over `FakeCore`. |
| `pulse-client` (`apps/client`) | The macOS binary `pulse`: finds the folders, starts `PulseRuntime` (or picks the start-error screen), opens the `dioxus-desktop` window on Pulse's tokio runtime with a navigation policy for originals, saves files into Downloads and opens attachments in other apps (both quarantine-tagged), runs the wipe, starts at login and stays in the menu bar while the window is closed (ADR 0030), counts the time without use for the app lock (ADR 0041), and saves the pending draft and stops the runtime when Pulse quits. |
| `xtask` | `cargo xtask ci`, `cargo xtask test-integration`, `cargo xtask preview` (every screen as static HTML in `target/preview/`, both languages and themes), `cargo xtask bundle` (an ad-hoc signed `target/bundle/Pulse.app`). Its tests also check `Cargo.lock` (the `html5ever` of `pulse-mime` is `ammonia`'s). |

Each crate's `README.md` says what it may depend on and what it must not do.

## Inside `pulse-core`

| Module | What lives there |
|---|---|
| `model/` | Entities (`Account`, `Contact`, `Conversation`, `Message`, `Attachment`, `OutboxJob`, `FolderCursor`, `Folder`), the ingest types (`IncomingMessage`, `FiledMessage`, `IngestBatch`) and `OutgoingMessage` (new mail, reply or forward). |
| `rules/` | Pure functions: message kind, conversation key, category, which of the user's addresses a message goes out from (`sender`) and where it belongs when those change (`refile`, ADR 0031), which addresses are one person's and which of them an answer goes to (`person`, ADR 0036), who goes by the name of somebody the user knows (`namesake`, ADR 0039), Message-ID normalization and the fallback id (ADR 0003), reply threading and subjects, what a mail is about (`topic`, for the line in a chat where that changes), the lock (`LockState`, ADR 0027), search folding (ADR 0005), inline forwards (`FORWARD_MARKERS`, `split_forward`, shared by the quote splitter and the UI's forward card). |
| `ports/` | Traits adapters implement: the store repos (one `Store`, the outbox, drafts, settings and `ArchiveRepo` included), `BlobStore`, `SearchIndex`, `MimeCodec`, `OpenPgp`, `ArchiveCodec` (export files), `MailTransport`/`MailSession`, `ServerFinder`, `Unsubscriber`, `Clock`, `Notifier`, `AddressBook`, `OwnerCheck` (ADR 0041), and `WorkerControl` (start, stop and nudge the background workers; implemented by `pulse-sync`). |
| `services/` | `IngestService` (files and stores a batch), `ConversationService` (chat list, paging, read, archive, classify, new chat), `SendService` (send now or at a chosen time (ADR 0022), reply from a notification (ADR 0032), retry, cancel), `DraftService`, `AccountService` (add after a checked sign-in, change, remove), `NoticeService` (what a notification may say), `OriginalService` (*Save original*, *Show original*), `UnsubscribeService` (how to leave a newsletter, and the request), `MailReader` and `MailWriter` (decrypt and encrypt around the codec, ADR 0025 and 0027), `KeyService` (the user's own key in `keys.rs`, other people's in `peer_keys.rs`, ADR 0028), `BlockService` (blocks senders, ADR 0034), `JoinService` (joins the addresses of one person, ADR 0036), `AddressBookService` (holds what was read of the user's address book, ADR 0037), `AppLockService` (when Pulse is locked, ADR 0041), `ReminderService` (puts a chat away until a time and brings it back, ADR 0021) and `ExportService` (export and import). |
| `facade.rs`, `pulse_core.rs` | The `Pulse` trait (spec §2.3), the core as the UI sees it, and `PulseCore`, which implements it over the services from `CorePorts`. |
| `views/` | Read models for screens (`ChatListQuery`, `ChatListItem` with its archived and sorted-by-hand flags and its reminder, `AccountView`, `MessageView` with its outbox job, `OriginalView`, `ImportReport`). |
| `events.rs` | `EventBus` and `CoreEvent`: refetch hints for the UI. |
| `testing/` | Fixtures, fakes and contract suites (feature `testing`). |

## How a message flows

1. The sync engine fetches new UIDs of a folder and reads them with
   `MailReader` (which decrypts mail encrypted for the user, ADR 0025, then
   parses it with `MimeCodec::parse`) into `IncomingMessage`s: the new text and the quoted
   history split apart, attachments listed by IMAP part number with safe
   names. It sets `seen` and the folder location itself.
2. `IngestService::ingest` files each one (`FiledMessage::new`: resolved
   Message-ID, direction, kind, conversation key) and calls
   `MessageRepo::ingest` with the folder cursor. It is one transaction, so a
   crash never leaves the cursor ahead of the stored mail.
3. The store skips duplicates (same account and Message-ID; only the new
   folder location is added), finds or creates the conversation, updates its
   counters, unread count and category, and inserts the message. FTS5
   triggers index it in the same transaction.
4. The service publishes `CoreEvent`s (`ConversationsChanged`,
   `MessagesChanged`). The UI refetches the chat list or the open
   conversation through the facade. A subscriber that falls behind gets
   `Resynced` and refetches everything on screen.

Paging a conversation uses `messages_page(conversation, before, limit)`,
where `before` is the oldest message of the previous page (a `MessageId`,
not a date), so messages that share a date are never skipped.

Sending goes through the outbox. The send service has `MailWriter` build the
MIME and stores it as a blob. `MailWriter` encrypts it where the chat's lock is
closed (`rules/lock.rs`, ADR 0027; the store closes it with the first encrypted
message), and reads those bytes back to get the local
copy, so the chat shows exactly what recipients get. Then `OutboxRepo::enqueue` files the copy as `Sending` and
queues its job in one transaction. The worker moves the job through the
state machine in `model/outbox.rs` with `save_job`, a compare-and-set on
the job's state; the message status follows. ADR 0004 explains why an
uncertain send is never retried automatically. Before an encrypted message goes
out, the worker asks `MailWriter::is_for_its_readers` whether it is still
encrypted for the right keys (ADR 0028); if not, it waits for the user.

## Background work

`pulse-sync` runs everything that happens without the user waiting:

- **One sync worker per started account.** It lists the folders, syncs
  the account's plan (Gmail: All Mail; other servers: Sent, then INBOX),
  backfills history down to the account's window, waits in IDLE in the
  folder it synced last, and reconnects with backoff. Its state is the
  account's `AccountActivity`.
- **One outbox worker.** It sends the due jobs of started accounts,
  never re-sends an `Uncertain` job (ADR 0004), and on generic IMAP
  appends the sent copy to Sent once.
- **The `Supervisor`** owns these tasks and implements `WorkerControl`,
  through which the core's services nudge them (`sync_now`,
  `wake_outbox`). Every worker runs on the runtime the supervisor was
  created in, even when the UI starts an account from its own runtime. A
  worker that panics is started again after a backoff; a new outbox
  worker first turns a job left `Sending` into `Uncertain`, so a panic
  never sends twice. The runtime creates the supervisor, starts the
  accounts, and calls `shutdown` before exit.
- **Notices.** New mail that arrives (never history), mail the server
  held back and sent later, and sends that end `Failed` or `Uncertain`
  go to `NoticeService`, which applies the user's settings (content
  level, one switch per category) and leaves hidden fields out; the
  `Notifier` adapter only words and shows them. More than three new
  messages at once become one summary. A notice that cannot be shown is
  logged at `debug` and dropped.
- **On-demand server work (ADR 0011).** Attachment downloads, "Save
  original" and deleting on the provider go through the `MailSessions`
  port: the supervisor runs each task on a second connection per account,
  separate from the sync worker's IDLE, kept for two minutes after the
  last task, with a 15-minute limit per task; `stop_account` and shutdown
  cancel it. Downloads are counted against the attachment cache limit
  and the least recently used are forgotten (`evict_attachments`).
- **Read marks and stars (ADR 0016, 0040).** `mark_read`, `mark_unread`
  and `set_starred` queue the mark in the database
  (`message_locations.seen_pending`, `star_pending`); each sync pass
  pushes the queue first, so a mark made offline or before a restart
  still arrives. The pass then takes over what other clients changed:
  only a change of the server's last known flag (`server_seen`,
  `server_starred`), and
  never while a mark of that message waits.
- **Mail deleted elsewhere (ADR 0019).** When messages are missing from a
  synced folder, the pass looks for each by Message-ID in the other
  folders. What was filed stays and its new place is stored; what is only
  in Trash or Junk, or provably nowhere, is deleted here
  (`forget_gone_messages`). Nothing is changed on the server.
- **Account removal** hides the account at once (`accounts.deleting`),
  deletes it in batches of 500 messages with `AccountDeletion` progress
  events, and is finished at the next start if Pulse stopped part-way.

## Starting and stopping

`PulseRuntime::start(data_dir, adapters)` (blocking, from the app's main
thread):

1. Builds the tokio runtime.
2. Locks the data directory (`pulse.lock`): another Pulse on it is
   `AlreadyRunning`.
3. Reads the master key from the keychain. Refused: `KeychainUnavailable`,
   and nothing but the directory and its lock file exists. Missing with a
   database present: `MasterKeyMissing` (a new key would make the data
   unreadable). Missing with no database: a new key is stored first.
4. Opens the database and blobs (`WrongKey` if the key does not open them).
5. Deletes blob files no row refers to (`collect_orphan_blobs`), before
   anything can write one.
6. Starts the supervisor, the outbox and every stored account, builds
   the facade (`PulseCore`) and finishes account removals a crash left.

`shutdown` stops the workers within their grace period, then the runtime.
The lock is held by the store handles, so the directory stays locked
while any facade handle lives. The app calls `init_logging` and
`install_panic_hook` once before `start`.

Delays are tokio timers and timestamps come from the `Clock` port, so the
tests run the workers on tokio's paused clock with no real sleeps.

From the app's side (`pulse-client`): logging and the
panic hook first (a log failure is reported on stderr and Pulse runs on),
then `PulseRuntime::start` on the main thread. On success the main thread
enters the runtime's handle and `dioxus-desktop` runs the window on it,
so the UI's facade calls run on Pulse's runtime; on a `StartError` the
window shows the screen for its `StartErrorKind` with a *Quit* button.
When Pulse quits, the event loop's `LoopDestroyed` runs
`Closing::close`: from a new thread (so the outbox gets its grace
period) it saves the composer's pending draft (at most 2 s) and calls
`shutdown`; then it empties the opened-files folder and drops the log
guard; `tao` then exits the process. WebKit's folders are deleted just
before the log guard goes (and at start, for a run that crashed). After a
wipe there is no runtime left to stop: quitting waits for a wipe still
running (see *Deleting all local data* below).

The UI never reads the system clock or the file system: the client passes
`SystemClock`, the local time zone, the system language, a `Platform`
(`save_download`, `open_file`, `wipe`, `quit`, …) and the
`DraftKeeper` in `AppEnv`. Core events are only hints: each
bumps a generation signal that reloads the affected view
(`view::refresh::refresh_for`).

## The client's flows (milestone 3.2)

**Export and import (ADR 0013).** *Export…* in Settings › Your data:
the passphrase twice → `Pulse::export(passphrase)` → `ExportService`
reads the rows in one store read (`ArchiveRepo::archive_rows`: settings,
accounts not being deleted, contacts, manual categories and pending
choices, drafts with their conversation keys, blocked, confirmed senders, templates, joined addresses), refuses an export whose
draft files would pass 256 MiB, reads the draft files from the blob
store, and seals the `Archive` through the `ArchiveCodec` port
(`PassphraseArchiveCodec`: NFC passphrase, JSON, `pulse-crypto`'s `PLSP`
envelope, on the blocking pool). The UI saves the bytes as
`Pulse export YYYY-MM-DD.pulse` in Downloads. Import is offered on the
welcome screen only: the picked `.pulse` file (refused over 256 MiB
before it is read) and the passphrase → `Pulse::import(bytes,
passphrase)`, refused while any account exists → open → new account ids
and no secrets → draft files into the blob store → `ArchiveRepo::restore`
in one `BEGIN IMMEDIATE` transaction → the accounts' workers start (they
show *needs sign-in*) → `AccountStateChanged` and `ConversationsChanged`.

**Pending choices.** Restore puts manual categories into
`conversation_choices` and creates conversations only for drafts. Every
path that creates a conversation (ingest and the outbox's local copy,
*New chat*, restore) goes through one helper per store
(`store/choices.rs::new_conversation` in SQLite) that takes the pending
choice for its key as a manual category before the first message is
applied, and deletes the row. Archived flags are not exported: synced
mail un-archives.

**Blocked senders (ADR 0034).** `BlockedSenderRepo` keeps the addresses and says when a
conversation is quiet: only blocked senders write in it. Every write that stores a message
or makes a conversation keeps quiet ones in the archive (`store/blocked_senders.rs` in both
stores); `NoticeService` leaves their mail out.

**Reactions (ADR 0038).** An emoji on a message is a `Message` with `reaction` set. Which
message it stands on is looked up at every read (`store/reactions.rs`, `State::target_of` in
the memory store), never stored; one that stands on none is shown as a message.
`services/message_views.rs` puts them on the page, `view/reactions.rs` words them,
`view/emoji.rs` knows all emoji to choose from, and
`services/react.rs` sends one. `pulse-mime` `reaction.rs` reads and writes both formats.

**Names from the address book (ADR 0037).** `AddressBookService` keeps the last `PeopleBook`
in memory. The facade's views keep the names from mail; the UI takes the book
(`Pulse::address_book`, again on `AddressBookChanged`) and puts its names and photos over
them while it draws (`view/names.rs` for the timeline, the `book` parameter elsewhere). So a
name from the book is never stored or sent. `app/address_book.rs` says when to read it.

**One person, several addresses (ADR 0036).** `JoinedAddressRepo` keeps which addresses the
user joined. A direct chat has the key of the person's main address, so every lookup and
filing by address goes through it (`store/joined_addresses.rs` in both stores), and nothing
that reads a chat knows about it. `rules::receiver` says which address a message goes to;
the composer asks for it, shows it and sends with it.

**A known name on a new address (ADR 0039).** `services/namesakes.rs` gathers whom the user
knows (`rules::KnownPeople`) at every read; `ConversationService` puts the result into
`ChatListItem::namesake`, `NoticeService` the address into the notice. Only *It's fine* is
stored (`ConfirmedSenderRepo`). In the UI: `app/namesakes.rs`.

**Templates.** The user's own texts for messages (`Template`, `TemplateRepo`), which belong
to no account. In the UI, `app/templates.rs` has both sides: the form in Settings, and the list
over the message, which a slash in the empty text or the menu bar opens. A template becomes text of the
draft like anything typed, so nothing about it is known to sending.

**Previews in the chat (ADR 0017, 0035).** `app/previews.rs` asks for the photos and the
invitations of the loaded messages, newest first, one message after another:
`Pulse::photo_previews` and `Pulse::invitations` → `AttachmentService` takes the files from
the cache or the mail server → `MimeCodec::photo_preview` or `read_invitation`. Nothing is
stored but the downloaded files. `view/meetings.rs` puts the invitations on the bubbles in
place of their files; *Open in calendar* → `Platform::open_meeting` with the file Pulse wrote.

**Show original (ADR 0014).** The message menu's *Show original* →
`Pulse::original_message(id, RemoteImages::Blocked)` → `OriginalService`
reads the stored message: HTML goes through `MimeCodec::clean_html`
(budgeted `html5ever` tree, written out, `ammonia` policy, on the
blocking pool) → `OriginalView::Html`; plain mail gives its text and
quote; HTML too large to store gives `Omitted`. The UI wraps it in a
document with a CSP `<meta>` (`view::original::frame_document`) and
shows it in an `iframe` with an empty `sandbox` over the conversation,
which stays mounted. *Load remote images* asks again with `Allowed` for
this message only, tracking pictures never (`trackers.rs`); *Always load from …* remembers it for the sender
(`Pulse::remember_sender_images`, `ImageSenderRepo`), and the pane asks
`Pulse::sender_images` before each cleaning. Settings lists the
remembered senders (`Pulse::image_senders`). Pictures the message carries itself (`cid:`) are
counted by the first cleaning; the pane then calls
`Pulse::embedded_images` (the raw message from the server →
`MimeCodec::embedded_images`) and cleans again with them, as `data:`
URLs. The client's navigation handler allows only
`about:srcdoc`/`about:blank`; `dioxus-desktop` sends `http(s)`/`mailto`
links to the system browser.

**Opening an attachment.** A file card offers *Open* only when
`view::files::opens_safely(name)`. The UI composes
`attachment_content(id)` (download if needed) with `Platform::open_file`;
the client checks the allow-list again, writes the file 0600 into a
fresh random 0700 folder under `~/Library/Caches/pulse-open-files`, tags
it with `com.apple.quarantine` through `/usr/bin/xattr` (failing closed)
and runs `/usr/bin/open <path>`, all on the blocking pool, without a
shell. The folder is emptied at start (once this Pulse holds the data
lock) and at close.

**Deleting all local data (the wipe).** Settings › Your data › *Delete
all data on this Mac…* → a danger dialog → `Platform::wipe`; while it
runs the dialog is busy and the rest of the window `inert`. The client
takes the runtime from the slot it shares with the close handler and
runs `PulseRuntime::wipe(scope)` on a plain thread (never
`spawn_blocking`): stop the supervisor and abort the background
removal task, delete every account's keychain entries, its sign-in and its
encryption key (accounts being
removed too) and, with `WipeScope::WithMasterKey` (unless
`PULSE_DATA_DIR` is set), the master key, counting failures; shut the
runtime down; `pulse_storage::delete_data_dir` (only Pulse's own files,
never recursive, no symlink followed). Then the client empties the
opened-files folder, removes the launch agent, drops the log guard and deletes only
`pulse.YYYY-MM-DD.log` files. Pulse quits (after telling how many
keychain entries were left, if any); WebKit's folders are deleted last,
on `LoopDestroyed`, when the WebView is gone.

**Localized notices.** `pulse_notifications::SharedNoticeTexts` (an
`Arc<RwLock<NoticeTexts>>`) is created by the client in English, handed
to `Adapters::system` and kept. The client's `SystemSide` copies the words
of the app's language into the shared table when Pulse starts and whenever
the language changes, and the notifier reads the current ones for each
notice.

**Without the window** (ADR 0030). Closing the window hides it; Pulse runs on
in the menu bar until it quits. The UI stands still while nobody sees its
page, so the client itself reads the unread messages, the language and the
login switch through the facade (`background::watch`, after
`ConversationsChanged`, `SettingsChanged` and `Resynced`) and shows them on
the main queue: the menu bar icon, the Dock number, the menus, the launch
agent. macOS starts Pulse at login with `--at-login`: without its window.

**Notification clicks** (ADR 0015). macOS tells the `NoticeDelegate` in
`pulse-notifications`, which reads the conversation id from the notice's
identifier and calls the `OnNoticeResponse` the client gave to
`Adapters::system`. That sends a click into a `watch` channel, which keeps the
last click until someone reads it (a click can start Pulse). Two tasks
read it: `use_notice_clicks` in the UI opens the conversation, unless it
is gone or the wipe dialog is open, and the client shows its window if it
was closed or minimized (also for the "N new messages" notice, which
names no conversation).

**Notification buttons** (ADR 0032). *Reply*, *Mark as read* and *Archive* take the same
way, but into a queue. `notice_responses::carry_out` in the client empties it on Pulse's
runtime, as the UI stands still while its window is closed. `Pulse::reply` sends the text
as the composer would, encrypted if the chat's lock is closed. If it does not go out,
`DraftKeeper::append` puts the text into the chat's draft.

**`mailto:` links** (ADR 0033). The client's event loop hands the links macOS opens with
Pulse to `FollowLinks`, which parses them (`MailtoLink` in the core) and keeps the last
one in a `watch` channel. `use_mail_links` in the UI opens *New chat* with it; starting
the chat adds the text to its draft. `Platform::default_mail` asks macOS to make Pulse the
default mail app.

**Search inside a conversation.** `SearchQuery::in_conversation(id)`
adds a conversation filter (`FtsSearch` binds it inside the ranked
subquery, before `LIMIT`). The conversation header's search field waits
250 ms, lists the hits (snippet, date), and choosing one loads older
pages until the message is on screen, highlighted. After 20 pages it
says that the message is further back; choosing it again goes on.

**Search over every chat** (ADR 0023). The field above the chat list asks
for the newest hit of each chat (`SearchQuery::newest_per_chat`); a row
shows the text found and opens the chat at it, as above. The filters
(`view/search_filters.rs`) become fields of the query, and
`Pulse::search_senders` lists the authors to choose from. Clearing the
field clears them. The star beside the field (`SearchQuery::starred`, ADR 0040) needs no
text and stays when it is cleared; the search inside a chat has one, too.

**The *Files* tab** (ADR 0023) lists `Pulse::files`: rows of attachments
whose messages came or went out, filtered in Rust by
`FileQuery::matches`. Nothing is downloaded for it. It asks for one file
more than it shows, to know whether *Show more* is needed.

**The draft at close.** `DraftKeeper` (in `AppEnv::drafts`) holds the
draft lock shared by every save and send, and the last accepted edit
with its generation until it is saved. `Closing::close` saves it under
the lock before `shutdown`, waiting at most 2 s.

**Settings changes** go through `app::settings::change`, which holds
`AppState::settings_lock` from `settings()` to `update_settings`, so two
quick changes both land.

**The bundle.** `cargo xtask bundle [--debug] [--no-sign]` builds
`pulse-client` and writes `target/bundle/Pulse.app` (`Info.plist` from
`xtask::bundle::info_plist`, identifier `dev.letsoft.pulse`,
the `pulse` binary, the icon in `Resources`), then signs it ad
hoc with `codesign -s -`. macOS shows notifications only to a bundled
app (ADR 0010, ADR 0012). It never starts the app.

## Data on disk

`pulse_storage::open_data_dir(dir, master)` is the one entry point: it
creates the data directory with mode 0700 (refusing a symlink), derives
both keys from the master key and opens:

- `pulse.db`: one SQLCipher database (plus its WAL, all 0600) holding
  accounts, contacts, conversations, messages, folders and their cursors,
  outbox jobs, drafts, settings and the FTS5 index. It is opened twice:
  a writer connection and a read-only reader (`query_only`), so screens
  read the last commit while sync writes a long batch.
- `conversation_choices` (migration 0011): categories an import
  restored for conversations that have not synced back yet (ADR 0013).
- `pulse.lock`: the single-instance lock (0600). The schema is in `crates/storage/migrations/`. Search is built on
  the same database: `FtsSearch::new(data.store.database().clone())`.
- `blobs/`: one `<uuid>.blob` file per downloaded attachment, outbox
  MIME or draft file. Downloads are a cache bounded by
  `Settings::attachment_cache_bytes`; outbox and draft files never count.

Both are encrypted with keys derived from one master key (ADR 0002). The
master key lives in the OS keychain; secrets never go into the database.
Logs go to a separate directory the app chooses (`pulse.YYYY-MM-DD.log`,
seven kept, 0700).

Outside the data directory the client uses, per OS user:

- `~/Library/Caches/pulse-open-files/`: attachments opened in other apps,
  as plaintext files (0700 folders, 0600 files, quarantine-tagged),
  emptied at start and when Pulse quits (ADR 0014, 0030).
- WebKit's own folders, `~/Library/Caches/<id>/WebKit` and
  `~/Library/WebKit/<id>` (`<id>` = `dev.letsoft.pulse` in the bundle,
  `pulse` under `cargo run`): WebKit's default data store, which caches
  remote images the user chose to load. Deleted at start and when
  Pulse quits.
- `~/Library/LaunchAgents/dev.letsoft.pulse.plist`, which starts Pulse at
  login while the switch in Settings is on. It names the app and nothing else.
- Export files the user makes, in `~/Downloads`.

## Where to change things

| You want to… | Look at |
|---|---|
| change how mail is grouped or categorized | `crates/core/src/rules/`, spec §3.1 and [ADR 0003](adr/0003-conversation-keying.md) |
| add a stored field | `crates/core/src/model/`, a new migration in `crates/storage/migrations/` (listed in `src/migrations.rs`), `crates/storage/src/store/rows.rs` |
| add an enum variant that is stored | the `string_enum!` in `pulse-core` and a migration that updates the column's `CHECK` list (a test catches a missing one) |
| add a store query | the port in `crates/core/src/ports/store.rs`, a contract case in `crates/core/src/testing/contract/store/`, the in-memory fake, then `SqliteStore` |
| change sending or retry behaviour | `crates/core/src/model/outbox.rs` and ADR 0004 |
| change search behaviour | `crates/search/src/query.rs` (query building) and the FTS5 table in the storage migrations; letter folding is `SEARCH_FOLDS` and ADR 0005 (changing it needs a rebuild migration) |
| change how quotes are detected | `crates/mime-parser/src/quote.rs`, with a fixture in `crates/mime-parser/tests/fixtures/` |
| change which HTML is kept | `crates/mime-parser/src/html_limits.rs` (size, `data:` URLs) |
| change what *Show original* keeps or loads | `crates/mime-parser/src/sanitize.rs` (the `ammonia` policy), `html_budget.rs` (the tree budget), `apps/ui/src/view/original.rs` (the frame's CSP), `apps/client/src/navigation.rs`; ADR 0014 |
| change what an export holds | `crates/core/src/model/archive.rs`, `ports/archive.rs`, `services/export.rs`, and a new `ExportFileV2` in `crates/storage/src/archive_file/format.rs` (version 1 files must still open); ADR 0013 |
| change what a printed message looks like | `apps/ui/src/view/print.rs` (the document), `apps/client/src/print.rs` (the web view it is printed from); ADR 0014 |
| change which attachments *Open* | `apps/ui/src/view/files.rs` (`opens_safely`), `apps/client/src/open_files.rs`, `quarantine.rs` |
| change key derivation or file formats | `pulse-crypto` and ADR 0002; these are on-disk formats, so plan a migration |
| add a theme or an accent | ADR 0026, last section |
| change a color, size or font | `apps/ui/assets/tokens.css` (both dark blocks); look at it with `cargo xtask preview` |
| change or add UI text | `apps/ui/src/i18n/` (`strings.rs`, then `en.rs` and `ru.rs`: a missing translation does not compile) |
| change a screen | its presentational part in `apps/ui/src/screens/`, its data in `apps/ui/src/app/`, the logic in `apps/ui/src/view/` |

## Testing strategy

- Pure rules and state machines: unit tests next to the code.
- Store and blob ports: a **contract suite** in
  `pulse_core::testing::contract`, run against the in-memory fake *and* the
  real adapter (`crates/storage/tests/contract.rs`). A test checks that every
  case function is listed in its macro.
- `SearchIndex` has a contract suite too (`search_contract_tests!`), run
  against `InMemoryStore` and `FtsSearch`. `Clock` has a test `FixedClock`
  and no suite.
- MIME: `crates/mime-parser/tests/` parses synthetic `.eml` fixtures (plain,
  HTML-only, attachments, encoded headers and legacy charsets, Gmail,
  Outlook and Apple quotes, mailing lists, missing Message-ID, hostile HTML,
  hostile file names, nested containers and digests) and round-trips built
  mail through the parser; `tests/limits.rs` runs hostile structure and
  HTML at megabyte sizes within time bounds.
- Storage: schema tests (CHECK lists, foreign keys, FTS consistency) and
  `crates/storage/tests/encryption_at_rest.rs`, which writes marker text
  and an address and checks that neither appears in the database, WAL or
  blob files, and that a wrong key is refused.
- Search: `crates/search/tests/search.rs`.
- OpenPGP: `crates/openpgp/tests/`: keys made by GnuPG that must be refused,
  forged keys, copies put together, hostile messages, and letters both ways with GnuPG in a
  container (`gnupg.rs`, `#[ignore]`d; `cargo xtask test-integration`).
  `crates/e2e-tests/tests/encrypted.rs` reads encrypted mail, its files and
  one too large to come at once through the facade against GreenMail;
  `hostile_envelope.rs` holds the attacks on what surrounds an encrypted message;
  the whole list is in `encryption-threats.md`.
  `encrypted_sending.rs` sends an encrypted answer and looks for its words on
  the server.
- Speed (AC-06): `crates/runtime/tests/performance.rs` times the chat list,
  conversation pages and searches through the facade on an encrypted data
  directory with 10 000 messages; run it with `cargo xtask bench`.
- Data at rest, end to end: `crates/runtime/tests/plaintext.rs` receives,
  sends and drafts marker text through the facade and checks that no file
  of Pulse (database, WAL, blobs, logs) holds it, running or closed.
- Everything runs offline with `cargo test --workspace`. Docker-based
  mail-server tests are `#[ignore]`d and run with
  `cargo xtask test-integration`.
