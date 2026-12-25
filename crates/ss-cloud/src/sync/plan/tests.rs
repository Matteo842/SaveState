use super::*;

fn folder(name: &str) -> FolderName {
    FolderName::from_stored(name).unwrap()
}

/// `Backup_<folder>_<stamp>.zip` for a short stamp like `20261201_100000`.
fn zip(folder: &str, stamp: &str) -> String {
    format!("Backup_{folder}_{stamp}.zip")
}

fn local(name: &str, backups: &[(&str, u64)]) -> LocalFolder {
    LocalFolder {
        folder: folder(name),
        backups: backups
            .iter()
            .map(|(stamp, size)| {
                let file = zip(name, stamp);
                LocalBackup {
                    time: time_in_name(&file).unwrap(),
                    name: file,
                    size: *size,
                }
            })
            .collect(),
        lock: LockState::None,
    }
}

fn remote(name: &str, files: &[(&str, u64)]) -> RemoteFolder {
    RemoteFolder {
        name: name.to_owned(),
        files: files
            .iter()
            .map(|(stamp, size)| RemoteFile {
                name: if stamp.contains('.') {
                    (*stamp).to_owned()
                } else {
                    zip(name, stamp)
                },
                size: *size,
                modified: None,
            })
            .collect(),
    }
}

fn policy(direction: Direction, max_backups: Option<u32>) -> SyncPolicy {
    SyncPolicy {
        direction,
        max_backups,
        storage: None,
        time_zone: TimeZone::UTC,
    }
}

/// Actions as short strings: `up G 1`, `down G 1`, `del G 1`, where the
/// number is the day of the stamp `202612DD_100000`.
fn summary(plan: &SyncPlan) -> Vec<String> {
    plan.actions
        .iter()
        .map(|action| {
            let (verb, folder, name) = match action {
                Action::Upload { folder, file, .. } => ("up", folder, &file.name),
                Action::Download { folder, file, .. } => ("down", folder, &file.name),
                Action::DeleteRemote { folder, file } => ("del", folder, &file.name),
            };
            let day = name
                .rsplit('_')
                .nth(1)
                .map_or(name.as_str(), |stamp| &stamp[6..8]);
            format!("{verb} {folder} {}", day.trim_start_matches('0'))
        })
        .collect()
}

fn day(d: u32) -> String {
    format!("202612{d:02}_100000")
}

#[test]
fn upload_cases() {
    struct Case {
        name: &'static str,
        local: Vec<u32>,
        remote: Vec<u32>,
        direction: Direction,
        max: Option<u32>,
        expected: Vec<&'static str>,
    }
    let cases = [
        Case {
            name: "everything new goes up, newest first",
            local: vec![1, 3, 2],
            remote: vec![],
            direction: Direction::Upload,
            max: None,
            expected: vec!["up G 3", "up G 2", "up G 1"],
        },
        Case {
            name: "same name and size is already there",
            local: vec![1, 2],
            remote: vec![1],
            direction: Direction::Upload,
            max: None,
            expected: vec!["up G 2"],
        },
        Case {
            name: "after an automatic backup only the newest goes up",
            local: vec![1, 2, 3],
            remote: vec![],
            direction: Direction::UploadLatest,
            max: None,
            expected: vec!["up G 3"],
        },
        Case {
            name: "rotation keeps the newest N",
            local: vec![4],
            remote: vec![1, 2, 3],
            direction: Direction::Upload,
            max: Some(2),
            expected: vec!["up G 4", "del G 1", "del G 2"],
        },
        Case {
            name: "differs_from_3x: rotation also after an automatic backup",
            local: vec![1, 2, 5],
            remote: vec![3, 4],
            direction: Direction::UploadLatest,
            max: Some(2),
            expected: vec!["up G 5", "del G 3"],
        },
        Case {
            name: "differs_from_3x: a backup older than the kept ones is not uploaded",
            local: vec![1],
            remote: vec![5, 6],
            direction: Direction::Upload,
            max: Some(2),
            expected: vec![],
        },
        Case {
            name: "nothing here: nothing to do",
            local: vec![],
            remote: vec![1, 2],
            direction: Direction::Upload,
            max: None,
            expected: vec![],
        },
    ];
    for case in cases {
        let stamps = |days: &[u32]| days.iter().map(|d| day(*d)).collect::<Vec<_>>();
        let l = stamps(&case.local);
        let r = stamps(&case.remote);
        let l: Vec<(&str, u64)> = l.iter().map(|s| (s.as_str(), 10)).collect();
        let r: Vec<(&str, u64)> = r.iter().map(|s| (s.as_str(), 10)).collect();
        let result = plan(
            &[local("G", &l)],
            &[remote("G", &r)],
            &policy(case.direction, case.max),
        );
        assert_eq!(summary(&result), case.expected, "{}", case.name);
    }
}

