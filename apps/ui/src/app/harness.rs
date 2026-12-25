//! Runs the whole app headless over `FakeCore`, for the container tests
//! (plan I1): build, let tasks run, render to HTML, repeat until the page
//! shows what a test waits for.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dioxus::prelude::*;
use futures_util::FutureExt;
use jiff::tz::TimeZone;
use pulse_core::ConversationId;
use pulse_core::testing::FakeCore;
use tokio::sync::{broadcast, watch};

use super::drafts::DraftKeeper;
use super::env::{AppEnv, Launch, Platform, WipeOutcome};
use super::root::App;
use super::state::AppState;
use crate::context::WindowFocus;

/// Files "saved to Downloads" by the app under test.
pub type Saved = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// What the app under test asked the platform to wipe and to quit.
#[derive(Clone, Default)]
pub struct Wipes {
    /// Wipes asked for.
    pub wiped: Arc<AtomicU32>,
    /// Quits asked for.
    pub quit: Arc<AtomicU32>,
    /// The keychain entries the next wipe reports as left.
    pub keychain_left: Arc<AtomicU32>,
    /// Whether the next wipe reports data files left.
    pub files_left: Arc<AtomicBool>,
}

impl Wipes {
    /// How many wipes and quits were asked for.
    pub fn counts(&self) -> (u32, u32) {
        (
            self.wiped.load(Ordering::SeqCst),
            self.quit.load(Ordering::SeqCst),
        )
    }

    fn platform(&self) -> (super::env::Wipe, super::env::Quit) {
        let (wiped, left, files, quit) = (
            self.wiped.clone(),
            self.keychain_left.clone(),
            self.files_left.clone(),
            self.quit.clone(),
        );
        let wipe: super::env::Wipe = Arc::new(move || {
            wiped.fetch_add(1, Ordering::SeqCst);
            let outcome = WipeOutcome {
                keychain_left: left.load(Ordering::SeqCst),
                files_left: files.load(Ordering::SeqCst),
            };
            async move { Ok(outcome) }.boxed()
        });
        let quit: super::env::Quit = Arc::new(move || {
            quit.fetch_add(1, Ordering::SeqCst);
        });
        (wipe, quit)
    }
}

/// The app over a fake core.
pub struct Harness {
    /// The app.
    pub dom: VirtualDom,
    /// What the platform was asked to save.
    pub saved: Saved,
    /// What the platform was asked to open in another app.
    pub opened: Saved,
    /// What the platform was asked to put on the clipboard.
    pub copied: Arc<Mutex<Vec<String>>>,
    /// Whether the window has focus.
    pub focus: Signal<bool>,
    /// What a running app was given (its platform, its drafts).
    pub env: Option<AppEnv>,
    /// What the platform was asked to wipe and quit.
    pub wipes: Wipes,
    /// The numbers the platform was asked to show on the icon.
    pub badges: Arc<Mutex<Vec<u32>>>,
    /// The notice titles the platform was given, one per language change
    /// (each table's `notice_new_message`).
    pub notice_texts: Arc<Mutex<Vec<&'static str>>>,
    /// The system's side of notification clicks.
    notice_clicks: watch::Sender<Option<ConversationId>>,
}

impl Harness {
    /// The running app over `fake`.
    pub fn running(fake: &FakeCore, focused: bool) -> Self {
        Self::started(fake, focused, None)
    }

    /// The running app, started by a click on the notification of
    /// conversation `clicked`: the click comes before the app is built.
    pub fn started_by_notice(fake: &FakeCore, clicked: ConversationId) -> Self {
        Self::started(fake, true, Some(clicked))
    }

    fn started(fake: &FakeCore, focused: bool, clicked: Option<ConversationId>) -> Self {
        let (saved, opened) = (Saved::default(), Saved::default());
        let (sink, opened_sink) = (saved.clone(), opened.clone());
        let copied = Arc::new(Mutex::new(Vec::new()));
        let copied_sink = copied.clone();
        let wipes = Wipes::default();
        let (wipe, quit) = wipes.platform();
        let notice_texts = Arc::new(Mutex::new(Vec::new()));
        let notice_sink = notice_texts.clone();
        let badges = Arc::new(Mutex::new(Vec::new()));
        let badge_sink = badges.clone();
        let (notice_clicks, clicks) = watch::channel(None);
        if clicked.is_some() {
            notice_clicks.send_replace(clicked);
        }
        let env = AppEnv {
            pulse: fake.core.clone(),
            clock: fake.world.clock.clone(),
            time_zone: TimeZone::UTC,
            system_locale: Some("en-US".into()),
            platform: Platform {
                save_download: Arc::new(move |name, bytes| {
                    sink.lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push((name.clone(), bytes));
                    async move { Ok(name) }.boxed()
                }),
                open_file: Arc::new(move |name, bytes| {
                    opened_sink
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push((name, bytes));
                    async { Ok(()) }.boxed()
                }),
                copy_text: Arc::new(move |text| {
                    copied_sink
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push(text);
                    async { Ok(()) }.boxed()
                }),
                wipe,
                quit,
                system_texts: Arc::new(move |strings| {
                    notice_sink
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push(strings.notice_new_message);
                }),
                notice_clicks: clicks,
                pasted_files: broadcast::Sender::new(1),
                menu_commands: broadcast::Sender::new(1),
                show_unread: Arc::new(move |count| {
                    badge_sink
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push(count);
                }),
            },
            drafts: DraftKeeper::default(),
        };
        let mut harness = Self::launch(Launch::Running(env.clone()), saved, focused);
        harness.env = Some(env);
        harness.opened = opened;
        harness.copied = copied;
        harness.wipes = wipes;
        harness.notice_texts = notice_texts;
        harness.badges = badges;
        harness.notice_clicks = notice_clicks;
        harness
    }

