//! Starting Pulse when the user logs in: a launch agent, one file in
//! `~/Library/LaunchAgents` that macOS reads at login (ADR 0030).

use std::ffi::OsStr;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use crate::local_data::{BUNDLE_ID, app_bundle};

/// The argument Pulse gets when macOS starts it at login: no window then.
pub const AT_LOGIN: &str = "--at-login";

/// The launch agent of this Pulse. No `Debug`: paths under the user's home
/// folder (ENGINEERING §2).
#[derive(Clone)]
pub struct LoginItem {
    /// The agent's file.
    file: PathBuf,
    /// `Pulse.app`, as the file names it.
    app: String,
}

impl LoginItem {
    /// For the running executable `exe`. `None` unless it is in an app
    /// bundle, in a place it will still have tomorrow: macOS runs an app
    /// that was just downloaded from a random folder.
    #[must_use]
    pub fn new(home: &Path, exe: &Path) -> Option<Self> {
        let app = app_bundle(exe)?;
        let passing = app
            .components()
            .any(|part| part.as_os_str() == OsStr::new("AppTranslocation"));
        if passing || !home.is_absolute() {
            return None;
        }
        Some(Self {
            file: home
                .join("Library/LaunchAgents")
                .join(format!("{BUNDLE_ID}.plist")),
            app: app.to_str()?.to_owned(),
        })
    }

    /// Makes macOS start Pulse at login, or no longer. A file that is right
    /// already stays: macOS tells the user about every new one.
    pub fn set(&self, on: bool) -> io::Result<()> {
        if !on {
            return match std::fs::remove_file(&self.file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        let plist = plist(&self.app);
        if std::fs::read(&self.file).is_ok_and(|now| now == plist.as_bytes()) {
            return Ok(());
        }
        let folder = self.file.parent().ok_or(io::ErrorKind::NotFound)?;
        std::fs::create_dir_all(folder)?;
        // Whole or not at all, and never through a link at its place.
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(plist.as_bytes())?;
        file.persist(&self.file)?;
        Ok(())
    }
}

/// The agent: `open` starts `app` like Finder does, so there is never a
/// second Pulse next to one macOS brought back itself after a restart.
fn plist(app: &str) -> String {
    let app = app
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
	<key>Label</key><string>{BUNDLE_ID}</string>
	<key>AssociatedBundleIdentifiers</key><string>{BUNDLE_ID}</string>
	<key>ProgramArguments</key>
	<array>
		<string>/usr/bin/open</string>
		<string>-g</string>
		<string>{app}</string>
		<string>--args</string>
		<string>{AT_LOGIN}</string>
	</array>
	<key>LimitLoadToSessionType</key><string>Aqua</string>
	<key>RunAtLoad</key><true/>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "/Applications/Pulse.app/Contents/MacOS/pulse";

    fn agent(home: &Path) -> PathBuf {
        home.join("Library/LaunchAgents/dev.letsoft.pulse.plist")
    }

    #[test]
    fn on_writes_the_agent_and_off_removes_it() {
        let home = tempfile::tempdir().unwrap();
        let item = LoginItem::new(home.path(), Path::new(EXE)).unwrap();
        item.set(false).unwrap();
        item.set(true).unwrap();
        let written = std::fs::read_to_string(agent(home.path())).unwrap();
        assert!(written.contains("<string>/Applications/Pulse.app</string>"));
        assert!(written.contains("<string>--at-login</string>"));
        item.set(false).unwrap();
        assert!(!agent(home.path()).exists());
    }

    #[test]
    fn an_app_that_moved_is_written_again_and_the_same_one_is_not() {
        let home = tempfile::tempdir().unwrap();
        let set = |exe: &str| {
            let item = LoginItem::new(home.path(), Path::new(exe)).unwrap();
            item.set(true).unwrap();
            std::fs::metadata(agent(home.path())).unwrap()
        };
        let inode = |meta: std::fs::Metadata| std::os::unix::fs::MetadataExt::ino(&meta);
        let first = inode(set(EXE));
        assert_eq!(inode(set(EXE)), first);
        set("/Users/tester/R&D/Pulse.app/Contents/MacOS/pulse");
        let written = std::fs::read_to_string(agent(home.path())).unwrap();
        assert!(written.contains("<string>/Users/tester/R&amp;D/Pulse.app</string>"));
    }

    #[test]
    fn only_an_app_with_a_place_of_its_own_starts_at_login() {
        let home = Path::new("/Users/tester");
        let passing = "/private/var/folders/x/AppTranslocation/1/d/Pulse.app/Contents/MacOS/pulse";
        for exe in ["/work/pulse/target/debug/pulse", passing] {
            assert!(LoginItem::new(home, Path::new(exe)).is_none(), "{exe}");
        }
    }

    #[test]
    fn a_link_in_place_of_the_agent_is_not_followed() {
        let home = tempfile::tempdir().unwrap();
        let other = home.path().join("notes.txt");
        std::fs::write(&other, "mine").unwrap();
        let file = agent(home.path());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&other, &file).unwrap();
        let item = LoginItem::new(home.path(), Path::new(EXE)).unwrap();
        item.set(true).unwrap();
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "mine");
        assert!(!std::fs::symlink_metadata(&file).unwrap().is_symlink());
        item.set(false).unwrap();
        assert!(other.exists());
    }

    /// `plutil` ships with macOS.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_can_read_the_agent() {
        let home = tempfile::tempdir().unwrap();
        let exe = Path::new("/Applications/A <&> B.app/Contents/MacOS/pulse");
        let item = LoginItem::new(home.path(), exe).unwrap();
        item.set(true).unwrap();
        let read = std::process::Command::new("/usr/bin/plutil")
            .args(["-extract", "ProgramArguments.2", "raw", "-o", "-"])
            .arg(agent(home.path()))
            .output()
            .unwrap();
        assert_eq!(read.stdout, b"/Applications/A <&> B.app\n");
    }
}
