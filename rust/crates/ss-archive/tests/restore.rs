//! Restoring backups: what goes where, the checks made before anything is
//! touched, extraction next to the saves and the swap with undo. Everything
//! inside a temporary root.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

// Only the Windows-only test holds a file open; on Linux the import would be unused.
#[cfg(windows)]
use common::LockedFile;
use common::{TestRoot, make_zip, names_in, now, request, tree};
use ss_archive::{
    Mapping, NoObserver, Observer, RestoreError, TargetContents, plan_restore, restore,
    write_backup,
};
use ss_model::{CompressionMode, FolderName};

/// Backs up `sources` with this crate and returns the zip.
fn backup(root: &TestRoot, profile: &str, sources: &[PathBuf]) -> PathBuf {
    backup_with(root, profile, sources, CompressionMode::Standard)
}

fn backup_with(
    root: &TestRoot,
    profile: &str,
    sources: &[PathBuf],
    compression: CompressionMode,
) -> PathBuf {
    let folder = FolderName::from_profile_name(profile);
    let profile_dir = root.profile_dir(&folder);
    let time = now();
    let mut request = request(profile, &folder, &profile_dir, sources, &time);
    request.compression = compression;
    write_backup(&request, &mut NoObserver)
        .expect("backup")
        .path
}

fn restore_to(
    archive: &Path,
    destinations: &[PathBuf],
) -> Result<ss_archive::RestoreReport, RestoreError> {
    let plan = plan_restore(archive, destinations)?;
    restore(plan, &mut NoObserver)
}

/// No `.savestate-pending-` or `.savestate-previous-` left anywhere.
fn assert_no_temporary_folders(dir: &Path) {
    for name in tree(dir).keys() {
        assert!(!name.contains(".savestate-"), "left behind: {name}");
    }
}

fn lantern_keep(root: &TestRoot) -> PathBuf {
    root.save("Lantern Keep/slot1.sav", "slot one");
    root.save("Lantern Keep/sub/deep/auto.sav", "autosave");
    root.save("Lantern Keep/città ☃.sav", "unicode");
    root.saves().join("Lantern Keep")
}

#[test]
fn a_folder_comes_back_as_it_was() {
    let root = TestRoot::new();
    let game = lantern_keep(&root);
    let archive = backup(&root, "Lantern Keep", std::slice::from_ref(&game));
    let before = tree(&root.saves());

    root.save("Lantern Keep/slot1.sav", "changed after the backup");
    root.save("Lantern Keep/stray.tmp", "not in the backup");
    fs::remove_file(game.join("sub/deep/auto.sav")).expect("remove");

    let plan = plan_restore(&archive, std::slice::from_ref(&game)).expect("plan");
    assert_eq!(plan.mapping, Mapping::SamePaths);
    assert_eq!(plan.files(), 3);
    let report = restore(plan, &mut NoObserver).expect("restore");

    assert_eq!(tree(&root.saves()), before);
    assert_eq!(report.restored, [game]);
    assert_eq!(report.files, 3);
    assert_eq!(report.leftovers, Vec::<PathBuf>::new());
}

#[test]
fn a_file_comes_back_and_the_files_next_to_it_are_not_touched() {
    let root = TestRoot::new();
    let save = root.save("Moss Garden/profile.dat", "garden profile");
    root.save("Moss Garden/other.log", "first log");
    let archive = backup(&root, "Moss Garden", std::slice::from_ref(&save));

    root.save("Moss Garden/profile.dat", "changed");
    root.save("Moss Garden/other.log", "second log");
    restore_to(&archive, std::slice::from_ref(&save)).expect("restore");

    assert_eq!(fs::read_to_string(&save).expect("read"), "garden profile");
    assert_eq!(
        fs::read_to_string(root.saves().join("Moss Garden/other.log")).expect("read"),
        "second log"
    );
    assert_no_temporary_folders(&root.saves());
}

