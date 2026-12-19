#![allow(clippy::unwrap_used)]

use std::os::unix::fs::symlink;

use super::*;

fn names(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn the_master_key_stays_when_another_data_folder_is_used() {
    assert_eq!(wipe_scope(false), WipeScope::WithMasterKey);
    assert_eq!(wipe_scope(true), WipeScope::KeepMasterKey);
}

#[test]
fn only_pulse_log_files_are_deleted() {
    let listing = names(&[
        "pulse.2026-12-19.log",
        "pulse.2025-01-01.log",
        "pulse.log",
        "pulse.2026-12-19.log.bak",
        "pulse.2026-1-19.log",
        "pulse.2026-12-xx.log",
        "pulse.20261219ab.log",
        "Pulse.2026-12-19.log",
        "other.2026-12-19.log",
        "notes.txt",
        "pulse.2026-12-19",
    ]);
    assert_eq!(
        log_files_to_delete(listing),
        names(&["pulse.2026-12-19.log", "pulse.2025-01-01.log"])
    );
}

#[test]
fn deleting_logs_keeps_other_files_and_their_folder() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("Logs/Pulse");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("pulse.2026-12-18.log"), "a").unwrap();
    fs::write(dir.join("pulse.2026-12-19.log"), "b").unwrap();
    fs::write(dir.join("notes.txt"), "mine").unwrap();
    delete_logs(&dir).unwrap();
    assert!(!dir.join("pulse.2026-12-18.log").exists());
    assert!(!dir.join("pulse.2026-12-19.log").exists());
    assert!(dir.join("notes.txt").exists());
    fs::remove_file(dir.join("notes.txt")).unwrap();
    fs::write(dir.join("pulse.2026-12-20.log"), "c").unwrap();
    delete_logs(&dir).unwrap();
    assert!(!dir.exists(), "an empty log folder goes too");
    delete_logs(&dir).unwrap();
}

#[test]
fn webkit_folders_are_its_own_under_both_names() {
    let home = Path::new("/Users/tester");
    let dirs = webkit_dirs(home);
    let listed: Vec<_> = dirs
        .iter()
        .map(|dir| (dir.dir.clone(), dir.parent.clone()))
        .collect();
    let caches = home.join("Library/Caches");
    let webkit = home.join("Library/WebKit");
    assert_eq!(
        listed,
        [
            (
                caches.join("com.letsoft.pulse/WebKit"),
                Some(caches.join("com.letsoft.pulse"))
            ),
            (webkit.join("com.letsoft.pulse"), None),
            (caches.join("pulse/WebKit"), Some(caches.join("pulse"))),
            (webkit.join("pulse"), None),
        ]
    );
}

#[test]
fn webkit_data_is_deleted_without_following_links() {
    let home = tempfile::tempdir().unwrap();
    let library = home.path().join("Library");
    // Bundle identity: the cache folder holds only WebKit's data.
    let bundle_cache = library.join("Caches/com.letsoft.pulse/WebKit/NetworkCache");
    fs::create_dir_all(&bundle_cache).unwrap();
    fs::write(bundle_cache.join("blob"), "image").unwrap();
    let bundle_data = library.join("WebKit/com.letsoft.pulse/WebsiteData/Default");
    fs::create_dir_all(&bundle_data).unwrap();
    // `cargo run`: the cache folder holds something else too.
    let run_cache = library.join("Caches/pulse");
    fs::create_dir_all(run_cache.join("WebKit")).unwrap();
    fs::write(run_cache.join("WebKit/blob"), "image").unwrap();
    fs::write(run_cache.join("stranger"), "kept").unwrap();
    // A link where WebKit's folder should be points outside.
    let outside = home.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("precious"), "kept").unwrap();
    symlink(&outside, library.join("WebKit/pulse")).unwrap();
    // Other apps' folders.
    let other = library.join("WebKit/com.example.other/WebsiteData");
    fs::create_dir_all(&other).unwrap();

    delete_webkit_data(home.path()).unwrap();

    assert!(!library.join("Caches/com.letsoft.pulse").exists());
    assert!(!library.join("WebKit/com.letsoft.pulse").exists());
    assert!(!run_cache.join("WebKit").exists());
    assert!(run_cache.join("stranger").exists(), "not WebKit's");
    assert!(outside.join("precious").exists(), "a link is not followed");
    assert!(fs::symlink_metadata(library.join("WebKit/pulse")).is_ok());
    assert!(other.exists());
    assert!(library.join("WebKit").exists());
    delete_webkit_data(home.path()).unwrap();
}

#[test]
fn a_linked_cache_folder_is_not_entered() {
    let home = tempfile::tempdir().unwrap();
    let outside = home.path().join("outside");
    fs::create_dir_all(outside.join("WebKit")).unwrap();
    fs::write(outside.join("WebKit/precious"), "kept").unwrap();
    let caches = home.path().join("Library/Caches");
    fs::create_dir_all(&caches).unwrap();
    symlink(&outside, caches.join("pulse")).unwrap();
    delete_webkit_data(home.path()).unwrap();
    assert!(outside.join("WebKit/precious").exists());
}
