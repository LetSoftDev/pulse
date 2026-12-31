#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::os::unix::fs::symlink;

use super::*;

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

/// A tagger or launcher that only records the paths it was given.
#[derive(Default)]
struct Recorder(RefCell<Vec<PathBuf>>);

impl Recorder {
    fn record(&self, path: &Path) -> io::Result<()> {
        self.0.borrow_mut().push(path.to_owned());
        Ok(())
    }

    fn paths(&self) -> Vec<PathBuf> {
        self.0.borrow().clone()
    }
}

fn files_in(parent: &tempfile::TempDir) -> (OpenFiles, PathBuf) {
    let root = parent.path().join("Caches/pulse-open-files");
    (OpenFiles::new(root.clone()), root)
}

#[test]
fn a_file_is_written_privately_tagged_and_handed_to_the_launcher() {
    let parent = tempfile::tempdir().unwrap();
    let (files, root) = files_in(&parent);
    let (tagged, launched) = (Recorder::default(), Recorder::default());
    files
        .open_with(
            "Contract.pdf",
            b"%PDF-1.7",
            |path| tagged.record(path),
            |path| launched.record(path),
        )
        .unwrap();
    let paths = launched.paths();
    assert_eq!(paths.len(), 1);
    assert_eq!(tagged.paths(), paths);
    let path = &paths[0];
    assert_eq!(path.file_name().unwrap(), "Contract.pdf");
    assert_eq!(path.parent().unwrap().parent().unwrap(), root);
    assert_eq!(mode(&root), 0o700);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
    assert_eq!(mode(path), 0o600);
    assert_eq!(fs::read(path).unwrap(), b"%PDF-1.7");
}

#[test]
fn two_files_with_one_name_do_not_clash() {
    let parent = tempfile::tempdir().unwrap();
    let (files, _) = files_in(&parent);
    let first = files.write("plan.pdf", b"1").unwrap();
    let second = files.write("plan.pdf", b"2").unwrap();
    assert_ne!(first, second);
    assert_eq!(fs::read(first).unwrap(), b"1");
    assert_eq!(fs::read(second).unwrap(), b"2");
}

#[test]
fn hostile_names_stay_inside_the_root() {
    let parent = tempfile::tempdir().unwrap();
    let (files, root) = files_in(&parent);
    for name in ["../x", "/etc/passwd", ".hidden", "a/../../b.pdf"] {
        let path = files.write(name, b"x").unwrap();
        assert_eq!(path.file_name().unwrap(), "file", "{name}");
        assert_eq!(path.parent().unwrap().parent().unwrap(), root, "{name}");
    }
}

#[test]
fn only_allowed_names_are_written_or_launched() {
    let parent = tempfile::tempdir().unwrap();
    let (files, root) = files_in(&parent);
    let launched = Recorder::default();
    for name in [
        "run.command",
        "Tool.app.zip",
        "page.html",
        "x.pdf.command",
        "README",
    ] {
        let refused = files.open_with(name, b"x", |_| Ok(()), |path| launched.record(path));
        assert_eq!(
            refused.map_err(|error| error.kind()),
            Err(io::ErrorKind::PermissionDenied),
            "{name}"
        );
    }
    assert!(launched.paths().is_empty());
    assert!(!root.exists());
}

#[test]
fn a_file_that_cannot_be_tagged_is_removed_not_opened() {
    let parent = tempfile::tempdir().unwrap();
    let (files, root) = files_in(&parent);
    let launched = Recorder::default();
    let failed = files.open_with(
        "Contract.pdf",
        b"x",
        |_| Err(io::Error::other("no xattr")),
        |path| launched.record(path),
    );
    assert!(failed.is_err());
    assert!(launched.paths().is_empty());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn a_loose_root_is_tightened() {
    let parent = tempfile::tempdir().unwrap();
    let (files, root) = files_in(&parent);
    fs::create_dir_all(&root).unwrap();
    fs::set_permissions(&root, Permissions::from_mode(0o755)).unwrap();
    files.write("a.pdf", b"x").unwrap();
    assert_eq!(mode(&root), 0o700);
}

#[test]
fn clean_removes_everything() {
    let parent = tempfile::tempdir().unwrap();
    let (files, root) = files_in(&parent);
    files.write("a.pdf", b"1").unwrap();
    files.write("b.pdf", b"2").unwrap();
    files.clean().unwrap();
    assert!(!root.exists());
    assert!(root.parent().unwrap().exists(), "the parent stays");
    files.clean().unwrap();
}

#[test]
fn a_symlinked_root_is_refused_not_followed() {
    let parent = tempfile::tempdir().unwrap();
    let (files, root) = files_in(&parent);
    let elsewhere = parent.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(elsewhere.join("keep.txt"), b"mine").unwrap();
    fs::set_permissions(&elsewhere, Permissions::from_mode(0o755)).unwrap();
    fs::create_dir_all(root.parent().unwrap()).unwrap();
    symlink(&elsewhere, &root).unwrap();

    assert!(files.write("a.pdf", b"x").is_err());
    assert_eq!(mode(&elsewhere), 0o755, "not tightened through the link");
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 1);

    files.clean().unwrap();
    assert!(fs::symlink_metadata(&root).is_err(), "the link is gone");
    assert_eq!(fs::read(elsewhere.join("keep.txt")).unwrap(), b"mine");
}

#[test]
fn a_file_at_the_root_is_refused() {
    let parent = tempfile::tempdir().unwrap();
    let (files, root) = files_in(&parent);
    fs::create_dir_all(root.parent().unwrap()).unwrap();
    fs::write(&root, b"not a folder").unwrap();
    assert!(files.write("a.pdf", b"x").is_err());
}

#[test]
fn a_meeting_is_opened_but_not_a_calendar_file_from_mail() {
    let parent = tempfile::tempdir().unwrap();
    let (files, _) = files_in(&parent);
    let (tagged, launched) = (Recorder::default(), Recorder::default());
    let tag = |path: &Path| tagged.record(path);
    let launch = |path: &Path| launched.record(path);

    let refused = files.open_with("invite.ics", b"theirs", tag, launch);
    assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    files.open_meeting(b"ours", tag, launch).unwrap();

    let paths = launched.paths();
    assert_eq!(paths.len(), 1);
    assert_eq!(tagged.paths(), paths);
    assert_eq!(paths[0].file_name().unwrap(), "meeting.ics");
    assert_eq!(mode(&paths[0]), 0o600);
    assert_eq!(fs::read(&paths[0]).unwrap(), b"ours");
}
