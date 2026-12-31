# Threat model (draft)

Scope: the open-source Personal client on a single macOS device. This draft
covers what is implemented, by the milestone that added it, and says so where
something is only planned.

## Assets

- Mail content and metadata: bodies, subjects, attachments, who wrote to
  whom and when.
- Addresses and contacts.
- Account credentials and OAuth tokens (in the OS keychain).
- The master key and the keys derived from it.

## Trust boundaries

- The device and the logged-in OS user are trusted.
- The mail provider is trusted with the mail it already holds.
- Letsoft is **not** trusted with any asset and receives none of them. The
  Personal client makes no network calls to Letsoft and sends no telemetry;
  logs stay local (`docs/ENGINEERING.md` §2, spec §7).
- Everything inside a message is untrusted input: headers, bodies, HTML,
  attachment names. So is anything a user types into search.

## What milestone 1 protects against

| Threat | Mitigation | Where |
|---|---|---|
| A lost or stolen disk, or a copied backup of the data directory | The database is SQLCipher-encrypted (including its WAL); attachments and outbox MIME are XChaCha20-Poly1305 blob files. Keys are derived from a master key that the runtime keeps in the OS keychain, never on disk next to the data | `pulse-storage`, `pulse-crypto`, ADR 0002 |
| Plaintext leaking through temp files, freed pages or the search index | `temp_store = MEMORY`; `secure_delete = ON`; the FTS5 index lives inside the encrypted database with its own `secure-delete` option on | `Database::open`, `migrations/0001_init.sql` |
| A wrong key silently returning garbage | `Database::open` reads once and fails with `WrongKey`; AEAD open fails on any wrong key | `Database::open`, `pulse_crypto::open` |
| Modified blob files, or one blob's file swapped for another's | AEAD with `"PLSB" ‖ version ‖ blob id` as associated data: any change or swap fails to open | `FileBlobStore` |
| Planted symlinks or loose permissions in the data directory | The data directory and `blobs/` are created 0700 (tightened if looser), a symlink or non-directory is refused; `pulse.db` and its WAL files are set to 0600 on open; blob files are created 0600 with `create_new`; blob names come only from random blob ids | `open_data_dir`, `FileBlobStore::open` |
| Torn writes after a crash or power cut | Temporary file, `fsync`, rename, directory `fsync`; stale temporary files removed on open; database changes in transactions | `FileBlobStore`, `SqliteStore` |
| One key used for two purposes | Purpose-tagged keys; the database, blob store and `seal`/`open` reject the wrong purpose | `pulse-crypto`, `pulse-storage` |
| A hostile passphrase file exhausting memory or CPU, or downgrading its KDF | Argon2id parameters bounded on open; the header is authenticated | `pulse_crypto::open_with_passphrase` |
| Search input changing the FTS5 query | Every word becomes a quoted prefix term; at most `MAX_TERMS` words of `MAX_WORD_CHARS` characters; always a bound SQL parameter | `to_match_expression`, `FtsSearch` |
| Snippets used to inject markup into the UI | Snippets are untrusted plain text; the UI must render them as text | `SearchHit`, `pulse-search` README |
| Hostile attachment names (path traversal, hidden extensions, device names) | Every name goes through `safe_file_name`: last path component only, no control or bidi characters, no Windows-reserved characters or device names, not hidden, at most 255 bytes with the extension kept | `pulse-mime` |
| Header injection through subjects, names or attachment types in outgoing mail | Header values are encoded by `mail-builder`; MIME types are checked to be `type/subtype` tokens | `pulse-mime` `build_message` |
| Deeply nested or very wide MIME overflowing the stack or exhausting memory (a crash of the whole app, on every sync of that folder) | `mail-parser` 1.x parses without recursion, within limits set in one place: 32 nested containers, 2,000 parts, 10,000 header fields, 512 KiB per header block; encoded attached messages are not parsed. What lies past a limit is neither an attachment nor body text. Messages over 32 MiB are refused with `TooLarge`. Part numbering walks the tree without recursion and stops at 32 levels. `tests/limits.rs` runs every known construction on an eighth of a `spawn_blocking` stack (ADR 0006) | `pulse-mime` `parser.rs`, `parts.rs` |
| HTML built to take minutes of CPU or gigabytes of memory (tree-building parsers are quadratic in nesting that stray end tags, comments and attributes hide; `html2text` wrote 205 MB of text from 200 KiB) | Ingest never runs an HTML parser: text and quote come from linear passes, text never longer than the HTML (`tests/limits.rs`: 16 times the HTML takes at most 48 times as long). HTML over 2 MiB without its `data:` URLs is not stored (`html_omitted`, also a database `CHECK`). All codec calls run in `spawn_blocking` | `pulse-mime` `html_text.rs`, `html_quote.rs`, `html_limits.rs` |
| Megabytes of body text filling the database and the search index | The stored body and quote together are cut to 1 MiB at a character boundary and marked (`BODY_CUT_MARKER`); the original stays on the server | `pulse-mime` `text_cap.rs` |
| Mail content or keys reaching logs | Hand-written `Debug` impls that hide addresses, hosts, folder names, subjects, bodies, Message-IDs, header values, server replies, blob contents, file paths and key bytes; `Redacted<T>` is available for wrapping new types | `pulse-core`, `pulse-crypto`, `pulse-storage` |

