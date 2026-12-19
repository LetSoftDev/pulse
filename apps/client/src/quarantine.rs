//! Marking a file Pulse wrote as downloaded from the internet (plan C4,
//! U48): the `com.apple.quarantine` flag makes Gatekeeper check it before
//! anything runs and Office open it in Protected View, as for a file a
//! browser saved.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

/// The tool that writes extended attributes; ships with macOS.
const XATTR: &str = "/usr/bin/xattr";
/// The extended attribute Gatekeeper reads.
const ATTRIBUTE: &str = "com.apple.quarantine";

/// The flag's value for a file written at `unix_seconds`: the flags
/// (`0081`: downloaded, not yet opened), the time in lower-case hex, and
/// the app that wrote it.
pub fn flag_value(unix_seconds: u64) -> String {
    format!("0081;{unix_seconds:x};Pulse;")
}

/// `xattr -w com.apple.quarantine <value> <path>`: run without a shell,
/// so no part of the name is ever interpreted.
pub fn tag_command(unix_seconds: u64, path: &Path) -> Command {
    let mut command = Command::new(XATTR);
    command.args([
        OsString::from("-w"),
        OsString::from(ATTRIBUTE),
        OsString::from(flag_value(unix_seconds)),
        path.as_os_str().to_owned(),
    ]);
    command
}

/// Tags the file at `path`; an error when `xattr` cannot run or fails.
#[cfg(target_os = "macos")]
pub fn tag(unix_seconds: u64, path: &Path) -> std::io::Result<()> {
    let status = tag_command(unix_seconds, path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("xattr could not tag the file"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_value_has_the_hex_time_and_pulse() {
        assert_eq!(flag_value(1_797_433_920), "0081;6b22aa40;Pulse;");
        assert_eq!(flag_value(0), "0081;0;Pulse;");
    }

    #[test]
    fn xattr_gets_exactly_four_arguments_and_no_shell() {
        let path = Path::new("/Users/tester/Library/Caches/pulse-open-files/open-x/a b;$(c).pdf");
        let command = tag_command(1_797_433_920, path);
        assert_eq!(command.get_program(), "/usr/bin/xattr");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(
            args,
            [
                "-w",
                "com.apple.quarantine",
                "0081;6b22aa40;Pulse;",
                path.as_os_str().to_str().unwrap_or_default(),
            ]
        );
    }
}
