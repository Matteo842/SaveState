//! Writing backups: zip layout of 3.x, manifest schema 2, `.tmp` + verify +
//! rename, unreadable files, cancel. Everything inside a temporary root.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{LockedFile, TestRoot, names_in, now, request, zip_contents};
use ss_archive::{
    ArchiveError, MANIFEST_PATH, NoObserver, Observer, SourceKind, UnreadablePolicy,
    parse_manifest, write_backup,
};
use ss_model::{CompressionMode, FolderName};

fn folder(name: &str) -> FolderName {
    FolderName::from_profile_name(name)
}

fn entry_names(path: &std::path::Path) -> Vec<String> {
    zip_contents(path).into_keys().collect()
}

#[test]
fn a_folder_is_stored_under_its_own_name() {
    let root = TestRoot::new();
    let saves = root.saves().join("Lantern Keep");
    root.save("Lantern Keep/slot1.sav", "one");
    root.save("Lantern Keep/sub/deep/auto.sav", "auto");
    root.save("Lantern Keep/città ☃.sav", "unicode");
    fs::create_dir_all(saves.join("empty")).expect("empty dir");
    let folder = folder("Lantern Keep");
    let profile_dir = root.profile_dir(&folder);
    let sources = [saves.clone()];

    let written = write_backup(
        &request("Lantern Keep", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect("backup");

    assert_eq!(
        written.path,
        profile_dir.join("Backup_Lantern Keep_20261212_170550.zip")
    );
    assert_eq!(
        names_in(&profile_dir),
        ["Backup_Lantern Keep_20261212_170550.zip"]
    );
    let contents = zip_contents(&written.path);
    assert_eq!(
        contents.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "Lantern Keep/città ☃.sav",
            "Lantern Keep/slot1.sav",
            "Lantern Keep/sub/deep/auto.sav",
            MANIFEST_PATH,
        ]
    );
    assert_eq!(contents["Lantern Keep/slot1.sav"], b"one");
    assert_eq!(written.bytes, 3 + 4 + 7);
}

#[test]
fn a_file_is_stored_with_its_folder_name() {
    let root = TestRoot::new();
    let save = root.save("Moss Rally/save.dat", "data");
    let other = root.save("Moss Rally/options.ini", "opts");
    let folder = folder("Moss Rally");
    let profile_dir = root.profile_dir(&folder);
    let sources = [save, other];

    let written = write_backup(
        &request("Moss Rally", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect("backup");

    assert_eq!(
        entry_names(&written.path),
        [
            "Moss Rally/options.ini",
            "Moss Rally/save.dat",
            MANIFEST_PATH
        ]
    );
}

#[test]
fn the_manifest_has_the_3x_fields_and_the_file_list() {
    let root = TestRoot::new();
    let saves = root.saves().join("profile1");
    root.save("profile1/a.sav", "a");
    let config = root.save("StarCourier/settings.cfg", "cfg");
    let folder = folder("Star Courier");
    let profile_dir = root.profile_dir(&folder);
    let sources = [saves.clone(), config.clone()];

    let written = write_backup(
        &request("Star Courier", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect("backup");

    let text =
        String::from_utf8(zip_contents(&written.path)[MANIFEST_PATH].clone()).expect("UTF-8");
    let manifest = parse_manifest(&text).expect("manifest");
    assert_eq!(manifest, written.manifest);
    assert_eq!(manifest.schema, 2);
    assert_eq!(manifest.profile_name.as_deref(), Some("Star Courier"));
    assert_eq!(
        manifest.created_at.as_deref(),
        Some("2026-12-12T17:05:50+01:00")
    );
    assert_eq!(
        manifest.paths,
        [
            saves.to_string_lossy().into_owned(),
            config.to_string_lossy().into_owned()
        ]
    );
    assert_eq!(manifest.multiple_paths, Some(true));
    assert_eq!(manifest.handler.as_deref(), Some("generic"));
    assert_eq!(manifest.sources[0].kind, SourceKind::Folder);
    assert_eq!(manifest.sources[0].archive_path, "profile1");
    assert_eq!(manifest.sources[1].kind, SourceKind::File);
    assert_eq!(manifest.sources[1].archive_path, "StarCourier/settings.cfg");
    let files: Vec<(&str, u64)> = manifest
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.size))
        .collect();
    assert_eq!(
        files,
        [("profile1/a.sav", 1), ("StarCourier/settings.cfg", 3)]
    );
    // SHA-256 of "a".
    assert_eq!(
        manifest.files[0].sha256,
        "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
    );
    assert_eq!(manifest.files_skipped, Vec::<String>::new());
}

#[test]
fn compression_modes_follow_the_settings() {
    for (mode, method) in [
        (CompressionMode::Standard, zip::CompressionMethod::Deflated),
        (CompressionMode::Maximum, zip::CompressionMethod::Deflated),
        (CompressionMode::Fast, zip::CompressionMethod::Deflated),
        (CompressionMode::Stored, zip::CompressionMethod::Stored),
    ] {
        let root = TestRoot::new();
        let save = root.save("Game/save.dat", &"x".repeat(10_000));
        let folder = folder("Game");
        let profile_dir = root.profile_dir(&folder);
        let sources = [save];
        let time = now();
        let mut request = request("Game", &folder, &profile_dir, &sources, &time);
        request.compression = mode;

        let written = write_backup(&request, &mut NoObserver).expect("backup");

        let mut archive =
            zip::ZipArchive::new(fs::File::open(&written.path).expect("open")).expect("zip");
        assert_eq!(
            archive
                .by_name("Game/save.dat")
                .expect("entry")
                .compression(),
            method,
            "{mode:?}"
        );
    }
}

#[test]
fn differs_from_3x_an_unreadable_file_stops_the_backup_and_all_are_named() {
    // 3.x writes the error in the log, leaves the file out and reports a
    // successful backup (bug 7).
    let root = TestRoot::new();
    let saves = root.saves().join("Game");
    root.save("Game/a.sav", "a");
    let locked_one = root.save("Game/b.sav", "b");
    root.save("Game/c.sav", "c");
    let locked_two = root.save("Game/d.sav", "d");
    let _lock_one = LockedFile::new(&locked_one);
    let _lock_two = LockedFile::new(&locked_two);
    let folder = folder("Game");
    let profile_dir = root.profile_dir(&folder);
    let sources = [saves];

    let error = write_backup(
        &request("Game", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect_err("must fail");

    let ArchiveError::Unreadable(files) = error else {
        panic!("{error}");
    };
    let paths: Vec<PathBuf> = files.into_iter().map(|file| file.path).collect();
    assert_eq!(paths, [locked_one, locked_two]);
    assert_eq!(names_in(&profile_dir), Vec::<String>::new());
}

#[test]
fn the_user_can_choose_to_skip_unreadable_files() {
    let root = TestRoot::new();
    let saves = root.saves().join("Game");
    root.save("Game/a.sav", "a");
    let locked = root.save("Game/b.sav", "b");
    let _lock = LockedFile::new(&locked);
    let folder = folder("Game");
    let profile_dir = root.profile_dir(&folder);
    let sources = [saves];
    let time = now();
    let mut request = request("Game", &folder, &profile_dir, &sources, &time);
    request.unreadable = UnreadablePolicy::Skip;

    let written = write_backup(&request, &mut NoObserver).expect("backup");

    assert_eq!(entry_names(&written.path), ["Game/a.sav", MANIFEST_PATH]);
    let skipped: Vec<PathBuf> = written
        .manifest
        .files_skipped
        .iter()
        .map(PathBuf::from)
        .collect();
    assert_eq!(skipped, [locked]);
    assert_eq!(written.skipped.len(), 1);
}

#[test]
fn differs_from_3x_an_empty_backup_is_not_written() {
    // 3.x writes a zip with only the manifest. It counts in the rotation, so
    // a game that emptied its save folder pushes out the good backups.
    let root = TestRoot::new();
    let empty = root.saves().join("Empty");
    fs::create_dir_all(&empty).expect("dir");
    let folder = folder("Empty");
    let profile_dir = root.profile_dir(&folder);
    let sources = [empty];

    let error = write_backup(
        &request("Empty", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect_err("must fail");

    assert!(matches!(error, ArchiveError::NoFiles), "{error}");
    assert!(!profile_dir.exists());
}

#[test]
fn a_missing_source_path_stops_the_backup() {
    let root = TestRoot::new();
    let folder = folder("Game");
    let profile_dir = root.profile_dir(&folder);
    let missing = root.saves().join("nowhere");
    let sources = [missing.clone()];

    let error = write_backup(
        &request("Game", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect_err("must fail");

    assert!(matches!(error, ArchiveError::SourceMissing(path) if path == missing));
}

#[test]
fn two_sources_with_the_same_name_in_the_zip_are_refused() {
    let root = TestRoot::new();
    root.save("A/Saves/a.sav", "a");
    root.save("B/saves/b.sav", "b");
    let folder = folder("Game");
    let profile_dir = root.profile_dir(&folder);
    let sources = [root.saves().join("A/Saves"), root.saves().join("B/saves")];

    let error = write_backup(
        &request("Game", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect_err("must fail");

    assert!(
        matches!(error, ArchiveError::ConflictingPaths { .. }),
        "{error}"
    );
    assert!(!profile_dir.exists());
}

#[test]
fn a_second_backup_in_the_same_second_does_not_replace_the_first() {
    let root = TestRoot::new();
    let save = root.save("Game/save.dat", "first");
    let folder = folder("Game");
    let profile_dir = root.profile_dir(&folder);
    let sources = [save.clone()];
    let first = write_backup(
        &request("Game", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect("first");
    fs::write(&save, "second").expect("change");

    let error = write_backup(
        &request("Game", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect_err("same name");

    assert!(matches!(error, ArchiveError::AlreadyExists(_)), "{error}");
    assert_eq!(zip_contents(&first.path)["Game/save.dat"], b"first");
}

struct CancelAfterFirstFile {
    seen: u64,
}

impl Observer for CancelAfterFirstFile {
    fn is_cancelled(&self) -> bool {
        self.seen > 0
    }

    fn progress(&mut self, done: u64, _total: u64) {
        self.seen = done;
    }
}

#[test]
fn a_cancelled_backup_leaves_nothing() {
    let root = TestRoot::new();
    let saves = root.saves().join("Game");
    root.save("Game/a.sav", "a");
    root.save("Game/b.sav", "b");
    let folder = folder("Game");
    let profile_dir = root.profile_dir(&folder);
    let sources = [saves];

    let error = write_backup(
        &request("Game", &folder, &profile_dir, &sources, &now()),
        &mut CancelAfterFirstFile { seen: 0 },
    )
    .expect_err("cancelled");

    assert!(matches!(error, ArchiveError::Cancelled), "{error}");
    assert_eq!(names_in(&profile_dir), Vec::<String>::new());
}

#[cfg(windows)]
#[test]
fn paths_longer_than_260_characters_are_backed_up() {
    let root = TestRoot::new();
    let deep = "a folder in a deep tree/".repeat(12);
    let relative = format!("Game/{deep}save.dat");
    let save = root.save(&relative, "deep");
    assert!(save.to_string_lossy().len() > 260);
    let folder = folder("Game");
    let profile_dir = root.profile_dir(&folder);
    let sources = [root.saves().join("Game")];

    let written = write_backup(
        &request("Game", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect("backup");

    assert_eq!(zip_contents(&written.path)[&relative], b"deep");
}

#[cfg(unix)]
#[test]
fn links_to_folders_inside_a_save_folder_are_not_followed() {
    let root = TestRoot::new();
    root.save("Game/a.sav", "a");
    root.save("Elsewhere/huge.bin", "big");
    let link = root.saves().join("Game/linked");
    std::os::unix::fs::symlink(root.saves().join("Elsewhere"), &link).expect("symlink");
    let folder = folder("Game");
    let profile_dir = root.profile_dir(&folder);
    let sources = [root.saves().join("Game")];

    let written = write_backup(
        &request("Game", &folder, &profile_dir, &sources, &now()),
        &mut NoObserver,
    )
    .expect("backup");

    assert_eq!(entry_names(&written.path), ["Game/a.sav", MANIFEST_PATH]);
    assert_eq!(written.links_not_followed, [link]);
}
