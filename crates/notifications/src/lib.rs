//! Desktop notifications: the `Notifier` port of `pulse-core` (spec §2.2,
//! ADR 0010).
//!
//! The core decides whether a notice is shown and what it may say
//! (`NoticeService`); this crate only words it ([`render`]) and hands it
//! to the operating system, which reports back what the user did with it
//! ([`OnNoticeResponse`]).

#[cfg(target_os = "macos")]
mod macos;
// Also built by tests on macOS, so the fallback keeps compiling where
// CI has no other target.
#[cfg(any(not(target_os = "macos"), test))]
mod other;
mod responses;
mod texts;

#[cfg(target_os = "macos")]
pub use macos::DesktopNotifier;
#[cfg(not(target_os = "macos"))]
pub use other::DesktopNotifier;
pub use responses::{NoticeAction, NoticeResponse, OnNoticeResponse};
pub use texts::{
    MAX_BODY_CHARS, MAX_TITLE_CHARS, NoticeTexts, Rendered, SharedNoticeTexts, render,
};
