//! Tells the core that somebody uses Pulse, which keeps the app lock open
//! (ADR 0041).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dioxus::prelude::*;
use dioxus_desktop::tao::event::{DeviceEvent, Event};
use dioxus_desktop::use_wry_event_handler;
use pulse_core::facade::Pulse;

use crate::app_lock::tell;

/// Scrolling and keys: the WebView keeps them to itself.
const SCRIPT: &str = include_str!("in_use.js");

/// The core is told of use no more often than this.
const TOLD_EVERY: Duration = Duration::from_secs(2);

/// Tells the core that somebody uses Pulse, whatever they do in its window.
pub fn use_in_use(pulse: Option<Arc<dyn Pulse>>) {
    let used = use_hook(|| {
        let told = Cell::new(None::<Instant>);
        Rc::new(move || {
            let Some(pulse) = pulse.clone() else { return };
            if told.get().is_some_and(|at| at.elapsed() < TOLD_EVERY) {
                return;
            }
            told.set(Some(Instant::now()));
            // Tokio's: the UI's own tasks wait for the page.
            tokio::spawn(async move { tell(pulse.app_used().await) });
        })
    });
    let moved = used.clone();
    // The mouse in any part of the window, also in the frame of an original,
    // of which the script hears nothing.
    use_wry_event_handler(move |event, _| {
        if let Event::DeviceEvent {
            event: DeviceEvent::MouseMotion { .. } | DeviceEvent::Button { .. },
            ..
        } = event
        {
            moved();
        }
    });
    use_effect(move || {
        let used = used.clone();
        spawn(async move {
            let mut script = dioxus_document::eval(SCRIPT);
            while script.recv::<bool>().await.is_ok() {
                used();
            }
        });
    });
}
