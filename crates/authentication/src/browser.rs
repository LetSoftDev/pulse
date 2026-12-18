//! Opening the sign-in page in the user's browser.

use std::io;
use std::process::{Command, Stdio};

/// Opens `url` in the default browser (`open` on macOS, `xdg-open` on
/// Linux). Only `https://` URLs are opened, so a bad provider entry cannot
/// open a file or an app. The URL is one argument, never passed through a
/// shell.
pub fn system_browser(url: &str) -> io::Result<()> {
    if !url.starts_with("https://") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not an https URL",
        ));
    }
    let Some(opener) = opener() else {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no browser opener on this platform",
        ));
    };
    let mut child = Command::new(opener)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reap the opener when it exits, without blocking the caller.
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn opener() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("/usr/bin/open")
    } else if cfg!(target_os = "linux") {
        Some("xdg-open")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_https_is_opened() {
        let error = super::system_browser("file:///etc/passwd").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }
}
