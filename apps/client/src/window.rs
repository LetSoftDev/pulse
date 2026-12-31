//! The macOS app: Pulse's runtime, the WebView window, and the shutdown
//! when Pulse quits (plan decision 2) or after a wipe (U34).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dioxus::prelude::*;
use dioxus_desktop::muda::Menu;
use dioxus_desktop::tao::event::Event;
use dioxus_desktop::tao::event_loop::EventLoopBuilder;
use dioxus_desktop::tao::platform::macos::EventLoopExtMacOS as _;
use dioxus_desktop::{
    Config, LogicalSize, WindowBuilder, WindowCloseBehaviour, WindowEvent, use_wry_event_handler,
};
use jiff::tz::TimeZone;
use pulse_core::model::LanguageSetting;
use pulse_runtime::{
    Adapters, LogGuard, NoticeTexts, OnNoticeResponse, PulseRuntime, SharedNoticeTexts,
    SystemClock, WipeScope,
};
use pulse_ui::app::{App, AppEnv, DraftKeeper, Launch, MenuCommands, PastedFiles, Platform};
use pulse_ui::context::WindowFocus;
use pulse_ui::i18n::Language;
use pulse_ui::screens::StartProblem;
use pulse_ui::style::{MIN_WINDOW_WIDTH, stylesheet};

use crate::default_mail::FollowLinks;
use crate::in_use::use_in_use;
use crate::local_data::{delete_webkit_data, webkit_id, wipe_scope};
use crate::login_item::{AT_LOGIN, LoginItem};
use crate::main_window::use_main_window;
use crate::menu::use_menu_commands;
use crate::navigation::allow_navigation;
use crate::open_files::OpenFiles;
use crate::paste::use_pasted_files;
use crate::start::problem_of;
use crate::system_side::{SystemSide, use_system_side};
use crate::wipe::{Extras, Live, SharedLive, lock};
use crate::{default_mail, main_window, menu, notice_responses, paths, platform, print, wipe};

/// How long quitting waits for the unsaved draft (plan U45).
const DRAFT_SAVE_LIMIT: Duration = Duration::from_secs(2);

/// Pastes kept for a composer that is still storing an earlier one.
const PASTES_WAITING: usize = 4;

/// Menu commands kept for a UI that is still running an earlier one.
const COMMANDS_WAITING: usize = 4;

/// Whether the window stays closed at the start, and Pulse runs on when it is
/// closed later. Not if Pulse could not start: its window says why.
#[derive(Clone, Copy)]
struct Hides {
    at_start: bool,
    when_closed: bool,
}

/// Pulse, started or not.
struct Started {
    /// What the UI gets.
    launch: Launch,
    /// `None` if Pulse could not start.
    runtime: Option<PulseRuntime>,
    side: Option<SystemSide>,
    open_files: Option<Arc<OpenFiles>>,
}

