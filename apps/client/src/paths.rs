//! Where Pulse keeps its data and logs on macOS (plan U16).

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{Context as _, Result};

/// The environment variable that moves the data folder (contributors, a
/// fresh profile).
#[cfg(target_os = "macos")]
pub const DATA_DIR_VAR: &str = "PULSE_DATA_DIR";

/// The data folder: `PULSE_DATA_DIR` when set and not empty, else
/// `~/Library/Application Support/Pulse`.
pub fn data_dir(env_override: Option<OsString>, home: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(dir) = env_override.filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    Ok(home_of(home)?.join("Library/Application Support/Pulse"))
}

/// The log folder: `~/Library/Logs/Pulse`.
pub fn log_dir(home: Option<PathBuf>) -> Result<PathBuf> {
    Ok(home_of(home)?.join("Library/Logs/Pulse"))
}

/// Where saved files go: `~/Downloads`.
pub fn downloads_dir(home: Option<PathBuf>) -> Result<PathBuf> {
    Ok(home_of(home)?.join("Downloads"))
}

/// Where files opened in another app are written (plan U33):
/// `~/Library/Caches/pulse-open-files`. Per user and outside Time Machine;
/// a sibling of WebKit's cache folders, never their parent, so emptying
/// it never touches them.
pub fn open_files_dir(home: Option<PathBuf>) -> Result<PathBuf> {
    Ok(home_of(home)?.join("Library/Caches/pulse-open-files"))
}

fn home_of(home: Option<PathBuf>) -> Result<PathBuf> {
    home.filter(|home| home.is_absolute())
        .context("the home folder is unknown")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> Option<PathBuf> {
        Some(PathBuf::from("/Users/tester"))
    }

    #[test]
    fn the_override_wins() {
        let dir = data_dir(Some("/tmp/pulse-dev".into()), home()).ok();
        assert_eq!(dir, Some(PathBuf::from("/tmp/pulse-dev")));
    }

    #[test]
    fn the_default_is_application_support() {
        for unset in [None, Some(OsString::new())] {
            let dir = data_dir(unset, home()).ok();
            assert_eq!(
                dir,
                Some(PathBuf::from(
                    "/Users/tester/Library/Application Support/Pulse"
                ))
            );
        }
        assert_eq!(
            log_dir(home()).ok(),
            Some(PathBuf::from("/Users/tester/Library/Logs/Pulse"))
        );
        assert_eq!(
            downloads_dir(home()).ok(),
            Some(PathBuf::from("/Users/tester/Downloads"))
        );
        assert_eq!(
            open_files_dir(home()).ok(),
            Some(PathBuf::from(
                "/Users/tester/Library/Caches/pulse-open-files"
            ))
        );
    }

    #[test]
    fn no_home_is_an_error() {
        assert!(data_dir(None, None).is_err());
        assert!(log_dir(Some(PathBuf::from("relative"))).is_err());
        assert!(open_files_dir(None).is_err());
    }
}
