//! Shared helpers: a temporary root with save files and a backup folder.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use ss_archive::{BackupRequest, UnreadablePolicy};
use ss_model::{CompressionMode, FolderName};

pub struct TestRoot {
    dir: tempfile::TempDir,
}

impl TestRoot {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("temp dir"),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// `<root>/saves/<relative>` with `text` in it.
    pub fn save(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.saves().join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(&path, text).expect("write");
        path
    }

    pub fn saves(&self) -> PathBuf {
        self.path().join("saves")
    }

    /// `<root>/backups/<profile folder>`.
    pub fn profile_dir(&self, folder: &FolderName) -> PathBuf {
        self.path().join("backups").join(folder.as_str())
    }
}

/// A fixed local time, so names made from it are known in advance.
pub fn now() -> ZonedDateTime {
    "2026-12-12T17:05:50+01:00[+01:00]".parse().expect("time")
}

pub fn request<'a>(
    profile_name: &'a str,
    folder: &'a FolderName,
    profile_dir: &'a Path,
    sources: &'a [PathBuf],
    now: &'a ZonedDateTime,
) -> BackupRequest<'a> {
    BackupRequest {
        profile_name,
        folder,
        profile_dir,
        sources,
        compression: CompressionMode::Standard,
        unreadable: UnreadablePolicy::Fail,
        now,
    }
}

/// Every entry of a zip with its content, as any zip reader sees it.
pub fn zip_contents(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(File::open(path).expect("open zip")).expect("zip");
    let mut contents = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("entry");
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).expect("read entry");
        contents.insert(entry.name().expect("name").into_owned(), bytes);
    }
    contents
}

/// File names in a folder, sorted.
pub fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// Keeps a file impossible to open for other readers while it lives:
/// opened without sharing on Windows (like a game that locks its save),
/// without permissions on Linux.
pub struct LockedFile {
    path: PathBuf,
    #[cfg(windows)]
    _handle: File,
}

impl LockedFile {
    pub fn new(path: &Path) -> Self {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let handle = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(path)
                .expect("lock file");
            Self {
                path: path.to_path_buf(),
                _handle: handle,
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("chmod");
            Self {
                path: path.to_path_buf(),
            }
        }
    }
}

impl Drop for LockedFile {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o644));
        }
        #[cfg(windows)]
        let _ = &self.path;
    }
}
