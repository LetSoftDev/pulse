//! Whether the user is the owner of the computer: the `OwnerCheck` port of
//! `pulse-core` (ADR 0041).

#[cfg(target_os = "macos")]
mod macos;
// Also built by tests on macOS, so the fallback keeps compiling where CI has
// no other target.
#[cfg(any(not(target_os = "macos"), test))]
mod other;

#[cfg(target_os = "macos")]
pub use macos::SystemOwnerCheck;
#[cfg(not(target_os = "macos"))]
pub use other::SystemOwnerCheck;