    /// The app with `launch`.
    pub fn launch(launch: Launch, saved: Saved, focused: bool) -> Self {
        let mut dom = VirtualDom::new(App).with_root_context(launch);
        let focus = dom.in_scope(ScopeId::ROOT, || {
            let focus = Signal::new(focused);
            provide_context(WindowFocus(focus));
            focus
        });
        dom.rebuild_in_place();
        Self {
            dom,
            saved,
            opened: Saved::default(),
            copied: Arc::default(),
            focus,
            env: None,
            wipes: Wipes::default(),
            notice_texts: Arc::default(),
            badges: Arc::default(),
            notice_clicks: watch::Sender::new(None),
        }
    }

    /// The user clicks a system notification: of conversation `id`, or
    /// (`None`) of several.
    pub fn click_notice(&self, id: impl Into<Option<ConversationId>>) {
        self.notice_clicks.send_replace(id.into());
    }

    /// The notice titles the platform was given so far.
    pub fn notice_titles(&self) -> Vec<&'static str> {
        self.notice_texts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// What the running app was given.
    pub fn env(&self) -> AppEnv {
        self.env
            .clone()
            .unwrap_or_else(|| panic!("only a running app has an environment"))
    }

    /// Runs `f` in the app's scope (to spawn a handler's task there).
    pub fn act<T>(&self, f: impl FnOnce(AppState) -> T) -> T {
        self.dom
            .in_scope(ScopeId::APP, || f(consume_context::<AppState>()))
    }

    /// Runs `f` in the scope of `component`, which must be shown: what its
    /// event handlers do.
    pub fn act_in<T>(&self, component: &str, f: impl FnOnce(AppState) -> T) -> T {
        // Dioxus tells a component's name, with its path, only in the `Debug`
        // of its scope.
        let name = format!("::{component}\"");
        let shown = (0..10_000)
            .map(ScopeId)
            .filter(|id| self.dom.get_scope(*id).is_some())
            .find(|id| self.dom.in_runtime(|| format!("{id:?}")).contains(&name))
            .unwrap_or_else(|| panic!("{component} is not shown"));
        self.dom
            .in_scope(shown, || f(consume_context::<AppState>()))
    }

    /// Lets the app work until its HTML satisfies `done`, for at most
    /// five seconds; returns that HTML.
    pub async fn until(&mut self, what: &str, done: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let html = self.step().await;
            if done(&html) {
                return html;
            }
            assert!(Instant::now() < deadline, "waited for {what}: {html}");
        }
    }

    /// Lets the app work until `done` (an async check on the core's
    /// state) holds, for at most five seconds.
    pub async fn until_core<F: Future<Output = bool>>(&mut self, what: &str, done: impl Fn() -> F) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let html = self.step().await;
            if done().await {
                return;
            }
            assert!(Instant::now() < deadline, "waited for {what}: {html}");
        }
    }

    /// Lets the app work until `done` holds for the shared state, for at
    /// most five seconds.
    pub async fn until_state(&mut self, what: &str, done: impl Fn(AppState) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let html = self.step().await;
            if self.act(&done) {
                return;
            }
            assert!(Instant::now() < deadline, "waited for {what}: {html}");
        }
    }

    /// Lets the app work for `time` (for checks that something did not
    /// happen).
    pub async fn run_for(&mut self, time: Duration) {
        let deadline = Instant::now() + time;
        while Instant::now() < deadline {
            self.step().await;
        }
    }

    /// One round: pending work runs (up to 30 ms), then the page renders.
    async fn step(&mut self) -> String {
        let _ = tokio::time::timeout(Duration::from_millis(30), self.dom.wait_for_work()).await;
        self.dom.render_immediate_to_vec();
        dioxus_ssr::render(&self.dom)
    }
}
