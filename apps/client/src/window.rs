//! The macOS app: Pulse's runtime, the WebView window, and the shutdown
//! when the window closes (plan decision 2).

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use dioxus::prelude::*;
use dioxus_desktop::tao::event::Event;
use dioxus_desktop::{Config, LogicalSize, WindowBuilder, WindowEvent, use_wry_event_handler};
use jiff::tz::TimeZone;
use pulse_runtime::{
    Adapters, LogGuard, NoticeTexts, PulseRuntime, SharedNoticeTexts, SystemClock,
};
use pulse_ui::app::{App, AppEnv, DraftKeeper, Launch, Platform};
use pulse_ui::context::WindowFocus;
use pulse_ui::screens::StartProblem;
use pulse_ui::style::stylesheet;

use crate::navigation::allow_navigation;
use crate::open_files::OpenFiles;
use crate::start::problem_of;
use crate::{paths, platform};

/// How long closing the window waits for the unsaved draft (plan U45).
const DRAFT_SAVE_LIMIT: Duration = Duration::from_secs(2);

/// Starts Pulse and runs the window until it closes (the process exits
/// from the window's event loop).
pub fn run() -> ExitCode {
    let home = std::env::home_dir();
    let log_guard = start_logging(home.clone());
    pulse_runtime::install_panic_hook();
    let system_locale = sys_locale::get_locale();
    let drafts = DraftKeeper::default();
    // English until the UI has read the language setting (U44); the UI
    // sets the words of the user's language here through this handle.
    let notice_texts = SharedNoticeTexts::new(NoticeTexts::english());
    let (runtime, launch, open_files) = match start(home.clone(), &notice_texts) {
        Ok(runtime) => {
            // Only once this Pulse holds the data lock: another running
            // Pulse may still have files open there.
            let open_files = open_files(home.clone());
            let clock = Arc::new(SystemClock);
            let env = AppEnv {
                pulse: runtime.pulse(),
                clock: clock.clone(),
                time_zone: TimeZone::system(),
                system_locale,
                platform: Platform {
                    save_download: platform::save_download(home, clock.clone()),
                    open_file: platform::open_file(open_files.clone(), clock),
                },
                drafts: drafts.clone(),
            };
            (Some(runtime), Launch::Running(env), open_files)
        }
        Err(problem) => {
            let quit = Arc::new(|| dioxus_desktop::window().close());
            (
                None,
                Launch::Failed {
                    problem,
                    system_locale,
                    quit,
                },
                None,
            )
        }
    };
    // Dioxus polls its tasks with this handle, so the facade's futures
    // run on Pulse's runtime; without one Dioxus builds its own.
    let handle = runtime.as_ref().map(PulseRuntime::handle);
    let _entered = handle.as_ref().map(tokio::runtime::Handle::enter);
    let dom = VirtualDom::new(Window).with_root_context(launch);
    let closing = Closing {
        runtime,
        drafts,
        open_files,
        log_guard,
    };
    dioxus_desktop::launch::launch_virtual_dom(dom, config(closing))
}

/// Logs go to `~/Library/Logs/Pulse`; without them Pulse still runs.
fn start_logging(home: Option<std::path::PathBuf>) -> Option<LogGuard> {
    let started = paths::log_dir(home)
        .and_then(|dir| pulse_runtime::init_logging(&dir).map_err(anyhow::Error::from));
    match started {
        Ok(guard) => Some(guard),
        Err(error) => {
            eprintln!("Pulse: logging is off: {error}");
            None
        }
    }
}

fn start(
    home: Option<std::path::PathBuf>,
    notice_texts: &SharedNoticeTexts,
) -> Result<PulseRuntime, StartProblem> {
    let data_dir =
        paths::data_dir(std::env::var_os(paths::DATA_DIR_VAR), home).map_err(|error| {
            eprintln!("Pulse could not start: {error}");
            StartProblem::Other
        })?;
    Adapters::system(notice_texts.clone())
        .and_then(|adapters| PulseRuntime::start(&data_dir, adapters))
        .map_err(|error| {
            eprintln!("Pulse could not start: {error}");
            problem_of(error.kind())
        })
}

/// The private folder of opened files, emptied of what an earlier run
/// left (plan U33); `None` without a home folder.
fn open_files(home: Option<std::path::PathBuf>) -> Option<Arc<OpenFiles>> {
    let files = OpenFiles::new(paths::open_files_dir(home).ok()?);
    clean_open_files(&files);
    Some(Arc::new(files))
}

/// Empties the opened-files folder; a failure is logged by kind only.
fn clean_open_files(files: &OpenFiles) {
    if let Err(error) = files.clean() {
        tracing::warn!(kind = ?error.kind(), "opened files could not be removed");
    }
}

/// What closing the window ends.
struct Closing {
    /// Pulse, when it started.
    runtime: Option<PulseRuntime>,
    /// The composer's unsaved draft.
    drafts: DraftKeeper,
    /// Files opened in other apps, removed on close.
    open_files: Option<Arc<OpenFiles>>,
    /// The log, flushed last.
    log_guard: Option<LogGuard>,
}

impl Closing {
    /// The unsaved draft is saved, the workers stop (a send in progress
    /// gets its result), opened files are removed, then the log is
    /// flushed.
    fn close(self) {
        let Self {
            runtime,
            drafts,
            open_files,
            log_guard,
        } = self;
        if let Some(runtime) = runtime {
            // Not on this thread: it has the runtime entered, where
            // `shutdown` would skip the grace period.
            let _ = std::thread::spawn(move || {
                save_pending_draft(&runtime, &drafts);
                runtime.shutdown();
            })
            .join();
        }
        if let Some(files) = open_files {
            clean_open_files(&files);
        }
        drop(log_guard);
    }
}

/// Saves the draft typed within the autosave pause, waiting at most
/// [`DRAFT_SAVE_LIMIT`]. A failure is ignored: the window is closing, and
/// losing that draft is no worse than before it was kept.
fn save_pending_draft(runtime: &PulseRuntime, drafts: &DraftKeeper) {
    let pulse = runtime.pulse();
    let saving = tokio::time::timeout(DRAFT_SAVE_LIMIT, drafts.flush(&*pulse));
    let _ = runtime.handle().block_on(saving);
}

/// The window, and on close: [`Closing::close`].
fn config(closing: Closing) -> Config {
    let mut running = Some(closing);
    let window = WindowBuilder::new()
        .with_title("Pulse")
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .with_min_inner_size(LogicalSize::new(860.0, 600.0));
    Config::new()
        .with_window(window)
        .with_custom_head(format!("<style>{}</style>", stylesheet()))
        // Only an original's sandboxed frame may load (ADR 0014); links
        // in it reach the system browser through dioxus-desktop.
        .with_navigation_handler(allow_navigation)
        .with_custom_event_handler(move |event, _| {
            if !matches!(event, Event::LoopDestroyed) {
                return;
            }
            if let Some(closing) = running.take() {
                closing.close();
            }
        })
}

/// The app inside the window, told when the window gains or loses focus
/// (conversations are marked read only while it has focus).
#[component]
fn Window() -> Element {
    let mut focused = use_signal(|| true);
    use_context_provider(|| WindowFocus(focused));
    use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            event: WindowEvent::Focused(now),
            ..
        } = event
        {
            focused.set(*now);
        }
    });
    rsx! { App {} }
}
