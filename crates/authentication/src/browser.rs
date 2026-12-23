//! Opening the sign-in page in the user's browser.

use std::io;

/// Opens `url` in the default browser, and waits until that is under way.
/// Only `https://` URLs are opened, so a bad provider entry cannot open a
/// file or an app.
///
/// On macOS the URL goes through AppKit, not `/usr/bin/open`: it holds the
/// user's address, and every user of the Mac can read the arguments of a
/// running program.
pub fn system_browser(url: &str) -> io::Result<()> {
    if !url.starts_with("https://") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not an https URL",
        ));
    }
    webbrowser::open(url)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_https_is_opened() {
        let error = super::system_browser("file:///etc/passwd").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }
}