#[test]
fn differs_from_3x_a_folder_and_a_file_are_restored_together() {
    // 3.x finds folders by name and files by file name, never both: it
    // cannot restore this profile, not even from its own backups.
    let root = TestRoot::new();
    root.save("Ember Road/saves/slot1.sav", "ember");
    let settings = root.save("Ember Road/settings.ini", "difficulty=hard");
    let sources = [root.saves().join("Ember Road/saves"), settings.clone()];
    let archive = backup(&root, "Ember Road", &sources);
    let before = tree(&root.saves());

    root.save("Ember Road/saves/slot1.sav", "changed");
    root.save("Ember Road/settings.ini", "difficulty=easy");
    restore_to(&archive, &sources).expect("restore");

    assert_eq!(tree(&root.saves()), before);
}

#[test]
fn a_missing_destination_is_created() {
    let root = TestRoot::new();
    let game = lantern_keep(&root);
    let archive = backup(&root, "Lantern Keep", std::slice::from_ref(&game));
    let before = tree(&root.saves());
    fs::remove_dir_all(root.saves()).expect("remove saves");

    restore_to(&archive, std::slice::from_ref(&game)).expect("restore");

    assert_eq!(tree(&root.saves()), before);
}

#[test]
fn on_another_computer_the_same_names_are_used() {
    let root = TestRoot::new();
    let game = lantern_keep(&root);
    let archive = backup(&root, "Lantern Keep", std::slice::from_ref(&game));
    let elsewhere = root.path().join("other pc/Documents/Lantern Keep");

    let plan = plan_restore(&archive, std::slice::from_ref(&elsewhere)).expect("plan");
    assert_eq!(plan.mapping, Mapping::SameNames);
    restore(plan, &mut NoObserver).expect("restore");

    assert_eq!(tree(&elsewhere), tree(&game));
}

#[test]
fn on_another_computer_with_other_names_the_order_is_used() {
    let root = TestRoot::new();
    root.save("Star Courier/Saves/slot1.sav", "slot");
    root.save("Star Courier/Config/options.ini", "width=1920");
    let sources = [
        root.saves().join("Star Courier/Saves"),
        root.saves().join("Star Courier/Config"),
    ];
    let archive = backup(&root, "Star Courier", &sources);
    let destinations = [
        root.path().join("linux/SaveData"),
        root.path().join("linux/Settings"),
    ];

    let plan = plan_restore(&archive, &destinations).expect("plan");
    assert_eq!(plan.mapping, Mapping::SameOrder);
    restore(plan, &mut NoObserver).expect("restore");

    assert_eq!(tree(&destinations[0]), tree(&sources[0]));
    assert_eq!(tree(&destinations[1]), tree(&sources[1]));
}

#[test]
fn a_backup_that_fits_no_destination_is_refused() {
    let root = TestRoot::new();
    root.save("Star Courier/Saves/slot1.sav", "slot");
    root.save("Star Courier/Config/options.ini", "width=1920");
    let sources = [
        root.saves().join("Star Courier/Saves"),
        root.saves().join("Star Courier/Config"),
    ];
    let archive = backup(&root, "Star Courier", &sources);

    let error = plan_restore(&archive, &[root.path().join("linux/SaveData")]).expect_err("refused");

    assert!(
        matches!(
            error,
            RestoreError::NoMapping {
                sources: 2,
                destinations: 1
            }
        ),
        "{error}"
    );
}