/// Starts Pulse and runs it until it quits (the process exits from the
/// window's event loop).
pub fn run() -> ExitCode {
    let home = std::env::home_dir();
    let at_login = std::env::args_os().any(|argument| argument == AT_LOGIN);
    let log_dir = paths::log_dir(home.clone()).ok();
    let live: SharedLive = Arc::new(Mutex::new(Live {
        log_guard: start_logging(log_dir.clone()),
        ..Live::default()
    }));
    pulse_runtime::install_panic_hook();
    let drafts = DraftKeeper::default();
    // English until `SystemSide` has read the language setting (U44).
    let notice_texts = SharedNoticeTexts::new(NoticeTexts::english());
    let (on_response, notice_clicks, pressed) = notice_responses::channels();
    let (follow_links, mail_links) = default_mail::mail_links();
    let started = match start(home.clone(), &notice_texts, on_response) {
        Ok(runtime) => {
            let side = SystemSide {
                pulse: runtime.pulse(),
                locale: sys_locale::get_locale(),
                notice_texts,
                notice_clicks,
                mail_links,
                login_item: login_item(home.as_deref()),
            };
            lock(&live).buttons = Some(notice_responses::start(&runtime, pressed, &drafts));
            started(runtime, side, home.as_deref(), log_dir, &live, &drafts)
        }
        // Another one runs already; nobody asked for a window to say so.
        Err(StartProblem::AlreadyRunning) if at_login => return ExitCode::SUCCESS,
        Err(problem) => failed(problem),
    };
    // Dioxus polls its tasks with this handle, so the facade's futures
    // run on Pulse's runtime; without one Dioxus builds its own.
    let handle = started.runtime.as_ref().map(PulseRuntime::handle);
    let _entered = handle.as_ref().map(tokio::runtime::Handle::enter);
    lock(&live).runtime = started.runtime;
    let hides = Hides {
        at_start: at_login && started.side.is_some(),
        when_closed: started.side.is_some(),
    };
    let dom = VirtualDom::new(Window)
        .with_root_context(started.launch)
        .with_root_context(hides)
        .with_root_context(started.side);
    let closing = Closing {
        live,
        drafts,
        open_files: started.open_files,
        home,
    };
    dioxus_desktop::launch::launch_virtual_dom(dom, config(closing, follow_links, hides))
}

/// Only the window, which says why.
fn failed(problem: StartProblem) -> Started {
    Started {
        launch: Launch::Failed {
            problem,
            system_locale: sys_locale::get_locale(),
            quit: Arc::new(main_window::quit),
        },
        runtime: None,
        side: None,
        open_files: None,
    }
}

/// The running Pulse: cleans up after an earlier run and gives the UI its
/// environment.
fn started(
    runtime: PulseRuntime,
    side: SystemSide,
    home: Option<&Path>,
    log_dir: Option<PathBuf>,
    live: &SharedLive,
    drafts: &DraftKeeper,
) -> Started {
    let home = home.map(Path::to_path_buf);
    // Only once this Pulse holds the data lock: another running Pulse may
    // still have files open there.
    let open_files = open_files(home.clone());
    // Left by a run that crashed; before the WebView exists.
    forget_webkit_data(home.as_deref());
    let clock = Arc::new(SystemClock);
    let extras = Extras {
        open_files: open_files.clone(),
        login_item: side.login_item.clone(),
        log_dir,
    };
    let env = AppEnv {
        pulse: runtime.pulse(),
        clock: clock.clone(),
        time_zone: TimeZone::system(),
        system_locale: side.locale.clone(),
        platform: Platform {
            save_download: platform::save_download(home, clock.clone()),
            open_file: platform::open_file(open_files.clone(), clock.clone()),
            open_meeting: platform::open_meeting(open_files.clone(), clock),
            copy_text: platform::copy_text(),
            print: print::print(),
            wipe: wipe::wipe(live.clone(), extras, scope()),
            quit: Arc::new(main_window::quit),
            notice_clicks: side.notice_clicks.clone(),
            mail_links: side.mail_links.clone(),
            default_mail: default_mail::default_mail(),
            pasted_files: PastedFiles::new(PASTES_WAITING),
            menu_commands: MenuCommands::new(COMMANDS_WAITING),
        },
        drafts: drafts.clone(),
    };
    Started {
        launch: Launch::Running(Box::new(env)),
        runtime: Some(runtime),
        side: Some(side),
        open_files,
    }
}

