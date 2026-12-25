use jiff::tz::TimeZone;
use ss_model::FolderName;

use super::*;
use crate::provider::RemoteFile;
use crate::sync::plan::{LocalBackup, LockState, StorageLimit};

/// Day of December 2026 and size.
type Backups<'a> = &'a [(i8, u64)];

fn zip(day: i8) -> String {
    format!("Backup_G_202612{day:02}_100000.zip")
}

fn here(backups: Backups<'_>) -> LocalFolder {
    LocalFolder {
        folder: FolderName::from_stored("G").unwrap(),
        backups: backups
            .iter()
            .map(|(day, size)| LocalBackup {
                name: zip(*day),
                size: *size,
                time: time_in_name(&zip(*day)).unwrap(),
            })
            .collect(),
        lock: LockState::None,
    }
}

fn file(name: &str, modified: Option<&str>) -> RemoteFile {
    RemoteFile {
        name: name.to_owned(),
        size: 10,
        modified: modified.map(|time| time.parse().unwrap()),
    }
}

fn there(backups: Backups<'_>) -> RemoteFolder {
    RemoteFolder {
        name: "G".to_owned(),
        files: backups
            .iter()
            .map(|(day, size)| RemoteFile {
                size: *size,
                ..file(&zip(*day), None)
            })
            .collect(),
    }
}

fn limits(max_backups: Option<u32>) -> SyncPolicy {
    SyncPolicy {
        direction: Direction::Upload,
        max_backups,
        storage: None,
        time_zone: TimeZone::UTC,
    }
}

/// Compares, and checks that "to upload" is what an upload sends.
fn result(local: &LocalFolder, remote: &RemoteFolder, policy: &SyncPolicy) -> Comparison {
    let found = compare(local, Some(remote), policy);
    let sent = plan(
        std::slice::from_ref(local),
        std::slice::from_ref(remote),
        policy,
    );
    let sent = sent
        .actions
        .iter()
        .filter(|a| matches!(a, Action::Upload { .. }))
        .count();
    assert_eq!(found.to_upload, sent, "what Upload would send");
    found
}

#[test]
fn the_two_sides() {
    let nothing = Comparison::default();
    let cases: [(&str, Backups<'_>, Backups<'_>, Comparison); 6] = [
        (
            "the same files",
            &[(1, 10), (2, 10)],
            &[(1, 10), (2, 10)],
            nothing,
        ),
        (
            "a new backup here",
            &[(1, 10), (2, 10), (3, 10)],
            &[(1, 10)],
            Comparison {
                to_upload: 2,
                ..nothing
            },
        ),
        (
            "another PC made a newer one",
            &[(1, 10)],
            &[(1, 10), (2, 10)],
            Comparison {
                to_download: 1,
                ..nothing
            },
        ),
        (
            "both, with two PCs",
            &[(1, 10), (3, 10)],
            &[(1, 10), (2, 10), (4, 10)],
            Comparison {
                to_upload: 1,
                to_download: 1,
                older_in_cloud: 1,
                ..nothing
            },
        ),
        (
            "nothing in the cloud",
            &[(1, 10)],
            &[],
            Comparison {
                to_upload: 1,
                ..nothing
            },
        ),
        (
            "nothing here: everything can come down",
            &[],
            &[(1, 10), (2, 10)],
            Comparison {
                to_download: 2,
                ..nothing
            },
        ),
    ];
    for (name, local, remote, expected) in cases {
        let found = result(&here(local), &there(remote), &limits(None));
        assert_eq!(found, expected, "{name}");
        assert_eq!(found.is_up_to_date(), expected == nothing, "{name}");
    }
    let alone = compare(&here(&[(1, 10)]), None, &limits(None));
    assert_eq!((alone.to_upload, alone.is_up_to_date()), (1, false));
}

#[test]
fn old_backups_left_out_by_the_cloud_limit_are_not_to_upload() {
    let local = here(&[(1, 10), (2, 10), (3, 10), (4, 10)]);
    let found = result(&local, &there(&[(3, 10), (4, 10)]), &limits(Some(2)));
    assert_eq!((found.to_upload, found.left_out), (0, 2));
    assert!(found.is_up_to_date());
    // The newest one is not there yet: that one, and only that one.
    let found = result(&local, &there(&[(2, 10), (3, 10)]), &limits(Some(2)));
    assert_eq!((found.to_upload, found.left_out), (1, 1));
    assert!(!found.is_up_to_date());
}

#[test]
fn old_backups_deleted_here_are_not_to_download() {
    let found = result(
        &here(&[(4, 10), (5, 10)]),
        &there(&[(1, 10), (2, 10), (3, 10), (4, 10), (5, 10)]),
        &limits(None),
    );
    assert_eq!((found.to_download, found.older_in_cloud), (0, 3));
    assert!(found.is_up_to_date());
}

