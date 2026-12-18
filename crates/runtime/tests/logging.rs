//! The log file. One test function: the subscriber and the panic hook
//! are process-wide.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::Path;

/// The log file gets Pulse's `info` records and everyone's warnings,
/// never other crates' lower levels (the IMAP and SMTP crates log
/// commands, credentials included) nor anything from the window crates,
/// and a panic logs where it happened, never its payload.
#[test]
fn the_log_file_keeps_what_is_safe() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    let guard = pulse_runtime::init_logging(&logs).unwrap();
    pulse_runtime::install_panic_hook();

    log::info!(target: "async_imap::client", "a LOGIN SECRET-IMAP");
    log::warn!(target: "async_imap::client", "imap warning kept");
    tracing::info!(target: "mail_send", "AUTH SECRET-SMTP");
    tracing::info!(target: "hyper", "SECRET-THIRD-PARTY");
    tracing::info!(target: "pulse_runtime", "pulse info kept");
    // dioxus-desktop logs a whole IPC event (a typed password, the
    // composer's text) at `error` when it cannot parse it.
    tracing::error!(target: "dioxus_desktop::ipc", "SECRET-WINDOW");
    tracing::error!(target: "dioxus_core", "SECRET-WINDOW");
    tracing::error!(target: "dioxus_html", "SECRET-WINDOW");
    tracing::error!(target: "dioxus_signals", "SECRET-WINDOW");
    tracing::error!(target: "wry::webview", "SECRET-WINDOW");
    tracing::error!(target: "tao", "SECRET-WINDOW");
    std::panic::catch_unwind(|| panic!("SECRET-PAYLOAD")).unwrap_err();
    drop(guard);

    let text = read_logs(&logs);
    assert!(!text.contains("SECRET"), "{text}");
    for kept in ["imap warning kept", "pulse info kept", "logging.rs:"] {
        assert!(text.contains(kept), "{kept} missing: {text}");
    }
    assert!(
        std::fs::read_dir(&logs).unwrap().all(|file| file
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("pulse.")),
        "files are named pulse.<date>.log"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&logs).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}

fn read_logs(dir: &Path) -> String {
    let mut text = String::new();
    for file in std::fs::read_dir(dir).unwrap() {
        text += &std::fs::read_to_string(file.unwrap().path()).unwrap();
    }
    text
}