#[test]
fn differs_from_3x_an_empty_folder_in_the_backup_leaves_its_destination_alone() {
    // 3.x refuses the whole restore: "does not contain files for every destination".
    let root = TestRoot::new();
    root.save("Tide Archive/Saves/save.dat", "tide");
    let empty = root.saves().join("Tide Archive/Screenshots");
    fs::create_dir_all(&empty).expect("create");
    let sources = [root.saves().join("Tide Archive/Saves"), empty.clone()];
    let archive = backup(&root, "Tide Archive", &sources);

    root.save(
        "Tide Archive/Screenshots/shot1.png",
        "taken after the backup",
    );
    let plan = plan_restore(&archive, &sources).expect("plan");
    assert_eq!(plan.targets[1].contents, TargetContents::Nothing);
    let report = restore(plan, &mut NoObserver).expect("restore");

    assert_eq!(report.untouched, std::slice::from_ref(&empty));
    assert!(empty.join("shot1.png").exists());
}

/// A 3.x backup of `D:\Saves` and `D:\Game\save.dat`: 3.x cut the first
/// letter of the names (`aves/`, `ame/`).
#[test]
fn differs_from_3x_zips_with_a_cut_first_letter_are_restored() {
    let root = TestRoot::new();
    let manifest = br#"{
  "schema": 1,
  "app_version": "3.4",
  "created_at": "2026-12-12T17:05:50.123456",
  "profile_name": "Root Game",
  "paths": ["D:\\Saves", "D:\\Game\\save.dat"],
  "multiple_paths": true,
  "platform": "Windows"
}"#;
    let archive = root
        .path()
        .join("backups/Root Game/Backup_Root Game_20261212_170550.zip");
    make_zip(
        &archive,
        &[
            ("savestate/manifest.json", manifest),
            ("aves/slot1.sav", b"slot one"),
            ("aves/sub/slot2.sav", b"slot two"),
            ("ame/save.dat", b"game save"),
        ],
    );
    let destinations = [
        root.saves().join("Saves"),
        root.saves().join("Game/save.dat"),
    ];

    // The names in the zip are cut, but the paths in the manifest are not.
    let plan = plan_restore(&archive, &destinations).expect("plan");
    assert_eq!(plan.mapping, Mapping::SameNames);
    restore(plan, &mut NoObserver).expect("restore");

    assert_eq!(
        tree(&root.saves()),
        [
            ("Game/save.dat", "game save"),
            ("Saves/slot1.sav", "slot one"),
            ("Saves/sub/slot2.sav", "slot two"),
        ]
        .map(|(name, text)| (name.to_owned(), text.to_owned()))
        .into()
    );
}

#[test]
fn a_3x_zip_without_manifest_is_matched_by_name() {
    let root = TestRoot::new();
    let archive = root.path().join("backups/old.zip");
    make_zip(
        &archive,
        &[
            ("Lantern Keep/", b""),
            ("Lantern Keep/slot1.sav", b"slot one"),
            ("Moss Garden/profile.dat", b"garden"),
        ],
    );
    let destinations = [
        root.saves().join("Lantern Keep"),
        root.saves().join("Moss Garden/profile.dat"),
    ];

    let plan = plan_restore(&archive, &destinations).expect("plan");
    assert_eq!(plan.mapping, Mapping::SameNames);
    restore(plan, &mut NoObserver).expect("restore");

    assert_eq!(
        fs::read_to_string(&destinations[1]).expect("read"),
        "garden"
    );
    assert_eq!(
        fs::read_to_string(destinations[0].join("slot1.sav")).expect("read"),
        "slot one"
    );
}

#[test]
fn differs_from_3x_a_path_that_joined_the_profile_later_is_left_alone() {
    // 3.x refuses: "does not contain files for every destination". A
    // profile can get a second memory card after its first backups, and
    // those must still be restored.
    let root = TestRoot::new();
    let first = root.save("cards/Tekken 3 (USA)_1.mcd", "card one");
    let old = backup(&root, "Tekken 3", std::slice::from_ref(&first));
    let without_manifest = root.path().join("backups/old.zip");
    make_zip(&without_manifest, &[("Tekken 3 (USA)_1.mcd", b"card one")]);
    let second = root.save("cards/Tekken 3 (USA)_2.mcd", "card two");

    for archive in [&old, &without_manifest] {
        for destinations in [
            [first.clone(), second.clone()],
            [second.clone(), first.clone()],
        ] {
            fs::write(&first, "lost").expect("write");
            let plan = plan_restore(archive, &destinations).expect("plan");
            assert_eq!(plan.files(), 1);
            let report = restore(plan, &mut NoObserver).expect("restore");
            assert_eq!(report.untouched, std::slice::from_ref(&second));
            assert_eq!(fs::read_to_string(&first).expect("read"), "card one");
            assert_eq!(fs::read_to_string(&second).expect("read"), "card two");
        }
    }
}

