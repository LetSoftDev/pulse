//! The macOS app: Pulse's runtime, the WebView window, and the shutdown
//! when the window closes (plan decision 2) or after a wipe (U34).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dioxus::prelude::*;
use dioxus_desktop::muda::Menu;
use dioxus_desktop::tao::event::Event;
use dioxus_desktop::{Config, LogicalSize, WindowBuilder, WindowEvent, use_wry_event_handler};
use jiff::tz::TimeZone;
use pulse_core::model::LanguageSetting;
use pulse_runtime::{
    Adapters, LogGuard, NoticeTexts, OnNoticeClick, PulseRuntime, SharedNoticeTexts, SystemClock,
    WipeScope,
};
use pulse_ui::app::{App, AppEnv, DraftKeeper, Launch, MenuCommands, PastedFiles, Platform};
use pulse_ui::context::WindowFocus;
use pulse_ui::i18n::Language;
use pulse_ui::screens::StartProblem;
use pulse_ui::style::{MIN_WINDOW_WIDTH, stylesheet};

use crate::local_data::{delete_webkit_data, webkit_id, wipe_scope};
use crate::menu::use_menu_commands;
use crate::navigation::allow_navigation;
use crate::open_files::OpenFiles;
use crate::paste::use_pasted_files;
use crate::start::problem_of;
use crate::wipe::{Live, SharedLive, lock};
use crate::{menu, paths, platform, wipe};

/// How long closing the window waits for the unsaved draft (plan U45).
const DRAFT_SAVE_LIMIT: Duration = Duration::from_secs(2);

/// Pastes kept for a composer that is still storing an earlier one.
const PASTES_WAITING: usize = 4;

/// Menu commands kept for a UI that is still running an earlier one.
const COMMANDS_WAITING: usize = 4;

