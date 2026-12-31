//! Pulse for macOS: starts `pulse-runtime` and opens the desktop window
//! with `pulse-ui` in it (ADR 0012). On other systems it says so and
//! exits: the WebView is linked only on macOS for now.

#[cfg(any(target_os = "macos", test))]
mod app_lock;
#[cfg(any(target_os = "macos", test))]
mod background;
#[cfg(target_os = "macos")]
mod blink;
#[cfg(target_os = "macos")]
mod default_mail;
#[cfg(any(target_os = "macos", test))]
mod files;
#[cfg(target_os = "macos")]
mod in_use;
#[cfg(any(target_os = "macos", test))]
mod local_data;
#[cfg(any(target_os = "macos", test))]
mod login_item;
#[cfg(target_os = "macos")]
mod main_window;
#[cfg(target_os = "macos")]
mod menu;
#[cfg(any(target_os = "macos", test))]
mod navigation;
#[cfg(any(target_os = "macos", test))]
mod notice_responses;
#[cfg(any(target_os = "macos", test))]
mod open_files;
#[cfg(target_os = "macos")]
mod paste;
#[cfg(any(target_os = "macos", test))]
mod paths;
#[cfg(target_os = "macos")]
mod platform;
#[cfg(target_os = "macos")]
mod print;
#[cfg(any(target_os = "macos", test))]
mod quarantine;
#[cfg(any(target_os = "macos", test))]
mod start;
#[cfg(target_os = "macos")]
mod system_side;
#[cfg(target_os = "macos")]
mod tray;
#[cfg(target_os = "macos")]
mod window;
#[cfg(target_os = "macos")]
mod wipe;

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "macos")]
    {
        window::run()
    }
    #[cfg(not(target_os = "macos"))]
    {
        eprintln!(
            "Pulse {}: the desktop app runs on macOS only for now",
            env!("CARGO_PKG_VERSION")
        );
        std::process::ExitCode::FAILURE
    }
}
