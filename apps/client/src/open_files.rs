//! Files handed to another app (plan U33, U48): each is written into its
//! own random folder under a private root (0700, the file 0600), tagged
//! as downloaded, then opened. The root is emptied when Pulse starts and
//! when Pulse quits.

use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use pulse_ui::view::files::opens_safely;

use crate::files::safe_name;

/// Only the user may list or enter the folders.
const PRIVATE_DIR: u32 = 0o700;
/// Only the user may read the files.
const PRIVATE_FILE: u32 = 0o600;

/// What a meeting for the calendar app is called.
const MEETING: &str = "meeting.ics";

/// The private folder of opened files. No `Debug`: it holds a path under
/// the user's home folder (ENGINEERING §2).
pub struct OpenFiles {
    root: PathBuf,
}

impl OpenFiles {
    /// The folder at `root` (created on first use; its parent need not
    /// exist).
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Removes the root and everything in it; nothing to do when it is
    /// not there. A symlink at the root is removed as a link, never
    /// followed, and nothing outside the root is touched.
    pub fn clean(&self) -> io::Result<()> {
        match fs::symlink_metadata(&self.root) {
            Ok(meta) if meta.file_type().is_dir() => fs::remove_dir_all(&self.root),
            Ok(_) => fs::remove_file(&self.root),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Writes `bytes` as `name` (or `file` when the name is unsafe) into
    /// a fresh random folder under the root and returns its path.
    pub fn write(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        self.private_root()?;
        let dir = tempfile::Builder::new()
            .prefix("open-")
            .permissions(Permissions::from_mode(PRIVATE_DIR))
            .tempdir_in(&self.root)?;
        let path = dir.path().join(safe_name(name));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(PRIVATE_FILE)
            .open(&path)?;
        file.write_all(bytes)?;
        // Kept only once the file is complete: on any error above the
        // folder is removed with it.
        let _ = dir.keep();
        Ok(path)
    }

    /// Writes the file, tags it with `tag`, then hands it to `launch`.
    /// A name outside the allow-list is refused before anything is
    /// written; a file that could not be tagged is removed, never opened.
    pub fn open_with(
        &self,
        name: &str,
        bytes: &[u8],
        tag: impl FnOnce(&Path) -> io::Result<()>,
        launch: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        if !opens_safely(name) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "this kind of file is only downloaded",
            ));
        }
        self.hand_over(name, bytes, tag, launch)
    }

    /// The same for a meeting: a calendar file Pulse wrote itself, under a
    /// name of its own. A calendar file from mail is only downloaded: it can
    /// hold alarms that open other files (ADR 0035).
    pub fn open_meeting(
        &self,
        bytes: &[u8],
        tag: impl FnOnce(&Path) -> io::Result<()>,
        launch: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        self.hand_over(MEETING, bytes, tag, launch)
    }

    fn hand_over(
        &self,
        name: &str,
        bytes: &[u8],
        tag: impl FnOnce(&Path) -> io::Result<()>,
        launch: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let path = self.write(name, bytes)?;
        if let Err(error) = tag(&path) {
            if let Some(dir) = path.parent() {
                let _ = fs::remove_dir_all(dir);
            }
            return Err(error);
        }
        launch(&path)
    }

    /// Creates the root 0700, or tightens it; refuses a symlink or
    /// anything that is not a folder. A failed `chmod` is an error.
    fn private_root(&self) -> io::Result<()> {
        if let Some(parent) = self.root.parent() {
            fs::create_dir_all(parent)?;
        }
        match DirBuilder::new().mode(PRIVATE_DIR).create(&self.root) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        let meta = fs::symlink_metadata(&self.root)?;
        if !meta.file_type().is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the opened-files folder is not a plain folder",
            ));
        }
        if meta.permissions().mode() & 0o777 != PRIVATE_DIR {
            fs::set_permissions(&self.root, Permissions::from_mode(PRIVATE_DIR))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "open_files_tests.rs"]
mod tests;
