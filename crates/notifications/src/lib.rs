//! Desktop notifications: the `Notifier` port of `pulse-core` (spec §2.2,
//! ADR 0010).
//!
//! The core decides whether a notice is shown and what it may say
//! (`NoticeService`); this crate only words it ([`render`]) and hands it
//! to the operating system, which reports a click back as the notice's
//! conversation ([`OnNoticeClick`]).

mod clicks;
#[cfg(target_os = "macos")]
mod macos;
// Also built by tests on macOS, so the fallback keeps compiling where
// CI has no other target.
#[cfg(any(not(target_os = "macos"), test))]
mod other;
mod texts;

pub use clicks::OnNoticeClick;
#[cfg(target_os = "macos")]
pub use macos::DesktopNotifier;
#[cfg(not(target_os = "macos"))]
pub use other::DesktopNotifier;
pub use texts::{
    MAX_BODY_CHARS, MAX_TITLE_CHARS, NoticeTexts, Rendered, SharedNoticeTexts, render,
};
