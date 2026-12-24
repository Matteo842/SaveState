use std::io::Cursor;

use jiff::tz::TimeZone;
use ss_model::FolderName;
use zip::write::SimpleFileOptions;

use super::*;
use crate::providers::memory::MemoryProvider;
use crate::sync::plan::{Direction, LocalBackup, LocalFolder, LockState, SyncPolicy, plan};
use crate::transfer::NoProgress;

fn folder(name: &str) -> FolderName {
    FolderName::from_stored(name).unwrap()
}

/// A small valid zip.
fn zip_bytes(text: &str) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(&mut out);
    writer
        .start_file("save.dat", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(text.as_bytes()).unwrap();
    writer.finish().unwrap();
    out.into_inner()
}

fn name(day: u32) -> String {
    format!("Backup_G_202612{day:02}_100000.zip")
}

fn write_local(root: &Path, day: u32, content: &[u8]) -> LocalBackup {
    let dir = root.join("G");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name(day)), content).unwrap();
    LocalBackup {
        name: name(day),
        size: content.len() as u64,
        time: ss_archive::time_in_name(&name(day)).unwrap(),
    }
}

fn policy(direction: Direction, max: Option<u32>) -> SyncPolicy {
    SyncPolicy {
        direction,
        max_backups: max,
        storage: None,
        time_zone: TimeZone::UTC,
    }
}

fn options(root: &Path) -> ExecuteOptions<'_> {
    ExecuteOptions {
        backup_root: root,
        bytes_per_second: None,
        commit_message: "SaveState: sync",
    }
}

#[test]
fn upload_then_rotation_then_finish() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = MemoryProvider::new();
    provider.put("G", &name(1), b"old");
    let backup = write_local(dir.path(), 2, b"new backup");
    let local = [LocalFolder {
        folder: folder("G"),
        backups: vec![backup],
        lock: LockState::None,
    }];
    let remote = provider.list().unwrap();
    let plan = plan(&local, &remote, &policy(Direction::Upload, Some(1)));
    let report = execute(
        &mut provider,
        &plan,
        &options(dir.path()),
        &mut NoProgress,
        &CancelToken::new(),
    );
    assert!(report.is_success(), "{report:?}");
    let tree = provider.tree();
    assert_eq!(tree["G"].keys().cloned().collect::<Vec<_>>(), [name(2)]);
    assert_eq!(tree["G"][&name(2)], b"new backup");
    assert_eq!(provider.finished(), ["SaveState: sync"]);
    // Known without asking the server again.
    let after = report.listing_after(remote).expect("known");
    let sizes = |folders: &[RemoteFolder]| -> Vec<(String, u64)> {
        let files = folders.iter().flat_map(|folder| &folder.files);
        files.map(|file| (file.name.clone(), file.size)).collect()
    };
    assert_eq!(sizes(&after), sizes(&provider.list().unwrap()));
    // The first upload of a folder.
    assert_eq!(report.listing_after(Vec::new()).expect("known"), after);
}

/// 3.x runs the cloud rotation even when uploads failed, so the newest
/// backup can be missing in the cloud while an older one was deleted.
#[test]
fn differs_from_3x_no_rotation_after_a_failed_upload() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = MemoryProvider::new();
    provider.put("G", &name(1), b"old");
    provider.fail_upload_of(&name(2));
    let backup = write_local(dir.path(), 2, b"new");
    let local = [LocalFolder {
        folder: folder("G"),
        backups: vec![backup],
        lock: LockState::None,
    }];
    let remote = provider.list().unwrap();
    let plan = plan(&local, &remote, &policy(Direction::Upload, Some(1)));
    let report = execute(
        &mut provider,
        &plan,
        &options(dir.path()),
        &mut NoProgress,
        &CancelToken::new(),
    );
    assert!(!report.is_success());
    assert_eq!(report.not_run.len(), 1);
    assert_eq!(report.listing_after(remote), None);
    assert!(provider.tree()["G"].contains_key(&name(1)), "old one kept");
    assert_eq!(provider.finished().len(), 0);
}

#[test]
fn download_goes_through_a_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = MemoryProvider::new();
    let content = zip_bytes("save");
    provider.put("G", &name(3), &content);
    let remote = provider.list().unwrap();
    let plan = plan(&[], &remote, &policy(Direction::Download, None));
    let report = execute(
        &mut provider,
        &plan,
        &options(dir.path()),
        &mut NoProgress,
        &CancelToken::new(),
    );
    assert!(report.is_success(), "{report:?}");
    let files: Vec<String> = fs::read_dir(dir.path().join("G"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, [name(3)]);
    assert_eq!(
        fs::read(dir.path().join("G").join(name(3))).unwrap(),
        content
    );
}

/// 3.x writes a download straight over the local file: a damaged or cut
/// remote file replaced a good local backup.
#[test]
fn differs_from_3x_a_damaged_download_keeps_the_local_file() {
    let dir = tempfile::tempdir().unwrap();
    let good = zip_bytes("good local backup");
    write_local(dir.path(), 3, &good);
    let mut provider = MemoryProvider::new();
    provider.put("G", &name(3), b"not a zip at all, cut in the middle");
    let local = [LocalFolder {
        folder: folder("G"),
        backups: vec![LocalBackup {
            name: name(3),
            size: good.len() as u64,
            time: ss_archive::time_in_name(&name(3)).unwrap(),
        }],
        lock: LockState::None,
    }];
    let remote = provider.list().unwrap();
    let plan = plan(&local, &remote, &policy(Direction::Download, None));
    assert_eq!(plan.actions.len(), 1);
    let report = execute(
        &mut provider,
        &plan,
        &options(dir.path()),
        &mut NoProgress,
        &CancelToken::new(),
    );
    assert!(matches!(
        report.outcomes[0].result,
        Err(CloudError::DamagedDownload { .. })
    ));
    assert_eq!(fs::read(dir.path().join("G").join(name(3))).unwrap(), good);
    assert_eq!(fs::read_dir(dir.path().join("G")).unwrap().count(), 1);
}

#[test]
fn cancel_stops_before_the_next_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = MemoryProvider::new();
    let a = write_local(dir.path(), 1, b"a");
    let b = write_local(dir.path(), 2, b"b");
    let local = [LocalFolder {
        folder: folder("G"),
        backups: vec![a, b],
        lock: LockState::None,
    }];
    let plan = plan(&local, &[], &policy(Direction::Upload, None));
    let cancel = CancelToken::new();
    cancel.cancel();
    let report = execute(
        &mut provider,
        &plan,
        &options(dir.path()),
        &mut NoProgress,
        &cancel,
    );
    assert!(report.cancelled);
    assert!(report.outcomes.is_empty());
    assert!(provider.tree().is_empty());
}