#[test]
fn another_size_is_another_file() {
    let found = result(
        &here(&[(1, 10), (2, 10)]),
        &there(&[(1, 10), (2, 7)]),
        &limits(None),
    );
    assert_eq!(
        found,
        Comparison {
            to_upload: 1,
            different: 1,
            ..Comparison::default()
        }
    );
    assert!(!found.is_up_to_date());
    // Out of the cloud limit it is not sent, but it is still not the same.
    let found = result(
        &here(&[(1, 10), (2, 10)]),
        &there(&[(1, 7), (2, 10)]),
        &limits(Some(1)),
    );
    assert_eq!((found.to_upload, found.different), (0, 1));
    assert!(!found.is_up_to_date());
}

#[test]
fn a_full_cloud_is_not_up_to_date() {
    let mut policy = limits(None);
    policy.storage = Some(StorageLimit {
        max_bytes: 100,
        used_bytes: 85,
    });
    let found = result(
        &here(&[(1, 10), (2, 10), (3, 10)]),
        &there(&[(1, 10)]),
        &policy,
    );
    assert_eq!((found.to_upload, found.no_room), (1, 1));
    policy.storage = Some(StorageLimit {
        max_bytes: 100,
        used_bytes: 100,
    });
    let found = result(&here(&[(1, 10), (2, 10)]), &there(&[(1, 10)]), &policy);
    assert_eq!((found.to_upload, found.no_room), (0, 1));
    assert!(!found.is_up_to_date());
}

/// The cloud limit does not stop the locked backup, even if it is old: it
/// waits for an upload, it is not one of those left here on purpose.
#[test]
fn a_locked_backup_is_to_upload_whatever_the_limit() {
    let mut local = here(&[(1, 10), (2, 10), (4, 10), (5, 10)]);
    local.lock = LockState::Locked(zip(1));
    let found = result(&local, &there(&[(4, 10), (5, 10)]), &limits(Some(2)));
    assert_eq!((found.to_upload, found.held, found.left_out), (1, 0, 1));
    assert!(!found.is_up_to_date());
    let found = result(
        &local,
        &there(&[(1, 10), (4, 10), (5, 10)]),
        &limits(Some(2)),
    );
    assert_eq!((found.to_upload, found.left_out), (0, 1));
    assert!(found.is_up_to_date());
}

/// The cloud is full of newer ones: the newest one here stays only here.
#[test]
fn the_newest_backup_kept_out_by_the_limit_is_told() {
    let local = here(&[(1, 10), (2, 10)]);
    let found = result(&local, &there(&[(4, 10), (5, 10)]), &limits(Some(2)));
    assert_eq!((found.to_upload, found.held, found.left_out), (0, 1, 1));
    assert_eq!(found.to_download, 2);
    assert!(!found.is_up_to_date());
}

#[test]
fn unreadable_locks_count_everything_that_goes_up() {
    let mut local = here(&[(1, 10), (2, 10), (3, 10)]);
    local.lock = LockState::Unknown;
    let found = result(&local, &there(&[(3, 10)]), &limits(Some(1)));
    assert_eq!((found.to_upload, found.left_out), (2, 0));
}

#[test]
fn other_files_do_not_count() {
    let mut remote = there(&[(1, 10)]);
    remote.files.push(file("notes.txt", None));
    remote.files.push(file("desktop.ini", None));
    remote.files.push(file(&format!("{}.tmp", zip(9)), None));
    assert!(result(&here(&[(1, 10)]), &remote, &limits(None)).is_up_to_date());
}

#[test]
fn what_cannot_be_compared_is_never_up_to_date() {
    let local = here(&[(5, 10)]);
    let with = |extra: RemoteFile| {
        let mut remote = there(&[(5, 10)]);
        remote.files.push(extra);
        result(&local, &remote, &limits(None))
    };
    // No date in the name and none from the server.
    let found = with(file("Backup_G_mine.zip", None));
    assert_eq!((found.unsure, found.is_up_to_date()), (1, false));
    // The server knows when: later than here, or before.
    let found = with(file("Backup_G_mine.zip", Some("2026-12-09T00:00:00Z")));
    assert_eq!((found.to_download, found.unsure), (1, 0));
    let found = with(file("Backup_G_mine.zip", Some("2026-12-02T00:00:00Z")));
    assert_eq!((found.older_in_cloud, found.is_up_to_date()), (1, true));
    // A name for another system: it cannot come down, but it is newer.
    let found = with(file("Backup_a:b_20261209_100000.zip", None));
    assert_eq!((found.to_download, found.unsure), (0, 1));
    assert!(!found.is_up_to_date());
    let found = with(file("Backup_a:b_20261202_100000.zip", None));
    assert_eq!((found.older_in_cloud, found.is_up_to_date()), (1, true));
}

/// The time of a renamed file is the one of its copy: it must not hide a
/// newer backup of another PC.
#[test]
fn a_renamed_backup_does_not_hide_newer_ones() {
    let mut local = here(&[(1, 10)]);
    local.backups.push(LocalBackup {
        name: "Backup_G_mine.zip".to_owned(),
        size: 10,
        time: "2026-12-30T00:00:00".parse().unwrap(),
    });
    let mut remote = there(&[(1, 10), (9, 10)]);
    remote.files.push(file("Backup_G_mine.zip", None));
    let found = result(&local, &remote, &limits(None));
    assert_eq!((found.to_download, found.is_up_to_date()), (1, false));
}