#[test]
fn a_part_that_fits_no_path_or_two_is_never_guessed() {
    let root = TestRoot::new();
    let only = root.save("a/SaveData/slot.sav", "one");
    let folder = only.parent().expect("parent").to_path_buf();
    let archive = backup(&root, "Star Courier", std::slice::from_ref(&folder));
    let elsewhere = |name: &str| root.path().join(name);
    // Other names: by position it would go to the first one.
    for destinations in [
        vec![elsewhere("x/One"), elsewhere("x/Two")],
        vec![elsewhere("x/SaveData"), elsewhere("y/SaveData")],
    ] {
        let error = plan_restore(&archive, &destinations).expect_err("refused");
        assert!(matches!(error, RestoreError::NoMapping { .. }), "{error}");
    }
}

#[test]
fn unsafe_names_are_refused_before_anything_changes() {
    let mut names = vec![
        "../evil.txt",
        "Game/../../evil.txt",
        "/evil.txt",
        "C:/evil.txt",
        "Game\\..\\evil.txt",
        "Game/./evil.txt",
    ];
    if cfg!(windows) {
        names.extend(["Game/save.dat:hidden", "Game/CON", "Game/evil."]);
    }
    for name in names {
        let root = TestRoot::new();
        root.save("Game/save.dat", "current");
        let archive = root.path().join("bad.zip");
        make_zip(&archive, &[("Game/save.dat", b"old"), (name, b"evil")]);
        let before = tree(root.path());

        let error = restore_to(&archive, &[root.saves().join("Game")]).expect_err(name);

        assert!(
            matches!(error, RestoreError::UnsafeEntry(_)),
            "{name}: {error}"
        );
        assert_eq!(tree(root.path()), before, "{name}");
    }
}

#[test]
fn a_name_twice_in_the_backup_is_refused() {
    let root = TestRoot::new();
    let archive = root.path().join("twice.zip");
    make_zip(&archive, &[("Game/a.sav", b"one"), ("Game/b.sav", b"two")]);
    // Same length, so the zip stays valid: both entries are now `Game/a.sav`.
    let patched = replace_bytes(
        &fs::read(&archive).expect("read"),
        b"Game/b.sav",
        b"Game/a.sav",
    );
    fs::write(&archive, patched).expect("write");

    let error = restore_to(&archive, &[root.saves().join("Game")]).expect_err("refused");

    assert!(
        matches!(
            error,
            RestoreError::DuplicateNames | RestoreError::DuplicateEntry(_)
        ),
        "{error}"
    );
}

fn replace_bytes(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let mut at = 0;
    while let Some(found) = out[at..].windows(from.len()).position(|w| w == from) {
        out[at + found..at + found + from.len()].copy_from_slice(to);
        at += found + from.len();
    }
    out
}

#[cfg(windows)]
#[test]
fn names_that_differ_only_in_case_are_refused_on_windows() {
    let root = TestRoot::new();
    let archive = root.path().join("case.zip");
    make_zip(
        &archive,
        &[("Game/Save.dat", b"one"), ("Game/save.dat", b"two")],
    );

    let error = restore_to(&archive, &[root.saves().join("Game")]).expect_err("refused");

    assert!(matches!(error, RestoreError::DuplicateEntry(_)), "{error}");
}

/// Tells whether an error is the expected one.
type IsExpected = fn(&RestoreError) -> bool;

