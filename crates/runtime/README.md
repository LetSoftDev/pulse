# pulse-runtime

Pulse's composition root (`docs/ENGINEERING.md` §1): it opens the data
directory, wires the adapters into the core and owns the tokio runtime
and the background tasks. It holds no rules of its own.

- **Provides now:** `SystemClock` (the production `Clock`), the tokio
  runtime (8 MiB worker stacks for recursive IMAP parsing, at most 16
  blocking threads), `init_logging` (a local daily log file: Pulse's
  crates at `info`, every other crate at `warn`, so the IMAP and SMTP
  libraries never log their commands; 7 files kept, directory 0700; `is_log_file_name` names its files for
  the wipe) and
  `install_panic_hook` (logs only `file:line`, never the payload).
- **Opening the data:** lock the directory (another Pulse →
  `AlreadyRunning`), read the master key from the keychain (refused →
  `KeychainUnavailable`, and nothing but the directory and its lock file
  exists), make and store a key only if there is no database yet (a
  database without its key → `MasterKeyMissing`, never a new key), then
  open the database (`WrongKey` if the key does not open it). Each
  `StartError` is a screen in the UI.
- **May depend on:** every workspace crate (it is the only crate besides
  `pulse-e2e` that wires adapters together), `tokio`, `tracing`,
  `tracing-subscriber`, `tracing-appender`.
- **Must not:** hold business rules (they belong in `pulse-core`), send
  logs anywhere but the local file, or log a panic's payload.
- **Starting and stopping:** `PulseRuntime::start(data_dir, adapters)`
  opens the data, wires the adapters (`Adapters::system` gives the real
  ones: login keychain, IMAP/SMTP with the OS trust store, OAuth in the
  browser, desktop notifications), deletes blob files no row refers to
  (before anything can write one), starts the outbox and every stored
  account, finishes in the background any account removal a quit or
  crash interrupted (those accounts are never started), and hands out
  the facade (`pulse()`, an `Arc<dyn Pulse>`).
  `shutdown` stops the workers within their grace period, then the
  runtime. The data directory stays locked while any facade handle
  lives, so a second Pulse can never open it meanwhile. `start` and
  `shutdown` block: call them from the app's main thread.
- **Wiping:** `wipe(scope)` stops the workers (and aborts a removal
  still finishing in the background), withdraws the notices shown,
  closes the keychain store to writes (`SecretStore::close`, so a
  keychain call still running cannot store a secret afterwards), deletes
  every account's keychain entry and, with `WipeScope::WithMasterKey`,
  the master key (continuing past failures: `WipeError::Secrets(n)`),
  then deletes Pulse's files in the data directory, also while the UI
  still holds a facade handle. The tokio runtime keeps running (the
  window's tasks run on it) until `shutdown`. It blocks: call it on a
  plain `std::thread`, never inside a tokio runtime (refused with
  `InsideAsyncRuntime`).
- **Use from an app:** `init_logging` once, `install_panic_hook`,
  `PulseRuntime::start(dir, Adapters::system(texts.clone(), on_response)?)`
  with a kept `SharedNoticeTexts` (set it when the language changes) and
  an `OnNoticeResponse` (told what the user did with a notification;
  build the adapters before the window's event loop starts), use `pulse()`
  (its futures run on any tokio runtime, or on `handle()`), `shutdown`;
  keep the `LogGuard` until the app exits.
- **Tests:** `cargo test -p pulse-runtime`. `tests/logging.rs` reads the
  log file back (one test: the subscriber and the hook are per process);
  `tests/runtime.rs` starts and stops Pulse over the core's fakes, with
  the real storage, search and MIME codec; `tests/export.rs` restores an
  export into a fresh data directory; `tests/plaintext.rs` looks for the
  user's data in the clear in every file Pulse writes, logs included (one
  test, as in `logging.rs`); `tests/performance.rs` times the everyday
  actions on 10 000 messages (`cargo xtask bench`); `tests/wipe.rs` wipes; `src/runtime_tests.rs` does
  too where it needs the crate-private storage opener.
