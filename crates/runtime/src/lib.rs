//! Pulse's composition root: it opens the data, wires the adapters into
//! the core and owns the background tasks (`docs/ENGINEERING.md` §1).
//!
//! An app calls, in this order: [`init_logging`], [`install_panic_hook`],
//! then starts Pulse.

mod clock;
mod logging;
mod panic;
mod start_error;
mod storage;
mod threads;

pub use clock::SystemClock;
pub use logging::{LogGuard, init_logging};
pub use panic::install_panic_hook;
pub use start_error::StartError;