#[test]
fn wrong_destinations_are_refused() {
    let root = TestRoot::new();
    let game = lantern_keep(&root);
    let archive = backup(&root, "Lantern Keep", std::slice::from_ref(&game));
    let disk_root = if cfg!(windows) {
        PathBuf::from(r"C:\")
    } else {
        PathBuf::from("/")
    };

    let cases: Vec<(Vec<PathBuf>, IsExpected)> = vec![
        (vec![], |e| matches!(e, RestoreError::NoDestinations)),
        (vec![PathBuf::from("Lantern Keep")], |e| {
            matches!(e, RestoreError::NotAbsolute(_))
        }),
        (vec![disk_root], |e| {
            matches!(e, RestoreError::DestinationIsRoot(_))
        }),
        (vec![game.clone(), game.clone()], |e| {
            matches!(e, RestoreError::DuplicateDestination(_))
        }),
        (vec![game.clone(), game.join("sub")], |e| {
            matches!(e, RestoreError::OverlappingDestinations { .. })
        }),
        (vec![root.path().to_path_buf()], |e| {
            matches!(e, RestoreError::ArchiveInsideDestination { .. })
        }),
    ];
    let before = tree(root.path());
    for (destinations, expected) in cases {
        let error = restore_to(&archive, &destinations).expect_err("refused");
        assert!(expected(&error), "{destinations:?}: {error}");
    }
    assert_eq!(tree(root.path()), before);
}

#[test]
fn a_folder_never_replaces_a_file_nor_a_file_a_folder() {
    let root = TestRoot::new();
    let game = lantern_keep(&root);
    let folder_backup = backup(&root, "Lantern Keep", std::slice::from_ref(&game));
    let save = root.save("Moss Garden/profile.dat", "garden");
    let file_backup = backup(&root, "Moss Garden", std::slice::from_ref(&save));

    let file_in_the_way = root.save("Other/Lantern Keep", "a file");
    let error = restore_to(&folder_backup, &[file_in_the_way]).expect_err("refused");
    assert!(matches!(error, RestoreError::FolderOverFile(_)), "{error}");

    let folder_in_the_way = root.saves().join("Other/profile.dat");
    fs::create_dir_all(&folder_in_the_way).expect("create");
    let error = restore_to(&file_backup, &[folder_in_the_way]).expect_err("refused");
    assert!(matches!(error, RestoreError::FileOverFolder(_)), "{error}");
}

#[test]
fn a_damaged_backup_changes_nothing() {
    let root = TestRoot::new();
    root.save("Star Courier/Config/options.ini", "width=1920");
    root.save("Star Courier/Saves/slot1.sav", "precious slot data");
    let sources = [
        root.saves().join("Star Courier/Config"),
        root.saves().join("Star Courier/Saves"),
    ];
    let archive = backup_with(&root, "Star Courier", &sources, CompressionMode::Stored);
    let damaged = replace_bytes(&fs::read(&archive).expect("read"), b"precious", b"Precious");
    fs::write(&archive, damaged).expect("write");
    root.save("Star Courier/Config/options.ini", "width=800");
    let before = tree(&root.saves());

    let error = restore_to(&archive, &sources).expect_err("damaged");

    assert!(matches!(error, RestoreError::Damaged { .. }), "{error}");
    assert_eq!(tree(&root.saves()), before);
}

#[test]
fn differs_from_3x_a_file_that_differs_from_the_manifest_is_refused() {
    // 3.x does not read the file list (it has none); 4.0 checks every file.
    let root = TestRoot::new();
    root.save("Game/save.dat", "current");
    let before = tree(&root.saves());
    let manifest = format!(
        r#"{{"schema": 2, "profile_name": "Game", "paths": ["{path}"],
            "sources": [{{"path": "{path}", "kind": "folder", "archive_path": "Game"}}],
            "files": [{{"path": "Game/save.dat", "size": 3, "sha256": "{zeros}"}}]}}"#,
        path = root
            .saves()
            .join("Game")
            .display()
            .to_string()
            .replace('\\', "\\\\"),
        zeros = "0".repeat(64)
    );
    let archive = root.path().join("backups/wrong.zip");
    make_zip(
        &archive,
        &[
            ("savestate/manifest.json", manifest.as_bytes()),
            ("Game/save.dat", b"old"),
        ],
    );

    let error = restore_to(&archive, &[root.saves().join("Game")]).expect_err("refused");

    assert!(matches!(error, RestoreError::Damaged { .. }), "{error}");
    assert_eq!(tree(&root.saves()), before);
}

