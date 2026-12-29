# pulse-core

The heart of Pulse: entities (`Account`, `Contact`, `Conversation`,
`Message`, `Attachment`, `OutboxJob`, `Folder`, `OutgoingMessage`), the
rules that file mail into conversations, thread replies and fold search
text, the outbox state machine (one table of moves, which the stores also
check in `save_job`), the **ports** (traits) that adapters
implement, and the services the UI calls.

- **May depend on:** small pure crates only (`async-trait`, `thiserror`,
  `uuid`, `sha2`, `zeroize`, `icu_normalizer`, `percent-encoding`, `tokio` with the `sync` feature).
- **Must not:** do network, filesystem or database I/O, spawn tasks, read the
  clock directly, or log mail content.
- **Tests:** `cargo test -p pulse-core`. The `testing` feature exports
  in-memory fakes and the contract suites (`store_contract_tests!`,
  `archive_contract_tests!`, `blob_store_contract_tests!`, `search_contract_tests!`,
  `secret_store_contract_tests!`, `mail_transport_contract_tests!`) that
  every adapter runs, plus `InMemorySecretStore`, `FakeAuthenticator`,
  `InMemoryMailServer`, `DirectSessions`, `RecordingNotifier` and
  `FakeArchiveCodec` (export files kept in memory, no key derivation).
  `InMemoryStore` is also the in-memory `SearchIndex`, since search reads
  the store's own messages. `MimeCodec`
  has no fake yet: its only implementation, `pulse-mime`, is tested with
  `.eml` fixtures.
- **Facade:** `facade::Pulse` is the core as the UI sees it (spec §2.3):
  commands, queries returning `views` models, and the event stream.
  `AccountService` adds accounts (sign-in checked before anything is
  saved) and removes them (workers stopped, rows, files and keychain
  secret deleted). `PulseCore` implements `Pulse` over the services from
  `CorePorts`, which the runtime fills.
- **Export and import (ADR 0013):** `ExportService` turns the store's
  `ArchiveRepo` rows and the draft files into an `Archive` (no mail, no
  secrets) that the `ArchiveCodec` port seals with a passphrase; an
  import (only while Pulse has no account) opens one, gives the accounts
  new ids and no secret (they ask to sign in again) and restores it in
  one store transaction.
- **On-demand IMAP:** `ports::MailSessions` runs IMAP work the user asked
  for (downloads, "Save original", moves to Trash) on a session outside
  the sync loop (ADR 0011). The work itself is a closure over `&mut dyn
  MailSession` written in a core service and passed with `on_session`;
  the `pulse-sync` supervisor owns the connection. `DirectSessions` (the
  fake) connects per task. `AttachmentService` downloads attachments
  (the whole message again, or for mail stored from its structure only,
  the part itself) and keeps downloads under the cache limit, least
  recently used out first. `OriginalService` fetches a message's
  original for "Save original (.eml)" and the pictures inside it for
  "Show original", and keeps the choice whose remote images load there.
  `UnsubscribeService` reads how to leave a newsletter from the headers
  of its newest mail and, once the user agreed, asks its sender through
  the `Unsubscriber` port (ADR 0020). `ReminderService` puts a chat away
  until a time and brings back those that are due; new mail ends a
  reminder in `Conversation::record_message` (ADR 0021).
  `DeleteService` moves messages to
  the provider's Trash and then deletes them here; it refuses while a
  send may be out, for mail not on the server yet, and without a Trash.
  For a whole conversation it refuses while any message has an outbox
  job, asks the server where the messages are now (`delete_survey.rs`:
  stale locations are dropped, the rest looked up by Message-ID), moves
  them in batches, and deletes the conversation only once it is empty.
  `collect_orphan_blobs` deletes blob files no row refers to (at start
  only, before anything writes a blob).
- **People:** `services::people` lists everyone the user has a direct
  conversation with and marks the *services*: addresses whose
  conversations hold only automatic mail, never got an answer and were
  not moved to Chats (`Conversation::is_with_a_service`).
- **Files:** `FileQuery::matches` says which files the *Files* tab lists
  (name or sender, photos or documents); the stores only apply it.
- **Notices:** `NoticeService` decides which events become desktop
  notifications (mail that arrived, sends that failed or may have) and
  narrows each `Notice` to the user's content setting before any
  `Notifier` adapter sees it.
- **Secrets:** `Secret` is the only type that holds passwords and tokens:
  zeroized on drop, `Debug` prints `Secret([redacted])`, no `Display`.
