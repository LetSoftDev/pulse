//! What a wipe deletes besides the data folder (plan U34): the log files
//! and WebKit's own folders; and whether it deletes the master key.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use pulse_runtime::{WipeScope, is_log_file_name};

/// The master key is deleted only with the default data folder: when
/// `PULSE_DATA_DIR` is set (and not empty), another data folder of this
/// user may be encrypted with the same key.
#[must_use]
pub const fn wipe_scope(env_override_set: bool) -> WipeScope {
    if env_override_set {
        WipeScope::KeepMasterKey
    } else {
        WipeScope::WithMasterKey
    }
}

/// The names among `listing` that are Pulse's log files:
/// `pulse.YYYY-MM-DD.log`, as the daily log writer names them
/// ([`is_log_file_name`]). Anything else in the folder is not Pulse's to
/// delete.
#[must_use]
pub fn log_files_to_delete(listing: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    listing
        .into_iter()
        .filter(|name| name.to_str().is_some_and(is_log_file_name))
        .collect()
}

/// Deletes Pulse's log files in `dir` (a link is removed as a link),
/// then `dir` if nothing else is left in it. Continues past a file that
/// cannot be deleted and returns the first error.
pub fn delete_logs(dir: &Path) -> io::Result<()> {
    let listing = match fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let names: Vec<OsString> = listing
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name()))
        .collect();
    let mut first_error = None;
    for name in log_files_to_delete(names) {
        if let Err(error) = fs::remove_file(dir.join(name)) {
            first_error.get_or_insert(error);
        }
    }
    remove_if_empty(dir);
    first_error.map_or(Ok(()), Err)
}

/// The identifier `cargo xtask bundle` gives Pulse.app (its
/// `BUNDLE_ID`): WebKit keeps the bundle's data under it.
pub const BUNDLE_ID: &str = "dev.letsoft.pulse";

/// The app bundle the running executable `exe` is in
/// (`*.app/Contents/MacOS/`); `None` under `cargo run`.
#[must_use]
pub fn app_bundle(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app";
    is_bundle.then_some(app)
}

/// [`app_bundle`], if it will still be there tomorrow: macOS runs an app
/// that was just downloaded from a random folder.
#[must_use]
pub fn installed_app(exe: &Path) -> Option<&Path> {
    let app = app_bundle(exe)?;
    let passing = app
        .components()
        .any(|part| part.as_os_str() == OsStr::new("AppTranslocation"));
    (!passing).then_some(app)
}

/// The name WebKit keeps this run's data under, from the running
/// executable `exe`: [`BUNDLE_ID`] inside an app bundle, else the
/// executable's name (`pulse` for `cargo run`). `None` for a name that is no
/// plain folder name; then WebKit's folders are left.
#[must_use]
pub fn webkit_id(exe: &Path) -> Option<String> {
    if app_bundle(exe).is_some() {
        return Some(BUNDLE_ID.to_owned());
    }
    let stem = exe.file_stem()?.to_str()?;
    // A name, not a path: it is joined onto folders under the home.
    let plain = !stem.is_empty() && !stem.starts_with('.') && !stem.contains(['/', '\\']);
    plain.then(|| stem.to_owned())
}

/// One of WebKit's folders of Pulse: `dir` is deleted whole; `parent`,
/// when given, only if that leaves it empty. No `Debug`: paths under the
/// user's home folder (ENGINEERING §2).
#[derive(Clone, PartialEq, Eq)]
pub struct WebKitDir {
    /// WebKit's own folder.
    pub dir: PathBuf,
    /// The folder named after Pulse that holds it, if it is not a system
    /// folder.
    pub parent: Option<PathBuf>,
}

/// WebKit's folders of this run of Pulse under `home`, `id` being
/// [`webkit_id`]: `Library/Caches/<id>/WebKit` (its parent removed when
/// empty), `Library/WebKit/<id>` and `Library/HTTPStorages/<id>`.
#[must_use]
pub fn webkit_dirs(home: &Path, id: &str) -> Vec<WebKitDir> {
    let library = home.join("Library");
    let caches = library.join("Caches").join(id);
    vec![
        WebKitDir {
            dir: caches.join("WebKit"),
            parent: Some(caches),
        },
        WebKitDir {
            dir: library.join("WebKit").join(id),
            parent: None,
        },
        WebKitDir {
            dir: library.join("HTTPStorages").join(id),
            parent: None,
        },
    ]
}

/// WebKit's files of this run of Pulse under `home`: the cookies,
/// `Library/HTTPStorages/<id>.binarycookies` (where current macOS keeps
/// an app's cookies).
#[must_use]
pub fn webkit_files(home: &Path, id: &str) -> Vec<PathBuf> {
    vec![
        home.join("Library/HTTPStorages")
            .join(format!("{id}.binarycookies")),
    ]
}

/// Deletes [`webkit_dirs`] and [`webkit_files`]. Never follows a
/// symlink: a link (or a file) where a folder or its parent should be,
/// or a link (or a folder) where a file should be, is left alone.
/// Continues past a failure and returns the first error.
pub fn delete_webkit_data(home: &Path, id: &str) -> io::Result<()> {
    let mut first_error = None;
    for WebKitDir { dir, parent } in webkit_dirs(home, id) {
        // A linked parent would lead `dir` somewhere else.
        if parent.as_deref().is_some_and(|parent| !is_real_dir(parent)) {
            continue;
        }
        if is_real_dir(&dir)
            && let Err(error) = fs::remove_dir_all(&dir)
        {
            first_error.get_or_insert(error);
        }
        if let Some(parent) = parent {
            remove_if_empty(&parent);
        }
    }
    for file in webkit_files(home, id) {
        let is_file = fs::symlink_metadata(&file).is_ok_and(|meta| meta.file_type().is_file());
        if is_file && let Err(error) = fs::remove_file(&file) {
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

/// Whether `path` is a folder itself, not a link to one.
fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir())
}

/// Removes `dir` if it is an empty folder; anything else stays.
fn remove_if_empty(dir: &Path) {
    // `remove_dir` refuses a folder that is not empty, and a link.
    let _ = fs::remove_dir(dir);
}

#[cfg(test)]
#[path = "local_data_tests.rs"]
mod tests;
