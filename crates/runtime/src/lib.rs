//! Pulse's composition root: it opens the data, wires the adapters into
//! the core and owns the background tasks (`docs/ENGINEERING.md` §1).
//!
//! An app calls, in this order: [`init_logging`], [`install_panic_hook`],
//! [`PulseRuntime::start`] with [`Adapters::system`], then uses
//! [`PulseRuntime::pulse`] until it calls [`PulseRuntime::shutdown`].

mod adapters;
mod clock;
mod logging;
mod panic;
mod runtime;
mod start_error;
mod storage;
mod threads;
mod wipe;

pub use adapters::Adapters;
pub use clock::SystemClock;
pub use logging::{LogGuard, init_logging, is_log_file_name};
pub use panic::install_panic_hook;
/// The notification wording: the app passes a [`SharedNoticeTexts`] to
/// [`Adapters::system`] and sets the [`NoticeTexts`] of the user's
/// language in it. [`OnNoticeResponse`] is told what the user did with a
/// notice.
pub use pulse_notifications::{
    NoticeAction, NoticeResponse, NoticeTexts, OnNoticeResponse, SharedNoticeTexts,
};
pub use runtime::PulseRuntime;
pub use start_error::{StartError, StartErrorKind};
pub use wipe::{WipeError, WipeScope};
