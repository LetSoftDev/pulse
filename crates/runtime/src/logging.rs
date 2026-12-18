//! The local log file (`docs/ENGINEERING.md` §2).

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::Layer as _;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

use crate::StartError;

/// Daily files kept: a week of history for a bug report, no more.
const KEPT_FILES: usize = 7;

/// Keeps the log writer's background thread alive; drop it last, when the
/// app exits, so the last lines are written.
#[must_use = "logs stop being written when the guard is dropped"]
pub struct LogGuard {
    _writer: WorkerGuard,
}

impl std::fmt::Debug for LogGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LogGuard")
    }
}

/// Starts writing logs to `dir/pulse.YYYY-MM-DD.log`, a new file each
/// day, the last seven kept. `dir` is created private (0700 on
/// Unix). Call it once per process, before starting Pulse; a second call
/// fails with `Logging`.
///
/// Pulse's own crates log at `info`. Every other crate logs only
/// warnings: `async_imap` and `mail_send` log protocol commands,
/// credentials included, at lower levels (ADR 0007), and other crates
/// are not reviewed for what they log. The window crates (Dioxus, `wry`,
/// `tao`) log nothing at all. `log` records (async-imap uses
/// `log`) go through the same filter.
pub fn init_logging(dir: &Path) -> Result<LogGuard, StartError> {
    make_private_dir(dir).map_err(|error| StartError::Logging(error.to_string()))?;
    let appender = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("pulse")
        .filename_suffix("log")
        .max_log_files(KEPT_FILES)
        .build(dir)
        .map_err(|error| StartError::Logging(error.to_string()))?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = Targets::new()
        .with_default(LevelFilter::WARN)
        // A prefix: every `pulse_*` crate.
        .with_target("pulse", LevelFilter::INFO)
        // Already below `pulse`'s level by default; named so that a
        // change of the default cannot let their commands through.
        .with_target("async_imap", LevelFilter::WARN)
        .with_target("mail_send", LevelFilter::WARN)
        // The window crates log nothing: dioxus-desktop writes a whole
        // IPC event (a typed password, the composer's text) at `error`
        // when it cannot parse it (ADR 0012).
        .with_target("dioxus_desktop", LevelFilter::OFF)
        .with_target("dioxus_core", LevelFilter::OFF)
        .with_target("dioxus_html", LevelFilter::OFF)
        .with_target("wry", LevelFilter::OFF)
        .with_target("tao", LevelFilter::OFF);
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_filter(filter);
    tracing_subscriber::registry()
        .with(layer)
        .try_init()
        .map_err(|error| StartError::Logging(error.to_string()))?;
    Ok(LogGuard { _writer: guard })
}

fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}
