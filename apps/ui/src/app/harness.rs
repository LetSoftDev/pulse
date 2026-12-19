//! Runs the whole app headless over `FakeCore`, for the container tests
//! (plan I1): build, let tasks run, render to HTML, repeat until the page
//! shows what a test waits for.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dioxus::prelude::*;
use futures_util::FutureExt;
use jiff::tz::TimeZone;
use pulse_core::testing::FakeCore;

use super::drafts::DraftKeeper;
use super::env::{AppEnv, Launch, Platform};
use super::root::App;
use super::state::AppState;
use crate::context::WindowFocus;

/// Files "saved to Downloads" by the app under test.
pub type Saved = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// The app over a fake core.
pub struct Harness {
    /// The app.
    pub dom: VirtualDom,
    /// What the platform was asked to save.
    pub saved: Saved,
    /// What the platform was asked to open in another app.
    pub opened: Saved,
    /// Whether the window has focus.
    pub focus: Signal<bool>,
    /// What a running app was given (its platform, its drafts).
    pub env: Option<AppEnv>,
}

impl Harness {
    /// The running app over `fake`.
    pub fn running(fake: &FakeCore, focused: bool) -> Self {
        let (saved, opened) = (Saved::default(), Saved::default());
        let (sink, opened_sink) = (saved.clone(), opened.clone());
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
            },
            drafts: DraftKeeper::default(),
        };
        let mut harness = Self::launch(Launch::Running(env.clone()), saved, focused);
        harness.env = Some(env);
        harness.opened = opened;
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
            focus,
            env: None,
        }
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
