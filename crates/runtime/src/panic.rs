//! What a panic logs.

/// Replaces the default panic hook with one that logs only where the
/// panic happened (`file:line`), at `error`.
///
/// The payload is never written: a panic message may hold mail content
/// or an address (`docs/ENGINEERING.md` §2). The default hook would print
/// it to stderr, so it is replaced, not wrapped. Call it once, after
/// [`init_logging`](crate::init_logging).
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map_or_else(
            || "an unknown place".to_owned(),
            |at| format!("{}:{}", at.file(), at.line()),
        );
        tracing::error!(%location, "panicked");
    }));
}