/// Starts Pulse and runs the window until it closes (the process exits
/// from the window's event loop).
pub fn run() -> ExitCode {
    let home = std::env::home_dir();
    let log_dir = paths::log_dir(home.clone()).ok();
    let live: SharedLive = Arc::new(Mutex::new(Live {
        log_guard: start_logging(log_dir.clone()),
        ..Live::default()
    }));
    pulse_runtime::install_panic_hook();
    let system_locale = sys_locale::get_locale();
    let drafts = DraftKeeper::default();
    // English until the UI has read the language setting (U44); the UI
    // sets the words of the user's language here through this handle.
    let notice_texts = SharedNoticeTexts::new(NoticeTexts::english());
    let (on_notice_click, notice_clicks) = platform::notice_clicks();
    let (runtime, launch, open_files) = match start(home.clone(), &notice_texts, on_notice_click) {
        Ok(runtime) => {
            // Only once this Pulse holds the data lock: another running
            // Pulse may still have files open there.
            let open_files = open_files(home.clone());
            // Left by a run that crashed; before the WebView exists.
            forget_webkit_data(home.as_deref());
            let clock = Arc::new(SystemClock);
            let env = AppEnv {
                pulse: runtime.pulse(),
                clock: clock.clone(),
                time_zone: TimeZone::system(),
                system_locale,
                platform: Platform {
                    save_download: platform::save_download(home.clone(), clock.clone()),
                    open_file: platform::open_file(open_files.clone(), clock),
                    copy_text: platform::copy_text(),
                    wipe: wipe::wipe(live.clone(), open_files.clone(), log_dir, scope()),
                    quit: Arc::new(|| dioxus_desktop::window().close()),
                    system_texts: platform::system_texts(notice_texts.clone()),
                    notice_clicks,
                    pasted_files: PastedFiles::new(PASTES_WAITING),
                    menu_commands: MenuCommands::new(COMMANDS_WAITING),
                    show_unread: platform::show_unread(),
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
    lock(&live).runtime = runtime;
    let dom = VirtualDom::new(Window).with_root_context(launch);
    let closing = Closing {
        live,
        drafts,
        open_files,
        home,
    };
    dioxus_desktop::launch::launch_virtual_dom(dom, config(closing))
}

/// What a wipe deletes: the master key too, unless `PULSE_DATA_DIR`
/// points to another data folder.
fn scope() -> WipeScope {
    wipe_scope(std::env::var_os(paths::DATA_DIR_VAR).is_some_and(|dir| !dir.is_empty()))
}

/// Logs go to `~/Library/Logs/Pulse`; without them Pulse still runs.
fn start_logging(dir: Option<PathBuf>) -> Option<LogGuard> {
    let started = dir
        .ok_or_else(|| anyhow::anyhow!("the home folder is unknown"))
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
    on_notice_click: OnNoticeClick,
) -> Result<PulseRuntime, StartProblem> {
    let data_dir =
        paths::data_dir(std::env::var_os(paths::DATA_DIR_VAR), home).map_err(|error| {
            eprintln!("Pulse could not start: {error}");
            StartProblem::Other
        })?;
    Adapters::system(notice_texts.clone(), on_notice_click)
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

/// Deletes what WebKit keeps on disk, unencrypted: pictures of originals the
/// user loaded, and their servers' cookies. `dioxus-desktop` has no way to
/// ask for a store in memory (ADR 0014). Pulse itself keeps nothing there.
fn forget_webkit_data(home: Option<&Path>) {
    let id = std::env::current_exe().ok().and_then(|exe| webkit_id(&exe));
    if let (Some(home), Some(id)) = (home, id)
        && let Err(error) = delete_webkit_data(home, &id)
    {
        tracing::warn!(kind = ?error.kind(), "WebKit's data could not be removed");
    }
}

/// Empties the opened-files folder; a failure is logged by kind only.
fn clean_open_files(files: &OpenFiles) {
    if let Err(error) = files.clean() {
        tracing::warn!(kind = ?error.kind(), "opened files could not be removed");
    }
}

/// What closing the window ends.
struct Closing {
    /// Pulse and the log, unless a wipe took them.
    live: SharedLive,
    /// The composer's unsaved draft.
    drafts: DraftKeeper,
    /// Files opened in other apps, removed on close.
    open_files: Option<Arc<OpenFiles>>,
    /// The home folder, for WebKit's folders.
    home: Option<PathBuf>,
}

impl Closing {
    /// The unsaved draft is saved, the workers stop (a send in progress
    /// gets its result), then the runtime; opened files and WebKit's folders
    /// are removed, the WebView being gone, then the log is flushed. After a
    /// wipe (waited for, if the window was closed while it ran) only the
    /// runtime is left to stop.
    fn close(self) {
        let Self {
            live,
            drafts,
            open_files,
            home,
        } = self;
        let wiping = lock(&live).wiping.take();
        if let Some(wiping) = wiping {
            let _ = wiping.join();
        }
        let (runtime, log_guard, wiped) = {
            let mut live = lock(&live);
            (live.runtime.take(), live.log_guard.take(), live.wiped)
        };
        // A wipe takes the runtime with it.
        let ran = wiped || runtime.is_some();
        if let Some(runtime) = runtime {
            // Not on this thread: it has the runtime entered, where
            // `shutdown` would skip the grace period.
            let _ = std::thread::spawn(move || {
                // After a wipe the database is gone: nothing to save into.
                if !wiped {
                    save_pending_draft(&runtime, &drafts);
                }
                runtime.shutdown();
            })
            .join();
        }
        if let Some(files) = open_files {
            clean_open_files(&files);
        }
        // Another Pulse, if this one could not start, uses the same folders.
        if ran {
            forget_webkit_data(home.as_deref());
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

/// The page's head. Dioxus serves the page without a charset, and WebKit
/// then reads the stylesheet as Latin-1. Browsers look for the declaration
/// near the start of the page, so it goes before the styles.
fn head() -> String {
    format!("<meta charset=\"utf-8\"><style>{}</style>", stylesheet())
}

/// The window, and on close: [`Closing::close`].
fn config(closing: Closing) -> Config {
    let mut running = Some(closing);
    let window = WindowBuilder::new()
        .with_title("Pulse")
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .with_min_inner_size(LogicalSize::new(f64::from(MIN_WINDOW_WIDTH), 600.0));
    Config::new()
        .with_window(window)
        .with_custom_head(head())
        // `Window` shows ours: building one here would create macOS's
        // application object before `tao` creates its own kind.
        .with_menu(None::<Menu>)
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
    use_show_on_notice_click();
    let (platform, locale) = match use_context::<Launch>() {
        Launch::Running(env) => (Some(env.platform), env.system_locale),
        Launch::Failed { system_locale, .. } => (None, system_locale),
    };
    // In the system's language until the UI has read the setting.
    use_hook(|| {
        menu::show(Language::resolve(LanguageSetting::System, locale.as_deref()).strings());
    });
    use_menu_commands(platform.as_ref().map(|on| on.menu_commands.clone()));
    use_pasted_files(platform.map(|on| on.pasted_files));
    rsx! { App {} }
}

/// Brings the window out of the Dock when a notification is clicked:
/// macOS activates Pulse itself but leaves a minimized window there.
fn use_show_on_notice_click() {
    use_hook(|| {
        let Launch::Running(env) = consume_context::<Launch>() else {
            return;
        };
        let mut clicks = env.platform.notice_clicks;
        spawn(async move {
            while clicks.changed().await.is_ok() {
                let window = dioxus_desktop::window();
                window.set_minimized(false);
                window.set_focus();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without it the page shows "â–¾" for "▾".
    #[test]
    fn the_head_declares_utf_8_before_the_styles() {
        assert!(head().starts_with("<meta charset=\"utf-8\"><style>"));
    }
}