#[test]
fn a_cancelled_restore_changes_nothing() {
    struct CancelAtOnce;
    impl Observer for CancelAtOnce {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    let root = TestRoot::new();
    let game = lantern_keep(&root);
    let archive = backup(&root, "Lantern Keep", std::slice::from_ref(&game));
    root.save("Lantern Keep/slot1.sav", "changed");
    let before = tree(&root.saves());

    let plan = plan_restore(&archive, std::slice::from_ref(&game)).expect("plan");
    let error = restore(plan, &mut CancelAtOnce).expect_err("cancelled");

    assert!(matches!(error, RestoreError::Cancelled), "{error}");
    assert_eq!(tree(&root.saves()), before);
}

/// A game that keeps its save open blocks the swap of the second folder:
/// the first one, already swapped, goes back too.
#[cfg(windows)]
#[test]
fn if_the_game_holds_a_file_everything_goes_back() {
    let root = TestRoot::new();
    root.save("Star Courier/Config/options.ini", "width=1920");
    let held = root.save("Star Courier/Saves/slot1.sav", "slot");
    let sources = [
        root.saves().join("Star Courier/Config"),
        root.saves().join("Star Courier/Saves"),
    ];
    let archive = backup(&root, "Star Courier", &sources);
    root.save("Star Courier/Config/options.ini", "width=800");
    root.save("Star Courier/Config/stray.tmp", "new file");
    let before = tree(&root.saves());

    let error = {
        let _game = LockedFile::new(&held);
        restore_to(&archive, &sources).expect_err("swap fails")
    };

    assert!(matches!(error, RestoreError::Swap { .. }), "{error}");
    assert_eq!(tree(&root.saves()), before);
}

#[cfg(unix)]
#[test]
fn a_link_stays_and_its_target_is_restored() {
    let root = TestRoot::new();
    root.save("real/Lantern Keep/slot1.sav", "slot one");
    let link = root.saves().join("Lantern Keep");
    std::os::unix::fs::symlink(root.saves().join("real/Lantern Keep"), &link).expect("link");
    check_link_restore(&root, &link);
}

#[cfg(windows)]
#[test]
fn a_junction_stays_and_its_target_is_restored() {
    let root = TestRoot::new();
    root.save("real/Lantern Keep/slot1.sav", "slot one");
    let link = root.saves().join("Lantern Keep");
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(root.saves().join("real/Lantern Keep"))
        .output()
        .expect("mklink");
    assert!(status.status.success(), "{status:?}");
    check_link_restore(&root, &link);
}

fn check_link_restore(root: &TestRoot, link: &Path) {
    let archive = backup(root, "Lantern Keep", &[link.to_path_buf()]);
    root.save("real/Lantern Keep/slot1.sav", "changed");

    restore_to(&archive, &[link.to_path_buf()]).expect("restore");

    assert!(
        fs::symlink_metadata(link)
            .expect("link")
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(root.saves().join("real/Lantern Keep/slot1.sav")).expect("read"),
        "slot one"
    );
    assert_eq!(names_in(&root.saves()), ["Lantern Keep", "real"]);
    assert_eq!(names_in(&root.saves().join("real")), ["Lantern Keep"]);
}
