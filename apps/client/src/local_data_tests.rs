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
fn the_webkit_id_is_the_bundle_id_only_inside_the_app() {
    let id = |exe: &str| webkit_id(Path::new(exe));
    let bundled = id("/Applications/Pulse.app/Contents/MacOS/pulse");
    assert_eq!(bundled.as_deref(), Some(BUNDLE_ID));
    assert_eq!(id("/work/target/debug/pulse").as_deref(), Some("pulse"));
    assert_eq!(
        id("/work/Pulse.app/Contents/Resources/pulse").as_deref(),
        Some("pulse"),
        "not where a bundle keeps its executable"
    );
    assert_eq!(id("/work/Contents/MacOS/pulse").as_deref(), Some("pulse"));
    assert_eq!(id("/"), None);
    assert_eq!(id("/work/.hidden"), None, "no name of a hidden folder");
}

#[test]
fn webkit_folders_are_those_of_this_run_only() {
    let home = Path::new("/Users/tester");
    let listed = |id: &str| -> Vec<_> {
        webkit_dirs(home, id)
            .into_iter()
            .map(|dir| (dir.dir, dir.parent))
            .collect()
    };
    let library = home.join("Library");
    assert_eq!(
        listed("com.letsoft.pulse"),
        [
            (
                library.join("Caches/com.letsoft.pulse/WebKit"),
                Some(library.join("Caches/com.letsoft.pulse"))
            ),
            (library.join("WebKit/com.letsoft.pulse"), None),
            (library.join("HTTPStorages/com.letsoft.pulse"), None),
        ]
    );
    assert_eq!(listed("pulse")[1], (library.join("WebKit/pulse"), None));
    assert_eq!(
        webkit_files(home, "pulse"),
        [library.join("HTTPStorages/pulse.binarycookies")]
    );
}

#[test]
fn webkit_data_is_deleted_without_following_links() {
    let home = tempfile::tempdir().unwrap();
    let library = home.path().join("Library");
    let cache = library.join("Caches/com.letsoft.pulse/WebKit/NetworkCache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("blob"), "image").unwrap();
    let data = library.join("WebKit/com.letsoft.pulse/WebsiteData/Default");
    fs::create_dir_all(&data).unwrap();
    let storages = library.join("HTTPStorages");
    fs::create_dir_all(storages.join("com.letsoft.pulse")).unwrap();
    fs::write(storages.join("com.letsoft.pulse/httpstorages.sqlite"), "db").unwrap();
    fs::write(storages.join("com.letsoft.pulse.binarycookies"), "c").unwrap();
    // `cargo run`'s folders belong to another way of running Pulse.
    let run_cache = library.join("Caches/pulse/WebKit");
    fs::create_dir_all(&run_cache).unwrap();
    // A link where WebKit's folder should be points outside.
    let outside = home.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("precious"), "kept").unwrap();
    fs::write(outside.join("cookies"), "kept").unwrap();
    // Other apps' folders.
    let other = library.join("WebKit/com.example.other/WebsiteData");
    fs::create_dir_all(&other).unwrap();

    delete_webkit_data(home.path(), "com.letsoft.pulse").unwrap();

    assert!(!library.join("Caches/com.letsoft.pulse").exists());
    assert!(!library.join("WebKit/com.letsoft.pulse").exists());
    assert!(!storages.join("com.letsoft.pulse").exists());
    assert!(!storages.join("com.letsoft.pulse.binarycookies").exists());
    assert!(run_cache.exists(), "not this run's");
    assert!(other.exists());
    assert!(library.join("WebKit").exists());
    assert!(storages.exists(), "a system folder stays");

    symlink(&outside, library.join("WebKit/pulse")).unwrap();
    symlink(&outside, storages.join("pulse")).unwrap();
    symlink(
        outside.join("cookies"),
        storages.join("pulse.binarycookies"),
    )
    .unwrap();
    fs::write(run_cache.join("blob"), "image").unwrap();
    fs::write(library.join("Caches/pulse/stranger"), "kept").unwrap();

    delete_webkit_data(home.path(), "pulse").unwrap();

    assert!(!run_cache.exists());
    assert!(
        library.join("Caches/pulse/stranger").exists(),
        "not WebKit's"
    );
    assert!(outside.join("precious").exists(), "a link is not followed");
    assert!(outside.join("cookies").exists());
    assert!(fs::symlink_metadata(library.join("WebKit/pulse")).is_ok());
    assert!(fs::symlink_metadata(storages.join("pulse")).is_ok());
    assert!(fs::symlink_metadata(storages.join("pulse.binarycookies")).is_ok());
    delete_webkit_data(home.path(), "pulse").unwrap();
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
    delete_webkit_data(home.path(), "pulse").unwrap();
    assert!(outside.join("WebKit/precious").exists());
}