/// The launch agent. None for a data folder of its own: Pulse would start
/// with the usual one at login.
fn login_item(home: Option<&Path>) -> Option<LoginItem> {
    if scope() == WipeScope::KeepMasterKey {
        return None;
    }
    LoginItem::new(home?, &std::env::current_exe().ok()?)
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
    on_response: OnNoticeResponse,
) -> Result<PulseRuntime, StartProblem> {
    let data_dir =
        paths::data_dir(std::env::var_os(paths::DATA_DIR_VAR), home).map_err(|error| {
            eprintln!("Pulse could not start: {error}");
            StartProblem::Other
        })?;
    Adapters::system(notice_texts.clone(), on_response)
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

/// What quitting ends.
struct Closing {
    /// Pulse and the log, unless a wipe took them.
    live: SharedLive,
    /// The composer's unsaved draft.
    drafts: DraftKeeper,
    /// Files opened in other apps, removed then.
    open_files: Option<Arc<OpenFiles>>,
    /// The home folder, for WebKit's folders.
    home: Option<PathBuf>,
}

impl Closing {
    /// The unsaved draft is saved, the workers stop (a send in progress
    /// gets its result), then the runtime; opened files and WebKit's folders
    /// are removed, the WebView being gone, then the log is flushed. After a
    /// wipe (waited for, if Pulse quits while it runs) only the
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
/// [`DRAFT_SAVE_LIMIT`]. A failure is ignored: Pulse is quitting, and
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

/// The window, and on quitting: [`Closing::close`].
fn config(closing: Closing, follow_links: FollowLinks, hides: Hides) -> Config {
    let mut running = Some(closing);
    let window = WindowBuilder::new()
        .with_title("Pulse")
        .with_visible(!hides.at_start)
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .with_min_inner_size(LogicalSize::new(f64::from(MIN_WINDOW_WIDTH), 600.0));
    let mut events = EventLoopBuilder::with_user_event().build();
    // At login the user is busy with something else.
    events.set_activate_ignoring_other_apps(!hides.at_start);
    Config::new()
        .with_event_loop(events)
        .with_window(window)
        .with_close_behaviour(if hides.when_closed {
            WindowCloseBehaviour::WindowHides
        } else {
            WindowCloseBehaviour::WindowCloses
        })
        // It opens its menu instead.
        .with_tray_icon_show_window_on_click(false)
        .with_custom_head(head())
        // `Window` shows ours: building one here would create macOS's
        // application object before `tao` creates its own kind.
        .with_menu(None::<Menu>)
        // Only an original's sandboxed frame may load (ADR 0014); links
        // in it reach the system browser through dioxus-desktop.
        .with_navigation_handler(allow_navigation)
        .with_custom_event_handler(move |event, _| {
            match event {
                // Here, not in a component: the one that starts Pulse comes
                // before the window is there.
                Event::Opened { urls } => {
                    follow_links.follow(urls.iter().map(|url| url.as_str()));
                }
                Event::LoopDestroyed => {
                    print::forget_pages();
                    if let Some(closing) = running.take() {
                        closing.close();
                    }
                }
                _ => {}
            }
        })
}

/// The app inside the window, told when the window gains or loses focus
/// (conversations are marked read only while it has focus).
#[component]
fn Window() -> Element {
    let hides = use_context::<Hides>();
    let mut focused = use_signal(|| !hides.at_start);
    use_context_provider(|| WindowFocus(focused));
    use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            event: WindowEvent::Focused(now),
            ..
        } = event
        {
            if *now {
                main_window::lock_if_due();
            }
            focused.set(*now);
        }
    });
    let (platform, pulse, locale) = match use_context::<Launch>() {
        Launch::Running(env) => (Some(env.platform), Some(env.pulse), env.system_locale),
        Launch::Failed { system_locale, .. } => (None, None, system_locale),
    };
    use_main_window(hides.when_closed, pulse.as_ref());
    // In the system's language until the setting is read.
    let s = Language::resolve(LanguageSetting::System, locale.as_deref()).strings();
    use_hook(|| menu::show(s));
    use_system_side(use_context::<Option<SystemSide>>(), s);
    use_in_use(pulse.clone());
    use_menu_commands(platform.as_ref().map(|on| on.menu_commands.clone()), pulse);
    use_pasted_files(platform.map(|on| on.pasted_files));
    rsx! { App {} }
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