## What milestone 2.2 adds

| Threat | Mitigation | Where |
|---|---|---|
| A network attacker reading or changing mail traffic | TLS 1.2/1.3 only (rustls, aws-lc-rs), certificates checked against the OS trust store with revocation; no plaintext IMAP or SMTP mode exists | `pulse-email` `tls.rs`, ADR 0007 |
| STARTTLS stripping or downgrade | A STARTTLS endpoint that does not offer or refuses STARTTLS is an error (`NoStartTls`, `Protocol`), never a plaintext session; bytes sent before the upgrade are discarded | `imap/connect.rs`, `smtp/connect.rs` |
| An untrusted or intercepted certificate being retried until it "works" | It is `Protocol` for IMAP and SMTP, not retried; Pulse offers no "accept anyway"; the pinning verifier exists only in test builds (`test-pinning`) | `EmailError::UntrustedCertificate`, `smtp/classify.rs`, `tls.rs` |
| Duplicate sends after a lost connection | Pulse writes SMTP DATA itself; any failure from the end-of-data marker on is `Unknown`, which ADR 0004 never retries | `smtp/submit.rs`, ADR 0007 |
| Command injection through a Message-ID, folder name or part number | Message-IDs are quoted and refused with CR/LF/NUL or non-ASCII; part numbers must be digits and dots; folder names go through async-imap's validation | `imap/uids.rs`, `imap/fetch.rs` |
| Passwords and tokens in logs | `Secret` has no `Display` and a redacting `Debug`; async-imap's per-command `trace!` is compiled out (`log` capped at `info`, tested); errors carry fixed text, never server replies or keyring errors | `pulse-core` `secret.rs`, `pulse-email` `imap/error.rs`, `pulse-auth` `keychain.rs` |
| Secrets on disk | Passwords, OAuth tokens and the master key live in the OS keychain under opaque names (`pulse-<uuid>`), never in the database, config or logs | `KeyringSecretStore`, `CredentialService` |
| A forged OAuth redirect (login CSRF) or a stolen authorization code | PKCE (S256) and a random `state` checked before anything else; the listener binds only `127.0.0.1` on a random port and serves one redirect | `pulse-auth` `loopback.rs`, ADR 0008 |
| A hostile page or local process reaching the loopback listener | Requests are bounded (8 KiB, 5 s), non-GET gets 405, other paths 404, a wrong `state` 400 without ending the wait; connections are read concurrently, so one idle connection cannot block the redirect; the response page has no script | `loopback.rs` |
| Server text (which can hold addresses) leaking through IMAP refusals | A refused `SELECT`/`STATUS` is classified by its RFC 5530 code only; the text is never kept | `imap/error.rs` |
| The machine name leaking through SMTP EHLO | EHLO always says `[127.0.0.1]` | `smtp/connect.rs` |
| A stranger's mail or a hostile server crashing Pulse with deeply nested parentheses (imap-proto parses them recursively; a few hundred levels overflow a 2 MiB stack) | A streaming lexer in the read path counts the nesting outside quoted strings and literals and refuses a response deeper than 40 levels before the parser sees it; literals announced in free text are refused so they cannot hide bytes; the session closes with `Protocol`. The `BODYSTRUCTURE` part list is capped too (256 parts, 255-byte fields) | `imap/depth.rs`, `imap/structure.rs` |
| A local process flooding the loopback listener with connections | Only the 16 newest connections are read; the oldest is closed, so the flood can neither grow nor keep the redirect out | `loopback.rs` |
| The copy in Sent differing from what was sent | Built MIME uses CRLF line ends only (a bare CR from typed text is normalised); `send` normalises again only as a defence | `pulse-mime` `build.rs`, port docs |
| A stale UID changing another message after a folder rebuild | Every UID-based command checks the folder's UIDVALIDITY first; a mismatch is `NotFound` and sends nothing | `ImapSession::select_checked` |

## What milestone 2.3 adds