#[test]
fn a_different_size_is_uploaded_again() {
    let result = plan(
        &[local("G", &[(&day(1), 20)])],
        &[remote("G", &[(&day(1), 7)])],
        &policy(Direction::Upload, None),
    );
    assert_eq!(
        result.actions,
        [Action::Upload {
            folder: folder("G"),
            file: LocalBackup {
                name: zip("G", &day(1)),
                size: 20,
                time: time_in_name(&zip("G", &day(1))).unwrap()
            },
            replaces: Some(7),
        }]
    );
}

/// 3.x sorts the cloud rotation by the time of the remote file
/// (`_cleanup_old_backups_ftp`, `_cleanup_old_backups_webdav`), which is
/// the upload time: a backup uploaded today from another PC looks newer
/// than everything else even if it is a week old, and a newer one uploaded
/// earlier gets deleted.
#[test]
fn differs_from_3x_rotation_follows_the_time_in_the_name() {
    let mut r = remote("G", &[(&day(1), 10), (&day(9), 10)]);
    // The old backup was uploaded last.
    r.files[0].modified = Some("2026-12-30T00:00:00Z".parse().unwrap());
    r.files[1].modified = Some("2026-12-10T00:00:00Z".parse().unwrap());
    let result = plan(
        &[local("G", &[(&day(5), 10)])],
        &[r],
        &policy(Direction::Upload, Some(2)),
    );
    assert_eq!(summary(&result), ["up G 5", "del G 1"]);
}

/// Locked backups are kept in the cloud too and do not count, like the
/// local rotation (`ss_archive::rotate`). 3.x deletes them from the cloud.
#[test]
fn differs_from_3x_locked_backups_stay_in_the_cloud() {
    let mut l = local("G", &[(&day(4), 10)]);
    l.lock = LockState::Locked(zip("G", &day(1)));
    let result = plan(
        &[l],
        &[remote("G", &[(&day(1), 10), (&day(2), 10), (&day(3), 10)])],
        &policy(Direction::Upload, Some(2)),
    );
    assert_eq!(summary(&result), ["up G 4", "del G 2"]);
}

/// The locked backup goes up above the limit, old or new, and takes the
/// place of no other.
#[test]
fn a_locked_backup_goes_up_whatever_the_limit() {
    let there = [remote("G", &[(&day(2), 10), (&day(3), 10)])];
    let mut l = local("G", &[(&day(1), 10), (&day(3), 10), (&day(4), 10)]);
    l.lock = LockState::Locked(zip("G", &day(1)));
    let result = plan(&[l.clone()], &there, &policy(Direction::Upload, Some(2)));
    assert_eq!(summary(&result), ["up G 4", "up G 1", "del G 2"]);
    assert_eq!(result.skipped, []);
    // The newest one is locked: both ways of uploading send it.
    l.lock = LockState::Locked(zip("G", &day(4)));
    for direction in [Direction::Upload, Direction::UploadLatest] {
        let result = plan(&[l.clone()], &there, &policy(direction, Some(2)));
        assert_eq!(summary(&result), ["up G 4"], "{direction:?}");
    }
}

#[test]
fn unreadable_locks_stop_the_cloud_rotation() {
    let mut l = local("G", &[(&day(4), 10)]);
    l.lock = LockState::Unknown;
    let result = plan(
        &[l],
        &[remote("G", &[(&day(1), 10), (&day(2), 10)])],
        &policy(Direction::Upload, Some(1)),
    );
    assert_eq!(summary(&result), ["up G 4"]);
    assert_eq!(result.skipped[0].reason, SkipReason::LocksUnreadable);
}

