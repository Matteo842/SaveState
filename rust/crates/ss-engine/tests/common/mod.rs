//! Shared helpers: a temporary root with saves, a backup folder, profiles
//! made in code, a clock that moves one second per backup and a fake disk.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use jiff::ZonedDateTime;
use ss_engine::{AppContext, Clock, Disk};
use ss_model::{
    FolderName, Group, GroupSettings, Overrides, Profile, ProfileId, ProfileKind, ProfileSet,
    SaveProfile, SaveSource, Settings,
};
use ss_store::LockedBackups;

/// A temporary root: `<root>/saves` for the games, `<root>/backups` for the
/// backups, and a context that points there.
pub struct World {
    dir: tempfile::TempDir,
    pub ctx: AppContext,
}

impl World {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let settings = Settings::defaults(dir.path().join("backups"));
        let ctx = AppContext::new(
            settings,
            ProfileSet::default(),
            LockedBackups::Known(BTreeMap::new()),
        )
        .with_clock(StepClock::default())
        .with_disk(FakeDisk(Some(u64::MAX)));
        Self { dir, ctx }
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    /// `<root>/saves/<relative>` with `text` in it.
    pub fn save(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.root().join("saves").join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(&path, text).expect("write");
        path
    }

    pub fn add_profile(&mut self, name: &str, paths: Vec<PathBuf>) -> ProfileId {
        self.add_source(name, SaveSource::Files { paths })
    }

    pub fn add_source(&mut self, name: &str, source: SaveSource) -> ProfileId {
        let id = ProfileId::random();
        self.ctx.profiles.profiles.push(Profile {
            id,
            name: name.to_owned(),
            kind: ProfileKind::Saves(SaveProfile {
                backup_folder: FolderName::from_profile_name(name),
                source,
                overrides: Overrides::default(),
                auto_backup: None,
            }),
            extra: serde_json::Map::new(),
        });
        id
    }

    pub fn add_group(&mut self, name: &str, members: &[ProfileId]) -> ProfileId {
        let id = ProfileId::random();
        self.ctx.profiles.profiles.push(Profile {
            id,
            name: name.to_owned(),
            kind: ProfileKind::Group(Group {
                members: members.to_vec(),
                settings: GroupSettings::default(),
            }),
            extra: serde_json::Map::new(),
        });
        id
    }

    /// `<root>/backups/<profile folder>`.
    pub fn profile_dir(&self, name: &str) -> PathBuf {
        self.ctx.profile_dir(&FolderName::from_profile_name(name))
    }

    /// File names in the backup folder of a profile, sorted.
    pub fn backups_of(&self, name: &str) -> Vec<String> {
        let dir = self.profile_dir(name);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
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
}

/// 2026-12-12 17:05:50 local time, one second later at every call, so two
/// backups of the same profile never get the same name.
#[derive(Default)]
pub struct StepClock {
    calls: AtomicU64,
}

impl Clock for StepClock {
    fn now(&self) -> ZonedDateTime {
        let start: ZonedDateTime = "2026-12-12T17:05:50+01:00[+01:00]".parse().expect("time");
        let step = self.calls.fetch_add(1, Ordering::SeqCst);
        start
            .checked_add(Duration::from_secs(step))
            .expect("time in range")
    }
}

/// A disk with a fixed amount of free space; `None` = the system cannot tell.
pub struct FakeDisk(pub Option<u64>);

impl Disk for FakeDisk {
    fn available_space(&self, _path: &Path) -> io::Result<u64> {
        self.0.ok_or_else(|| io::Error::other("no such disk"))
    }
}

/// Every file below `dir` with its text, by path with `/`.
pub fn tree(dir: &Path) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path
                    .strip_prefix(dir)
                    .expect("below dir")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let text = String::from_utf8_lossy(&fs::read(&path).expect("read")).into_owned();
                found.insert(relative, text);
            }
        }
    }
    found
}