| Threat | Mitigation | Where |
|---|---|---|
| A message built to crash the parser, or refused by the server, blocking a folder forever | It is isolated by bisection and recorded as unreadable with its location; the cursor moves on; it is fetched again three more times within a day, then listed for the user | `pulse-sync` `fetch.rs`, `retry.rs`; `UnreadableMessage` |
| A server in trouble making Pulse skip good mail | A refused `FETCH`, `STORE` or `LIST` is an error, never an empty answer (async-imap 0.12 does not check the tagged status; Pulse does); a message is blamed only when the server sent data for its range (a message, its header, or an answer too deep to read), or the header of one of the nearest other messages of the folder; a bare `NO` proves nothing. A server that lists the folder's mail but sends none is withholding the folder: only that folder's pass ends, nothing is recorded, and the other folders and IDLE go on. A refused message with no other message to compare is recorded as `Unavailable`, which is never final (retried after half its age, 1 minute to 1 hour, M2.4), so the folder moves on and the message still comes; a refusal keeps the session, so isolation does not reconnect after each fetch; a UID listed without its body is recorded and fetched again | `pulse-email` `imap/reply.rs`, `pulse-sync` `fetch.rs` |
| Large or many messages exhausting memory | Bodies over the fetch limit (2 MiB) come as header and part list, with one text part up to 256 KiB; one batch of whole bodies stops at 16 MiB | `SyncSettings`, `FetchLimits` |
| Header injection through a hostile `BODYSTRUCTURE` when a large message is rebuilt for the parser | Every server-provided value is checked before it goes into a header line | `pulse-mime` `partial.rs` |
| Blind-copied people revealed, or a forged Bcc list shown | Bcc goes into the SMTP envelope only: the MIME, the Sent copy and replies never carry it; the local copy keeps it in the encrypted database. A `Bcc` header on mail someone else sent is dropped at filing (`FiledMessage::new`) | `pulse-mime` `build.rs`, `rules::recipients`, `pulse-sync` outbox |
| A crash between a send and its record leading to a duplicate | Jobs left `Sending` become `Uncertain` and are never re-sent automatically; the Sent copy is appended once, checked by Message-ID | `pulse-sync` outbox, ADR 0004 |
| Cancelled text being lost | Cancel moves the message back into the conversation's draft in the transaction that deletes it | `cancel_job`, ADR 0009 |

## What milestone 2.4 adds

| Threat | Mitigation | Where |
|---|---|---|
| **Notification text stored outside Pulse's encryption.** macOS keeps delivered notices (sender name, start of the message) in its own notification database, readable by the same OS user and by backups | The user chooses the content: sender and text (default, the user's choice), sender only, or nothing ("New message"); one switch per category. The core leaves hidden fields out of the `Notice`, so the adapter cannot show more. Notices go to the OS only inside an app bundle | `NoticeService`, `pulse-notifications`, ADR 0010 |
| A crafted sender name spoofing a notification (line breaks, separators, invisible or bidirectional characters) | Title and body are one line, cut to 100/200 characters; control (Cc), separator (Zl, Zp) and format (Cf) characters become spaces | `pulse-notifications` `texts.rs` |
| Mail content, addresses or credentials reaching the log file | Logs are a local file only (daily, seven kept, directory 0700). Only Pulse's crates log, at `info`; other crates' lines are dropped, warnings too (they can hold mail or credentials), and `log` records go through the same filter. Domain types log with their redacting `Debug` | `pulse-runtime` `logging.rs` |
| A panic message carrying mail content into a log or stderr, or its location naming the OS user | The panic hook replaces the default one and logs only `file:line`, the path cut to the crate's directory (a dependency's absolute path runs through the home directory) | `pulse-runtime` `panic.rs` |
| Two Pulse processes writing one database | `pulse.lock` (0600) is taken before the key is read; the store handles hold it, so it is released only when the last one is dropped | `pulse-storage` `lock.rs` |
| A lost or replaced master key destroying data | A missing key with a database present stops the start (`MasterKeyMissing`); a new key is made only when there is no data (a directory Pulse cannot look into is an error, never "no data"), and stored before the database is created. The key is one per OS user, so a second, empty data directory reuses it. A key that does not open the data is `WrongKey`, never "start fresh". A refused keychain creates nothing but the directory and its lock file | `pulse-runtime` `storage.rs` |
| A recreated `-wal`/`-shm` file readable by other users | The database files are set to 0600 at open and the data directory is 0700; a test checks recreated side files stay private | `pulse-storage` `tests/data_dir.rs` |
| A worker panic (a parser bug on hostile mail) stopping sync for good, or causing a duplicate send | The supervisor restarts the worker after a backoff; a new outbox worker turns a job left `Sending` into `Uncertain` first (ADR 0004) | `pulse-sync` `guard.rs` |
| A deep IMAP response overflowing a worker stack | Worker threads have 8 MiB stacks, behind the 40-level nesting guard of `pulse-email`; every worker runs on them, even when the UI starts an account | `pulse-runtime` `threads.rs`, `Supervisor` |

## What milestone 2.5 adds

