//! `mailto:` links and being the Mac's default mail app (ADR 0033).

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use block2::RcBlock;
use futures_util::FutureExt as _;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSError, NSString, NSURL, ns_string};
use pulse_core::rules::MailtoLink;
use pulse_ui::app::{DefaultMail, MailLinks};
use tokio::sync::{oneshot, watch};

use crate::local_data::{BUNDLE_ID, installed_app};
use crate::main_window::on_main;

/// Where the event loop reports the links macOS hands to Pulse.
pub struct FollowLinks(watch::Sender<Option<MailtoLink>>);

/// Both ends of the links' way to the UI. The last link is kept until the UI
/// reads it, so the one that started Pulse is not lost.
pub fn mail_links() -> (FollowLinks, MailLinks) {
    let (sender, links) = watch::channel(None);
    (FollowLinks(sender), links)
}

impl FollowLinks {
    /// macOS opened `urls` with Pulse. Only `mailto:` ones are followed.
    pub fn follow<'a>(&self, urls: impl IntoIterator<Item = &'a str>) {
        if let Some(link) = urls.into_iter().filter_map(MailtoLink::parse).last() {
            self.0.send_replace(Some(link));
        }
    }
}

/// The default mail app, for the UI; `None` unless this Pulse is an
/// [`installed_app`].
pub fn default_mail() -> Option<DefaultMail> {
    let app = installed_app(&std::env::current_exe().ok()?)?.to_path_buf();
    Some(DefaultMail {
        // Reads macOS's register of apps, which may be on disk.
        is_pulse: Arc::new(|| {
            async { tokio::task::spawn_blocking(is_pulse).await.unwrap_or(false) }.boxed()
        }),
        make_pulse: Arc::new(move || {
            let app = app.clone();
            async move {
                let (answer, answered) = oneshot::channel();
                on_main(move || make_pulse(&app.to_string_lossy(), answer));
                let refused = || io::Error::other("macOS kept another mail app");
                let made = answered.await.map_err(io::Error::other)?;
                made.then_some(()).ok_or_else(refused)
            }
            .boxed()
        }),
    })
}

/// Whether the app that opens `mailto:` is a Pulse. Any copy counts: macOS
/// picks one of them itself.
fn is_pulse() -> bool {
    let app = NSURL::URLWithString(ns_string!("mailto:"))
        .and_then(|link| NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&link));
    let id = app
        .and_then(|app| NSBundle::bundleWithURL(&app))
        .and_then(|bundle| bundle.bundleIdentifier());
    id.is_some_and(|id| id.to_string() == BUNDLE_ID)
}

/// Asks macOS to open `mailto:` with `app`, and tells `answer` whether it
/// does now.
fn make_pulse(app: &str, answer: oneshot::Sender<bool>) {
    let answer = Mutex::new(Some(answer));
    let done = RcBlock::new(move |error: *mut NSError| {
        let answer = answer.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(answer) = answer {
            // Nobody waits any more once Pulse quits.
            let _ = answer.send(error.is_null());
        }
    });
    NSWorkspace::sharedWorkspace()
        .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
            &NSURL::fileURLWithPath(&NSString::from_str(app)),
            ns_string!("mailto"),
            Some(&done),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_mail_link_waits_for_the_ui() {
        let (follow, links) = mail_links();
        follow.follow(["https://news.example", "file:///etc/passwd"]);
        assert!(!links.has_changed().unwrap());
        follow.follow([
            "mailto:anna@pulse.example",
            "mailto:boris@pulse.example",
            "https://news.example",
        ]);
        assert!(links.has_changed().unwrap());
        let link = links.borrow().clone().unwrap();
        assert_eq!(link.address.unwrap().as_str(), "boris@pulse.example");
    }
}
