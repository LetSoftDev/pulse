//! The log file. One test function: the subscriber and the panic hook
//! are process-wide.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::Path;

/// The log file gets Pulse's `info` records and nothing of other crates:
/// they log commands with credentials, server names and window events. A
/// panic logs where it happened, never its payload.
#[test]
fn the_log_file_keeps_what_is_safe() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    let guard = pulse_runtime::init_logging(&logs).unwrap();
    pulse_runtime::install_panic_hook();

    log::info!(target: "async_imap::client", "a LOGIN SECRET-IMAP");
    log::error!(target: "async_imap::client", "SECRET-IMAP");
    // The TLS verifier names the server in a warning.
    log::warn!(target: "rustls_platform_verifier::verification", "SECRET-HOST");
    tracing::error!(target: "a_crate_added_later", "SECRET-NEW");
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
    for kept in ["pulse info kept", "logging.rs:"] {
        assert!(text.contains(kept), "{kept} missing: {text}");
    }
    // The wipe deletes the files this rule names, and only those.
    let names: Vec<String> = std::fs::read_dir(&logs)
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(!names.is_empty());
    for name in &names {
        assert!(pulse_runtime::is_log_file_name(name), "{name}");
    }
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