| Threat | Mitigation | Where |
|---|---|---|
| Downloaded attachments filling the disk or lingering | Cached encrypted like every blob, bounded by the cache limit; the least recently used are forgotten first, and lowering the limit evicts at once | `AttachmentService`, `evict_attachments` |
| A huge part exhausting memory while downloading | A fetch is refused past 64 MiB before decoding | `server_fetch.rs` (`MAX_FETCH_BYTES`) |
| "Save original" bytes leaving Pulse's encryption | The `.eml` bytes are handed to the UI, which writes only the file the user chose; Pulse keeps no plaintext copy | `OriginalService`, facade `message_source` |
| Deleting on the provider destroying other clients' mail | Messages are moved to Trash (MOVE; else COPY, `\Deleted` and `UID EXPUNGE` of those UIDs only; without UIDPLUS nothing is expunged); no Trash: refused | `pulse-email` `move_messages`, `DeleteService` |
| Deleting a message whose send may already be out, losing the only record of it | Refused while its job is `Sending` or `Uncertain` (ADR 0004) | `delete_messages` |
| Deleting a whole chat losing mail the user did not see or still wants | Refused while any of its messages has an outbox job; a failure part-way keeps what did not move; messages whose place on the server is unknown are looked up by Message-ID before they are deleted here; the conversation is deleted only if it is empty, so mail that arrives meanwhile stays; the question says that the draft and messages only in Pulse are gone for good | `DeleteService::delete_conversation`, `delete_empty_conversation` |
| Orphan blob files (a cancelled `put`, a crash between a delete and its file deletes, draft files never saved) | Deleted at start, before anything can write a blob | `collect_orphan_blobs`, `pulse-runtime` |
| A crash in the middle of removing a large account | The account is hidden at once and deleted in batches; the next start finishes it | `begin_account_deletion`, `resume_account_deletions` |

## What milestone 3.1 adds

| Threat | Mitigation | Where |
|---|---|---|
| A saved file overwriting one of the user's files, or escaping Downloads through its name | Files are created with `create_new` and numbered on a clash; a name with a path separator, a control character or a leading dot becomes `file`; the `.eml` name is built from the date, never the subject | `pulse-client` `files.rs`, `pulse_ui::view::files::eml_name` |
| Files saved to Downloads leave Pulse's encryption | Only on the user's click, only the file asked for; this is what saving means. Pulse keeps no plaintext copy | `save_attachment`, `save_original` |
| Mail content or typed passwords in the log through the window crates | `dioxus-desktop` logs a whole IPC event at `error` when it cannot parse it: the Dioxus, `wry` and `tao` targets are off in the log filter (tested) | `pulse_runtime::init_logging` |
| Mail rendered as markup in the WebView | The chat renders only Pulse's own markup: mail is shown as text (Dioxus escapes it). Since M3.2 a message's HTML is shown only in *Show original*, cleaned and inside a sandboxed frame (see below) | `pulse-ui` |
| The DOM edit channel between Pulse and its WebView | Dioxus 0.7 sends every DOM edit (so the visible mail text) over a WebSocket on `127.0.0.1` with a random port; both sides prove a random 32-byte key in the handshake, so another local process can connect but receives nothing. Loopback traffic does not leave the machine and is not readable by other unprivileged processes. Accepted limitation (ADR 0012), confirmed by the project owner on 2026-12-18 | `dioxus-desktop` `edits.rs` |
| Marking mail read while the user is not looking | A conversation is marked read only while the window has focus | `pulse_ui::app::conversation` |

## What milestone 3.2 adds

