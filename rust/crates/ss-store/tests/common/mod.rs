//! Shared helpers: a temporary root that stands for the whole computer
//! (program folder, `AppData`, backup folders). Every path the store reports
//! is checked to be inside it, so a test cannot touch real files.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use serde_json::Value;
use ss_store::{Env, MirrorOutcome, SaveReport};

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

    /// Folder of the program (where the portable pointer goes).
    pub fn exe_dir(&self) -> PathBuf {
        self.path().join("program")
    }

    /// `%LOCALAPPDATA%\SaveState` of the fake computer.
    pub fn app_data(&self) -> PathBuf {
        self.path().join("localappdata").join("SaveState")
    }

    /// Backup folder proposed by default on the fake computer.
    pub fn default_backups(&self) -> PathBuf {
        self.path().join("default-backups")
    }

    pub fn env(&self) -> Env {
        Env {
            config_dir_arg: None,
            exe_dir: Some(self.exe_dir()),
            appimage: None,
            app_data_dir: Some(self.app_data()),
            default_backup_dir: self.default_backups(),
        }
    }

    /// Writes `text` to `relative` (folders created as needed).
    pub fn write(&self, relative: impl AsRef<Path>, text: &str) -> PathBuf {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(&path, text).expect("write");
        path
    }

    /// Fails the test when `path` is outside the temporary root.
    pub fn assert_inside(&self, path: &Path) {
        assert!(
            path.starts_with(self.path()),
            "{} is outside the test root {}",
            path.display(),
            self.path().display()
        );
    }

    /// Every path of a save report must be inside the root.
    pub fn assert_report_inside(&self, report: &SaveReport) {
        self.assert_inside(&report.path);
        if let Some(copy) = &report.backup_v3 {
            self.assert_inside(copy);
        }
        match &report.mirror {
            MirrorOutcome::Written { path, snapshot } => {
                self.assert_inside(path);
                if let Some(snapshot) = snapshot {
                    self.assert_inside(snapshot);
                }
            }
            MirrorOutcome::KeptOld { path } | MirrorOutcome::Failed { path, .. } => {
                self.assert_inside(path);
            }
            MirrorOutcome::SameFolder => {}
        }
    }
}

/// A fixture of `rust/tests/fixtures/config-v3/`.
pub fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/config-v3")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A settings fixture with `backup_base_dir` moved into the test root, so
/// the mirror is written there and not on a real drive.
pub fn settings_with_backup_dir(name: &str, backup_dir: &Path) -> String {
    let mut value: Value = serde_json::from_str(&fixture(name)).expect("fixture JSON");
    value["backup_base_dir"] = Value::String(backup_dir.to_string_lossy().into_owned());
    serde_json::to_string_pretty(&value).expect("JSON")
}

/// A minimal 3.x `settings.json` whose backup folder is `backup_dir`.
pub fn settings_3x(backup_dir: &Path, portable: bool) -> String {
    serde_json::json!({
        "backup_base_dir": backup_dir.to_string_lossy(),
        "max_backups": 3,
        "portable_config_only": portable,
    })
    .to_string()
}

/// A fixed local time, so names made from it are known in advance.
pub fn now() -> ZonedDateTime {
    "2026-12-12T17:05:50+01:00[+01:00]".parse().expect("time")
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
