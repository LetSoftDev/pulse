//! Pulse's desktop UI: the screens, components, design tokens, i18n and
//! view logic of the Dioxus client (spec §8, ADR 0012).
//!
//! This crate has no renderer: it builds and tests headless on every
//! platform, and `pulse-client` puts it in a window. It talks to the core
//! only through the [`Pulse`](pulse_core::facade::Pulse) facade and the
//! core's `Clock` port. It never imports `pulse-runtime`, a renderer, or
//! protocol, SQL or crypto crates (`docs/ENGINEERING.md` §1).

pub mod app;
pub mod components;
pub mod context;
pub mod i18n;
pub mod preview;
pub mod screens;
pub mod style;
pub mod view;

#[cfg(test)]
mod test_events;