| Threat | Mitigation | Where |
|---|---|---|
| **An export file at rest**: copied to other disks, mailed, kept in cloud folders, guessed offline | Sealed in `pulse-crypto`'s `PLSP` envelope: Argon2id (64 MiB, 3 passes, 1 lane), random 16-byte salt, XChaCha20-Poly1305 with the header (cost parameters, salt) authenticated, parameters outside fixed bounds refused before any work. The passphrase has at least 8 characters after NFC normalisation and is typed twice. The file holds no passwords, OAuth tokens or master key (end-to-end encryption keys it does, ADR 0025) (tested: the sealed bytes contain neither an address nor draft text; the archive holds no secret). Plaintext JSON and the normalised passphrase live in zeroizing buffers sized once. A weak passphrase remains the user's risk (below) | `pulse-storage` `archive_file/`, `pulse-core` `services/export.rs`, ADR 0013 |
| A damaged, forged or hostile export file handed to *Import* | Files over 256 MiB are refused before they are read or decrypted. A wrong passphrase, a flipped byte (header, salt, nonce, ciphertext, tag) or a tampered cost parameter fails as "wrong passphrase, or the file is damaged"; another file is "not a Pulse export file"; a newer version is refused by name; JSON that does not parse, or an address or enum value that is not valid, is "damaged", never a panic (`serde_json`'s error text, which quotes the input, is dropped). Import runs only while Pulse has no account and restores everything in one transaction or nothing; imported accounts carry no secret | `PassphraseArchiveCodec`, `ExportService`, `ArchiveRepo::restore` |
| **Hostile HTML in *Show original***: scripts reaching the WebView's IPC, tracking images and stylesheets, links to other apps, HTML built to exhaust the parser | Three independent layers. (1) The HTML is built into a budgeted tree first (200 000 elements, 16 MiB of markup, 1 000 000 units of tree work, 1 s), written out, then cleaned by `ammonia` 4.2.7: no scripts, handlers, stylesheets, forms, frames, `meta`/`link`/`base`, `id`/`class`; `style` keeps only CSS properties that cannot load anything; links only `http`, `https`, `mailto`; images only `http(s)` and only when the user loads them, or the message's own PNG, JPEG, GIF and WebP parts (told by their bytes, at most 10 MiB and 200, written in as `data:` URLs); remote images of one or two pixels and hidden ones never, whatever the user chose; schemes checked again after removing control and space characters. (2) An `iframe` with an empty `sandbox`: no scripts, a unique origin, no forms or popups. (3) A CSP `<meta>` with `default-src 'none'` that allows only `data:` images and inline styles (`https:` images, to which `http:` ones are upgraded, only after *Load remote images*, for that message, or *Always load from …*, for that sender). The navigation handler allows only `about:srcdoc` and `about:blank`; links open in the system browser only on click (`dioxus-desktop`). Spike evidence (headless WKWebView, logging local server): no script or handler in the frame ran, and with the CSP no request reached the server; without it the image, CSS background and stylesheet were fetched. Hostile constructions are tested in `pulse-mime` (refused within the budget, no recursion) | `pulse-mime` `html_budget.rs`, `sanitize.rs`, `trackers.rs`, `image_urls.rs`, `embedded.rs`; `pulse-ui` `view/original.rs`, `screens/original.rs`; `pulse-client` `navigation.rs`; ADR 0014 |
| **Printing a message** runs its HTML outside the sandboxed frame, or puts it on disk | It is printed from a web view of its own with scripts off, no IPC handler, no navigation, the frame's CSP and the HTML the core cleaned. Its data store is in memory. A PDF is written by macOS where the user says, outside Pulse's encryption, as with *Save original*; what is sent to a printer is in macOS's print queue. Blind copies are left out | `pulse-client` `print.rs`, `pulse-ui` `view/print.rs`; ADR 0014 |
| **Remote images cached by WebKit**: images loaded after *Load remote images* are kept by WebKit's default data store in plaintext under `~/Library/Caches/<id>/WebKit` and `~/Library/WebKit/<id>`, outside Pulse's encryption; loading them also tells the sender the mail was read | Remote images are off by default and load only on request: for one message, or for one sender address in one account (*Always load from …*, taken back with *Stop loading* or in Settings without opening a message). `From` is not proven, so whoever forges a remembered address learns when that original is opened, and can make this Mac request image URLs of their choice, hosts in the local network included; never offered for the account's own address. Pictures load over `https:` only. Pulse deletes WebKit's folders of the running identity (`dev.letsoft.pulse` in the bundle, `pulse` otherwise) at every start, before the WebView exists, and when Pulse quits, once it is gone, without following symlinks. While Pulse runs, also in the menu bar without its window, they are there, possibly for days; WebKit may still write a little while it tears down, or when macOS ends Pulse at logout or from the Dock, which the next start removes | `pulse-client` `local_data.rs`, `window.rs` |
| **Attachments opened in other apps are plaintext files**; a file type `open` would run (`.command`, `.terminal`, `.app`, scripts) launching code without Gatekeeper | *Open* only for an allow-list of documents and media (no legacy macro-capable Office formats, no `.key`, no HTML, SVG, archives or unknown types), checked in the UI and again in the client. Each file is written 0600 with `create_new` and a sanitized name into its own random 0700 folder under `~/Library/Caches/pulse-open-files` (per user, outside Time Machine; the root created or tightened to 0700, a symlink or non-folder refused) and tagged `com.apple.quarantine` before `open` runs (opening fails if tagging fails), so Gatekeeper and Office's Protected View treat it as downloaded. `xattr` and `open` run without a shell. The folder is emptied at start and when Pulse quits. Limits: Pulse runs on in the menu bar when its window is closed (ADR 0030), so the files may stay for days; an app that keeps a file open keeps reading it after Pulse removes it; a crash leaves the files until the next start; files saved to Downloads are also tagged but stay until the user deletes them | `pulse-client` `open_files.rs`, `quarantine.rs`, `platform.rs`; `pulse_ui::view::files::opens_safely` |
| **Deleting all local data** leaving data behind | *Delete all data on this Mac* (confirmed in a dialog that lists what goes and says it cannot be undone) stops every worker, deletes every account's keychain entry (accounts being removed too) and the master key, shuts down, deletes Pulse's own files in the data directory (`pulse.db` and its side files, `pulse.lock`, `blobs/`), the opened files, the launch agent, the log files and WebKit's folders, then quits. The UI is inert while it runs, so no command starts mid-wipe. Limits: files are unlinked, not overwritten, so SSD wear levelling and backups (Time Machine copies of the data directory, exports the user made) may keep old copies; the master key is **kept** when `PULSE_DATA_DIR` is set (another data directory may use it); only Pulse's named files are deleted, so a data directory holding other files stays; keychain entries that could not be deleted are counted and shown ("remove the "Pulse" entries in Keychain Access"), and the data files are deleted anyway | `pulse-runtime` `wipe.rs`, `pulse-storage` `delete_data_dir`, `pulse-client` `wipe.rs`, `local_data.rs` |
| A notification click opening the wrong thing, or an unsafe delegate | macOS returns the identifier Pulse gave the notice; only a valid conversation id that the core still knows opens anything, and nothing is marked or sent by the click itself (buttons: next row). The Objective-C delegate has no fields. It is one of the workspace's three `unsafe` files (the others: ADR 0037 and 0041); a test fails on `unsafe` anywhere else. A real click is checked by hand | ADR 0015, `responses.rs`, `notice_clicks.rs`, `unsafe_stays_here.rs` |
| A notification's button used by someone else, or sending what the user would not have sent from the window | Every button needs an unlocked Mac. *Reply* is shown only with the message's text, and is called *Reply to all* in a group. The core sends it by the composer's rules: a closed lock encrypts it or holds it back, and nothing opens the lock. The typed text is in no log, and in no notice about a failure | ADR 0032, `reply_tests.rs`, `buttons.rs`, `responses.rs` |
| A `mailto:` link made by a website or another program: a recipient the user does not notice, a hidden copy, a file of theirs attached, text that shows as something else | A link only fills in *New chat*, where the address is seen first; nothing is stored or sent before the user acts. One recipient is taken and the pane says that not everyone is filled in; an address with characters that are not seen, or too long to be read, is refused; `bcc` and `attach` are never followed. The same characters are removed from the text, long gaps and texts are cut, and neither address nor text is logged. Pulse becomes the default mail app only when the user asks for it | ADR 0033, `rules/mailto.rs`, `mail_links_tests.rs` |
| Somebody who takes a known name to get into that person's chat, or an answer that goes to an address the user did not mean | Pulse joins addresses only when the user picks them, shows every address before and suggests none. The chat shows a line where the address changes, the composer the address the answer goes to; the core refuses one that is not the person's. A closed lock needs the key of that very address. `From` is not proven, so a forged message from a joined address appears in the chat, as from any address | ADR 0036, `rules/person.rs`, `join_tests.rs` |
| The user's address book leaking through Pulse, or its names making a forger look real | Off by default; macOS asks the user. Pulse reads names, email addresses and small photos, never writes, and keeps them only in memory: not in the database, the export or the log (tests look for a name of the book in what is stored, in the files and in the log). Notices with such a name are kept by macOS like the others (above). The names are drawn over those from mail, so none can go out in `To`. A name and photo belong to an address, which stays next to them: a known name from another address gets neither. `From` is not proven, so mail with the forged address of a contact shows their name and photo. Photos over 512 KB, or not PNG, JPEG, GIF or WebP by their bytes, are left out | ADR 0037, `services/address_book.rs`, `plaintext.rs`, `address_book_tests.rs` |
| Somebody who writes from their own address under the name of a person the user knows | If the user has written to a person of that name, or has them in Contacts, and never wrote to the new address: a line in the chat with both addresses, a mark in the chat list, and the address beside the name in the notification. Mail that comes in makes nobody known. **Not noticed**: a name of one word, one with another word or look-alike letters, mail in threads, and a forged address, as `From` is not proven; mail forged in the user's own name can count as an answer. No mark says that a sender is genuine | ADR 0039, `rules/namesake.rs`, `services/namesakes.rs` |
| Somebody else at the user's unlocked Mac, reading mail in Pulse | The app lock, off by default: at the start, after a time without use and with ⌘L the window shows no mail until macOS has checked Touch ID or the password. The same check stands before the lock is changed; neither the other settings nor an import touch it. While locked, notifications say only that something came, those shown before are withdrawn and their buttons do nothing. Only "this Mac has no password" opens the lock without a check, and Pulse says so. **Not covered**: somebody who knows the password of the Mac, programs that run as the user, the number of unread messages, print and file windows of macOS that were open, files opened in other apps | ADR 0041, `services/app_lock.rs`, `app_lock_tests.rs`, `pulse-device-owner` |
| A false reaction: an emoji on a message that its author never put there, or a reaction that hides words | Only emoji are read as a reaction; mail with a text beside them, or with files, stays a message. Other versions of the same part (`multipart/alternative`) are not shown, up to 1 000 characters. In a thread the address stands beside the name. On an encrypted message stands only a reaction signed with the known key of its sender; every other one is shown as a message with its mark. Nothing is sent for a reaction that comes in. `From` is not proven, so a forged mail can put an emoji on a message that is not encrypted | ADR 0038, `rules/reactions.rs`, `pulse-mime` `reaction.rs` |
| **A hostile calendar file**: alarms that open files or send mail, attachments a calendar app loads, guests it answers, endless rules, a forged cancellation | The file is read in Rust, up to 1 MiB; what is not certain stays a file that can only be downloaded. *Open in calendar* hands over a file Pulse wrote from a list of properties: no `VALARM`, `ATTACH`, `URL`, `ORGANIZER`, `ATTENDEE` or `ALTREP`, no control characters, no rule more often than daily; it is written, tagged and removed like other opened files. Nothing is opened without a click, and Pulse has no access to the calendar. Only the same sender address can mark a meeting as changed. `From` is not proven, so a forged message can still show a false meeting or mark one as changed | ADR 0035, `pulse-mime` `calendar/`, `pulse_ui::view::meetings`, `pulse-client` `open_files.rs` |
| Notification text in another language than the app's | The notice words follow the app's resolved language while Pulse runs (`SharedNoticeTexts`); English until the client has read the setting. What a notice may show is unchanged (M2.4) | `pulse-notifications` `texts.rs` |

## End-to-end encryption (experimental, ADR 0024, 0025, 0027-0029)

Its attackers, answers, tests and known gaps are in
[encryption-threats.md](encryption-threats.md), written for the independent
audit. The secret key is in the OS keychain (`pulse-openpgp-<account>`), and in
an export file only under its passphrase (ADR 0013).

## The network boundary (spec AC-02)

| Threat | Mitigation | Where |
|---|---|---|
| New code, or a new dependency's use, sending data to Letsoft or a third party | A test in every `cargo test` lists the files that may open connections, start programs or name a server; another file, or the name of a Letsoft host, fails it. The GreenMail run watches the process's sockets from adding an account to deleting a chat: only the mail server's ports may show up | `pulse-e2e` `network_boundary.rs`, `on_demand.rs` |
| A newsletter naming a hostile address to unsubscribe at (this computer, the home network, another service) | Contacted only after the user saw the host and agreed; `https` on port 443 of a name that is not local, with a trusted certificate; no redirects, cookies or login; hosts in ASCII, apart from the sender's own words, which are cut short | `pulse-email` `unsubscribe.rs`, ADR 0020 |
| The sender learning that the address is read | By design, and said in the question: reading the offer contacts only the user's mail server; the request carries nothing beyond the sender's own link | `UnsubscribeService`, ADR 0020 |
| The code in an unsubscribe address leaking | It is not stored; `Debug` and errors leave the address out | `UnsubscribeLink`, `pulse-email` `unsubscribe.rs` |
| A dependency connecting by itself | The socket watch covers what those tests exercise. The WebView is outside both checks: its content policy allows only `data:` and, on request, `https:` pictures | ADR 0014 |
| A wrong guess removing mail (mail deleted elsewhere leaves Pulse) | Only what is in Trash or Junk and nowhere else, or provably nowhere, is deleted here; nothing is changed on the server | ADR 0019 |
| The address in the sign-in URL (`login_hint`) visible in the process list | The browser is opened through AppKit, not with `/usr/bin/open` (macOS) | `pulse-auth` `browser.rs` |
| The builder's user name in released binaries | Release bundles map the source paths away | `xtask` `bundle.rs` |

## What Pulse does not protect against

- **An attacker running as the same OS user.** Such code can read the data
  files and, depending on the keychain's access rules, ask the keychain for
  the master key. Pulse cannot defend against this on its own.
- **A compromised OS** (kernel, keychain, root malware).
- **Memory forensics.** Keys are zeroized on drop, but plaintext mail,
  decrypted blobs and SQLCipher's internal copy of the key live in ordinary
  process memory while in use; the one-time Poly1305 key is not wiped; swap
  and crash dumps may contain them.
- **Metadata visible on disk:** the size of the database and of each blob
  file, the number of blobs, and file timestamps. Blob file names are random
  ids and reveal nothing else.
- **Rolling back the data directory** to an older copy (for example from a
  backup): each file is authenticated on its own, not as a set. Deleting
  blob files is detected only as "not found".
- **Weak passphrases on exported files.** A passphrase file can be
  attacked offline by guessing; Argon2id only slows each guess down. The
  passphrase's strength is the user's choice.
- **Unencrypted test databases.** `Database::open_in_memory` (and
  `SqliteStore::open_in_memory`) open a plain, unencrypted in-memory
  database. They are public so adapter tests can use them, and today only
  tests do; the runtime must always use `Database::open` with the key.
- **Forensic recovery of freed flash blocks.** `secure_delete` overwrites
  freed pages in the file; SSD wear levelling and backups may still keep old
  copies.
- **Credentials in process memory.** `Secret` zeroizes its bytes, but
  the SASL strings are not: `mail-send` builds the SMTP `AUTH` line
  (PLAIN and XOAUTH2, base64), `async-imap` the `LOGIN` command and the
  `AUTHENTICATE XOAUTH2` response, and `oauth2` its token types, all in
  ordinary `String`s that are freed without being wiped. A memory dump of
  a running Pulse can contain them; fixing it needs upstream changes.
- **Revocation checks reveal the mail server's name to its CA.** The OS
  verifier fetches OCSP/CRL data and missing intermediates as Mail.app
  does; the requests carry no user data (ADR 0007, spec §7).
- **The OAuth client id (and Google's documented non-confidential secret)**
  can be read from any release binary; PKCE, not the secret, protects the
  code exchange.
- **Other local processes racing the loopback redirect.** A process of the
  same user could connect to the listener first; without the `state` it
  can only end the sign-in with an error, not take over the account.

## Known gaps, planned

| Gap | Plan |
|---|---|
| `open_data_dir` sets the database and WAL files to 0600 only after SQLite has created them under the umask (often 0644). The data directory is already 0700 by then, so other local users cannot reach them | The runtime opens storage only through `open_data_dir` (M2.4); the app (M3) puts the data directory in the per-user application-data directory |
| A cancelled blob `put` during a long session leaves an orphan file until the next start | Closed in M2.5 for crashes and restarts (GC at start); later, a periodic GC with an age threshold if long sessions accumulate them |
| A refused keychain delete while removing an account leaves the secret (the user is told) | By design: the user removes it in the keychain |
| On a server without MOVE or UIDPLUS, a message deleted on the provider stays in its folder flagged `\Deleted`, and a UIDVALIDITY reset would sync it again | Later: sync skips messages flagged `\Deleted` |
| Stored HTML is not sanitized when stored; HTML built to amplify in a tree builder would stall or exhaust a naive sanitizer | **Closed in M3.2** for showing it: *Show original* builds a budgeted tree (elements, markup bytes, tree work, time), writes it out and only then runs `ammonia` (pinned with its `html5ever`, checked in `Cargo.lock` by an xtask test); remote images off by default; shown in a sandboxed, CSP-locked frame (ADR 0014). The stored HTML stays as received (in the encrypted database) |
| Messages up to 32 MiB are parsed whole in memory (about 3.5 times their size at peak); a downloaded attachment (up to 64 MiB) is held whole while it is decoded and sealed | Mail over the fetch limit is stored from its header, its text part and its part list (M2.3); attachments are downloaded on demand (M2.5); streaming needs a chunked blob format (later) |
| Quote splitting hides the quoted history; a sender could place text there that the user does not see in the chat | **Updated in M3.2**: the quote is stored and never dropped; *Show original* in the message menu shows plain-text mail's whole text (new text, then quote) and HTML mail as sent. The bubble still shows only the new text (and, for a reply, a line of the message it answers when that is on the page). When that message is not in the chat, the reply offers "Quoted text" |
| Attachments opened in other apps are written as temporary plaintext files | **Done in M3.2**, with limits: documents and media only, a private quarantine-tagged folder under `~/Library/Caches/pulse-open-files` emptied at start and at close (see *What milestone 3.2 adds*). An app that keeps a file open, or a crash, keeps it readable until it closes or the next start |
| SMTP reply text (which can contain addresses) is stored in the outbox job's `last_error` and shown in the UI | By design (spec §5): it is in the encrypted database and never logged. `pulse-sync` logs only ids, activities, durations and `CoreError` (`?`), whose texts are fixed; the log filter drops other crates' lines |
| Notices are shown only in an app bundle; real delivery and the permission prompt are untested | **Updated in M3.2**: `cargo xtask bundle` builds an ad-hoc signed `Pulse.app` (identifier `dev.letsoft.pulse`); delivery, the permission prompt and the quarantine flag value are still to be checked by hand. Clicks open the conversation since 2026-12-19 (ADR 0015); real clicks are also to be checked by hand. Developer ID signing and notarization later |
| SPECIAL-USE and CONDSTORE are tested only against scripted servers | Later: a test account at a real provider, credentials kept out of the repository and CI logs |

## Out of scope for now

Multi-device sync of local data, and signed or reproducible builds (later
phases, TZ §13).
