//! Pulse's window: closing it leaves Pulse running in the menu bar, and the
//! icon there, the Dock and a notification bring it back (ADR 0030).

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Weak};
use std::time::Duration;

use dioxus::prelude::*;
use dioxus_desktop::tao::event::Event;
use dioxus_desktop::tao::platform::macos::WindowExtMacOS as _;
use dioxus_desktop::{
    DesktopContext, WeakDesktopContext, WindowCloseBehaviour, WindowEvent, use_muda_event_handler,
    use_wry_event_handler,
};
use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventType};
use pulse_core::facade::Pulse;

use crate::{app_lock, menu, tray};

/// How long macOS takes to leave full screen.
const LEAVING_FULL_SCREEN: Duration = Duration::from_secs(1);

thread_local! {
    /// Weak: WebKit's folders are deleted once the window is really gone.
    static WINDOW: RefCell<Option<WeakDesktopContext>> = const { RefCell::new(None) };
    /// Weak, too: whoever holds Pulse keeps another one out of its data.
    static PULSE: RefCell<Option<Weak<dyn Pulse>>> = const { RefCell::new(None) };
    /// The window was closed in full screen and is hidden once it has left.
    static LEAVING: Cell<bool> = const { Cell::new(false) };
}

/// Runs `work` on the main thread, where windows and menus live. It does not
/// wait for the UI, which may stand still while its window is closed.
pub fn on_main(work: impl FnOnce() + Send + 'static) {
    DispatchQueue::main().exec_async(work);
}

/// The window, on the main thread while it exists.
pub fn window() -> Option<DesktopContext> {
    WINDOW.with_borrow(|window| window.as_ref()?.upgrade())
}

/// Whether the window is there to be seen: neither closed nor in the Dock.
/// Only on the main thread.
pub fn is_visible() -> bool {
    window().is_some_and(|window| window.is_visible())
}

/// Whether the key being pressed is held down and repeats. Only on the main
/// thread.
pub fn key_repeats() -> bool {
    let event = MainThreadMarker::new()
        .and_then(|main_thread| NSApplication::sharedApplication(main_thread).currentEvent());
    // Only keys can be asked whether they repeat.
    event.is_some_and(|event| event.r#type() == NSEventType::KeyDown && event.isARepeat())
}

/// Brings the window to the front, also out of the Dock. Only on the main
/// thread.
pub fn show() {
    LEAVING.set(false);
    lock_if_due();
    if let Some(window) = window() {
        window.set_minimized(false);
        window.set_visible(true);
        window.set_focus();
    }
}

/// Whether Pulse is locked. Only on the main thread.
pub fn is_locked() -> bool {
    pulse().is_some_and(|pulse| pulse.app_lock().locked)
}

/// Takes the mail off the page while Pulse is locked, and only then. Only on the
/// main thread.
pub fn follow_lock() {
    if let Some(window) = window() {
        let script = app_lock::page_script(is_locked());
        if window.webview.evaluate_script(&script).is_err() {
            tracing::warn!("the page could not be told of the lock");
        }
    }
}

/// The window is about to be seen, or just was: Pulse locks if its time has run
/// out. Only on the main thread.
pub fn lock_if_due() {
    if let Some(pulse) = pulse() {
        app_lock::lock_if_due(&*pulse);
        follow_lock();
    }
}

fn pulse() -> Option<Arc<dyn Pulse>> {
    PULSE.with_borrow(|pulse| pulse.as_ref()?.upgrade())
}

/// Puts the number on the Dock icon; 0 shows none. Only on the main thread.
pub fn show_unread(unread: u32) {
    if let Some(window) = window() {
        window.set_badge_label((unread > 0).then(|| unread.to_string()));
    }
}

/// From now on closing the window quits; one that is closed already comes
/// back. Only on the main thread.
pub fn stop_hiding() {
    LEAVING.set(false);
    if let Some(window) = window() {
        window.set_close_behavior(WindowCloseBehaviour::WindowCloses);
        if !is_visible() {
            show();
        }
    }
}

/// Closes the window for good, and Pulse with it. Only on the main thread.
pub fn quit() {
    if let Some(window) = window() {
        window.set_close_behavior(WindowCloseBehaviour::WindowCloses);
        window.close();
    }
}

/// Keeps the window for the functions above and listens to what shows it.
/// `hides`: closing it leaves Pulse running. `pulse` says whether it may show
/// mail.
pub fn use_main_window(hides: bool, pulse: Option<&Arc<dyn Pulse>>) {
    use_hook(|| {
        let window = dioxus_desktop::window();
        WINDOW.set(Some(std::rc::Rc::downgrade(&window)));
        PULSE.set(pulse.map(Arc::downgrade));
        // Starting at login is up to the switch in Settings. macOS would also
        // reopen what ran at logout, with its window.
        if let Some(main_thread) = MainThreadMarker::new() {
            NSApplication::sharedApplication(main_thread).disableRelaunchOnLogin();
        }
    });
    // `on_main`: the event loop is still busy with the event.
    use_muda_event_handler(|event| match event.id().as_ref() {
        tray::OPEN => on_main(show),
        menu::QUIT => on_main(quit),
        _ => {}
    });
    use_wry_event_handler(move |event, _| match event {
        // A click on the Dock icon, or Pulse opened once more.
        Event::Reopen {
            has_visible_windows: false,
            ..
        } => on_main(show),
        Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } if hides => leave_full_screen(),
        _ => {}
    });
}

/// A window hidden in full screen leaves a black screen behind: it leaves
/// that first, and is hidden again in case macOS brought it back.
fn leave_full_screen() {
    let Some(window) = window().filter(|window| window.fullscreen().is_some()) else {
        return;
    };
    window.set_fullscreen(false);
    LEAVING.set(true);
    tokio::spawn(async {
        tokio::time::sleep(LEAVING_FULL_SCREEN).await;
        on_main(|| {
            if LEAVING.take()
                && let Some(window) = self::window()
            {
                window.set_visible(false);
            }
        });
    });
}
