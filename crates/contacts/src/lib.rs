//! The user's address book: the `AddressBook` port of `pulse-core`
//! (ADR 0037). It is only ever read.

#[cfg(target_os = "macos")]
mod macos;
// Also built by tests on macOS, so the fallback keeps compiling where CI has
// no other target.
#[cfg(any(not(target_os = "macos"), test))]
mod other;

#[cfg(target_os = "macos")]
pub use macos::SystemAddressBook;
#[cfg(not(target_os = "macos"))]
pub use other::SystemAddressBook;