#[test]
fn other_remote_files_are_never_touched() {
    let result = plan(
        &[local("G", &[(&day(3), 10)])],
        &[remote(
            "G",
            &[
                (&day(1), 10),
                ("notes.txt", 1),
                ("Backup_G_20261202_100000.zip.tmp", 5),
            ],
        )],
        &policy(Direction::Upload, Some(1)),
    );
    assert_eq!(summary(&result), ["up G 3", "del G 1"]);
}

/// 3.x checks the limit only before a manual upload, only on Google Drive,
/// and with the size before the upload (`check_storage_limit`:
/// `current_gb < max_gb`). 4.0 checks every upload against the size after
/// it, and leaves out the oldest uploads first.
#[test]
fn differs_from_3x_storage_limit_counts_the_upload() {
    let mut p = policy(Direction::Upload, None);
    p.storage = Some(StorageLimit {
        max_bytes: 100,
        used_bytes: 60,
    });
    let result = plan(
        &[local("G", &[(&day(1), 30), (&day(2), 30)])],
        &[remote("G", &[])],
        &p,
    );
    assert_eq!(summary(&result), ["up G 2"]);
    assert_eq!(
        result.skipped,
        [Skipped {
            folder: "G".into(),
            file: Some(zip("G", &day(1))),
            reason: SkipReason::StorageLimit
        }]
    );
}

#[test]
fn storage_limit_with_rotation_keeps_what_the_skipped_upload_would_replace() {
    let mut p = policy(Direction::Upload, Some(1));
    p.storage = Some(StorageLimit {
        max_bytes: 100,
        used_bytes: 90,
    });
    // Uploading day 2 (50) and deleting day 1 (40) ends at 100: allowed.
    let result = plan(
        &[local("G", &[(&day(2), 50)])],
        &[remote("G", &[(&day(1), 40)])],
        &p,
    );
    assert_eq!(summary(&result), ["up G 2", "del G 1"]);
    // 51 bytes: over the limit. Nothing goes up, so day 1 must stay.
    let result = plan(
        &[local("G", &[(&day(2), 51)])],
        &[remote("G", &[(&day(1), 40)])],
        &p,
    );
    assert_eq!(summary(&result).len(), 0);
    assert_eq!(result.skipped[0].reason, SkipReason::StorageLimit);
}

#[test]
fn download_cases() {
    let result = plan(
        &[local("G", &[(&day(1), 10), (&day(2), 99)])],
        &[
            remote(
                "G",
                &[(&day(1), 10), (&day(2), 10), (&day(3), 10), ("x.txt", 1)],
            ),
            remote("New", &[(&day(4), 10)]),
        ],
        &policy(Direction::Download, Some(1)),
    );
    // Max backups is for the cloud only: downloads bring everything.
    assert_eq!(summary(&result), ["down G 3", "down G 2", "down New 4"]);
    assert_eq!(result.unchanged, 1);
    assert!(matches!(
        &result.actions[1],
        Action::Download { replaces: true, .. }
    ));
}

#[test]
fn download_refuses_unsafe_names() {
    let mut r = remote("G", &[(&day(1), 10)]);
    r.files.push(RemoteFile {
        name: "..\\..\\evil.zip".into(),
        size: 1,
        modified: None,
    });
    let result = plan(
        &[],
        &[r, remote("..", &[(&day(1), 10)]), remote("a:b", &[])],
        &policy(Direction::Download, None),
    );
    assert_eq!(summary(&result), ["down G 1"]);
    let reasons: Vec<_> = result
        .skipped
        .iter()
        .map(|s| (s.folder.as_str(), s.reason))
        .collect();
    assert_eq!(
        reasons,
        [
            ("G", SkipReason::UnsafeName),
            ("..", SkipReason::UnsafeName),
            ("a:b", SkipReason::UnsafeName)
        ]
    );
}

#[test]
fn bytes_are_summed() {
    let result = plan(
        &[local("G", &[(&day(1), 10), (&day(2), 5)])],
        &[],
        &policy(Direction::Upload, None),
    );
    assert_eq!(result.upload_bytes(), 15);
    assert_eq!(result.download_bytes(), 0);
}
