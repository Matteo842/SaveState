//! Listing and rotation of the backups of one profile folder, and the
//! temporary files a crash leaves behind.

mod common;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use common::{TestRoot, names_in};
use jiff::tz::TimeZone;
use ss_archive::{list_backups, remove_stale_temporary_files, rotate};

fn tz() -> TimeZone {
    TimeZone::fixed(jiff::tz::offset(1))
}

/// A fake backup file with a given modification time (days after 2026-01-01).
fn backup(dir: &Path, name: &str, modified_day: u64) -> PathBuf {
    fs::create_dir_all(dir).expect("dir");
    let path = dir.join(name);
    fs::write(&path, name).expect("write");
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600 + modified_day * 86_400);
    File::options()
        .write(true)
        .open(&path)
        .expect("open")
        .set_modified(time)
        .expect("set time");
    path
}

fn file_names(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| {
            path.file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn only_finished_backups_are_listed_newest_first() {
    let root = TestRoot::new();
    let dir = root.path().join("Game");
    backup(&dir, "Backup_Game_20261201_080000.zip", 3);
    backup(&dir, "Backup_Game_20261203_080000.zip", 1);
    backup(&dir, "Backup_Game_20261204_080000.zip.tmp", 9);
    backup(&dir, "notes.txt", 9);
    backup(&dir, "Other.zip", 9);
    backup(&dir, "backup_game_20261205_080000.zip", 9);
    fs::create_dir_all(dir.join("Backup_folder.zip")).expect("a folder with a backup name");

    let listed = list_backups(&dir, &tz()).expect("list");

    let names: Vec<&str> = listed
        .iter()
        .map(|backup| backup.file_name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Backup_Game_20261203_080000.zip",
            "Backup_Game_20261201_080000.zip"
        ]
    );
    assert_eq!(listed[0].time, "2026-12-03T08:00:00".parse().expect("time"));
}

#[test]
fn differs_from_3x_order_comes_from_the_name_not_the_file_time() {
    // A cloud download or a copy can give old backups a new file time. 3.x
    // sorts by file time, so its rotation would then delete the newest backup.
    let root = TestRoot::new();
    let dir = root.path().join("Game");
    backup(&dir, "Backup_Game_20261201_080000.zip", 300);
    backup(&dir, "Backup_Game_20261210_080000.zip", 1);

    let listed = list_backups(&dir, &tz()).expect("list");

    assert_eq!(listed[0].file_name, "Backup_Game_20261210_080000.zip");
}

#[test]
fn a_name_without_a_time_uses_the_file_time() {
    let root = TestRoot::new();
    let dir = root.path().join("Game");
    backup(&dir, "Backup_Game_before the boss.zip", 100);
    backup(&dir, "Backup_Game_20260102_080000.zip", 0);

    let listed = list_backups(&dir, &tz()).expect("list");

    assert_eq!(listed[0].file_name, "Backup_Game_before the boss.zip");
    assert_eq!(listed[0].time, "2026-04-11T01:00:00".parse().expect("time"));
}

#[test]
fn a_missing_folder_has_no_backups() {
    let root = TestRoot::new();
    assert_eq!(
        list_backups(&root.path().join("nothing"), &tz()).expect("list"),
        []
    );
}

#[test]
fn rotation_keeps_the_newest() {
    let root = TestRoot::new();
    let dir = root.path().join("Game");
    for day in 1..=4 {
        backup(&dir, &format!("Backup_Game_2026120{day}_080000.zip"), 0);
    }

    let report = rotate(&dir, 2, &[], None, &tz()).expect("rotate");

    assert_eq!(
        file_names(&report.deleted),
        [
            "Backup_Game_20261202_080000.zip",
            "Backup_Game_20261201_080000.zip"
        ]
    );
    assert_eq!(
        names_in(&dir),
        [
            "Backup_Game_20261203_080000.zip",
            "Backup_Game_20261204_080000.zip"
        ]
    );
}

#[test]
fn a_locked_backup_does_not_count_and_is_never_deleted() {
    let root = TestRoot::new();
    let dir = root.path().join("Game");
    let locked = backup(&dir, "Backup_Game_20261201_080000.zip", 0);
    for day in 2..=4 {
        backup(&dir, &format!("Backup_Game_2026120{day}_080000.zip"), 0);
    }

    let report = rotate(&dir, 2, &[locked], None, &tz()).expect("rotate");

    assert_eq!(
        file_names(&report.deleted),
        ["Backup_Game_20261202_080000.zip"]
    );
    assert_eq!(
        names_in(&dir),
        [
            "Backup_Game_20261201_080000.zip",
            "Backup_Game_20261203_080000.zip",
            "Backup_Game_20261204_080000.zip",
        ]
    );
}

#[test]
fn the_backup_just_written_is_never_deleted() {
    // Two backups copied from a PC whose clock was in 2030 sort newer than
    // the one just made.
    let root = TestRoot::new();
    let dir = root.path().join("Game");
    backup(&dir, "Backup_Game_20300101_080000.zip", 0);
    backup(&dir, "Backup_Game_20300102_080000.zip", 0);
    let new = backup(&dir, "Backup_Game_20261212_170550.zip", 0);

    let report = rotate(&dir, 2, &[], Some(&new), &tz()).expect("rotate");

    assert_eq!(
        file_names(&report.deleted),
        ["Backup_Game_20300101_080000.zip"]
    );
    assert!(new.exists());
}

#[test]
fn differs_from_3x_rotation_keeps_at_least_one_backup() {
    // With 0 backups to keep, 3.x deletes all of them, the new one too.
    let root = TestRoot::new();
    let dir = root.path().join("Game");
    backup(&dir, "Backup_Game_20261201_080000.zip", 0);
    backup(&dir, "Backup_Game_20261202_080000.zip", 0);

    rotate(&dir, 0, &[], None, &tz()).expect("rotate");

    assert_eq!(names_in(&dir), ["Backup_Game_20261202_080000.zip"]);
}

#[test]
fn a_crash_leaves_only_a_temporary_file_which_rotation_ignores_and_cleanup_removes() {
    let root = TestRoot::new();
    let dir = root.path().join("Game");
    let good = backup(&dir, "Backup_Game_20261201_080000.zip", 0);
    // What a power cut in the middle of a backup leaves: a half-written .tmp.
    let partial = backup(&dir, "Backup_Game_20261212_170550.zip.tmp", 0);

    let report = rotate(&dir, 1, &[], None, &tz()).expect("rotate");
    assert_eq!(report.deleted, Vec::<PathBuf>::new());
    assert!(good.exists() && partial.exists());

    // A temporary file changed recently may belong to a backup still running.
    assert_eq!(
        remove_stale_temporary_files(&dir, Duration::from_hours(24 * 365 * 10)),
        Vec::<PathBuf>::new()
    );
    assert_eq!(
        remove_stale_temporary_files(&dir, Duration::ZERO),
        [partial]
    );
    assert_eq!(names_in(&dir), ["Backup_Game_20261201_080000.zip"]);
}
