//! Save folders that are not there any more. Without this a missing folder
//! looked like "nothing changed", and nobody was told that the backups had
//! stopped.
//!
//! The rules:
//! - Two situations are kept apart. The folder is gone while its drive is
//!   there ([`MissingKind::Gone`]): told after a couple of minutes, because
//!   a game or a cloud client can replace its folder. The whole drive or
//!   network folder is not there ([`MissingKind::DriveAway`]): normal for a
//!   USB drive, so it is told only after many days.
//! - Each is told once, also across restarts: what was told is kept by the
//!   [`Host`](crate::Host) until the folder is back. A folder that comes
//!   back and disappears again is told again.
//! - Everything found in one look is one event: ten games on the same disk
//!   are one notification.
//! - A path that cannot be read for another reason (no permission) is
//!   neither present nor missing: nothing is told and nothing forgotten.
//!
//! Only names and times are read here; the saves and the backups are never
//! touched.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use ss_model::ProfileId;

use crate::profiles::Watched;
use crate::tuning::Tuning;

/// Why a save path is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MissingKind {
    /// Its whole drive or network folder is not there.
    DriveAway,
    /// The drive is there, the folder (or file) is not.
    Gone,
}

/// A save path that is not there, remembered between runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingRecord {
    pub profile: ProfileId,
    pub path: PathBuf,
    /// When it was first found missing.
    pub since: Timestamp,
    /// What the user was already told.
    pub told: Option<MissingKind>,
}

/// One profile whose saves are not there, as it is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingSaves {
    pub profile: String,
    /// The paths that are not there.
    pub paths: Vec<String>,
    /// Other paths of the profile are still there.
    pub partly: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathState {
    Present,
    Missing(MissingKind),
    /// It cannot be read: neither there nor missing.
    Unknown,
}

/// The state of paths, asking each drive or network folder once: one that
/// does not answer can take seconds.
#[derive(Default)]
struct Look {
    roots: HashMap<PathBuf, bool>,
}

impl Look {
    fn state(&mut self, path: &Path) -> PathState {
        let Some(root) = root_of(path) else {
            return self.below(path);
        };
        let there = *self
            .roots
            .entry(root)
            .or_insert_with_key(|root| is_there(root));
        if there {
            self.below(path)
        } else {
            PathState::Missing(MissingKind::DriveAway)
        }
    }

    #[allow(clippy::unused_self)]
    fn below(&self, path: &Path) -> PathState {
        match fs::metadata(path) {
            Ok(_) => PathState::Present,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                PathState::Missing(MissingKind::Gone)
            }
            Err(_) => PathState::Unknown,
        }
    }
}

/// The part of `path` that comes and goes with a device: the drive letter
/// or the network share on Windows, the mount point elsewhere. `None`: a
/// place that is always there.
fn root_of(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    match parts.next()? {
        prefix @ Component::Prefix(_) => {
            let mut root = PathBuf::from(prefix.as_os_str());
            root.push(std::path::MAIN_SEPARATOR_STR);
            Some(root)
        }
        Component::RootDir => mount_point(path),
        _ => None,
    }
}

/// Where removable drives are mounted by the desktops: `/media/<user>/<name>`
/// and `/run/media/<user>/<name>`, `/mnt/<name>`, `/Volumes/<name>` (macOS).
fn mount_point(path: &Path) -> Option<PathBuf> {
    [
        ("/run/media", 2),
        ("/media", 2),
        ("/mnt", 1),
        ("/Volumes", 1),
    ]
    .into_iter()
    .find_map(|(base, below)| {
        let names: Vec<Component<'_>> = path.strip_prefix(base).ok()?.components().collect();
        (names.len() >= below)
            .then(|| Path::new(base).join(names[..below].iter().collect::<PathBuf>()))
    })
}

/// Whether the device of `root` is there. An empty mount point is the
/// folder left behind by a drive that is not mounted.
fn is_there(root: &Path) -> bool {
    if cfg!(windows) {
        return fs::metadata(root).is_ok();
    }
    match fs::read_dir(root) {
        Ok(mut entries) => entries.next().is_some(),
        Err(error) => error.kind() == io::ErrorKind::PermissionDenied,
    }
}

/// Whether a path of `paths` is not there now: a backup would fail.
pub(crate) fn any_missing(paths: &[PathBuf]) -> bool {
    let mut look = Look::default();
    paths
        .iter()
        .any(|path| matches!(look.state(path), PathState::Missing(_)))
}

/// What one look found that must be told, by kind.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Found {
    pub news: Vec<(MissingKind, Vec<MissingSaves>)>,
    /// The records changed: they must be kept.
    pub changed: bool,
}

/// The missing save paths of the watched profiles.
#[derive(Debug, Default)]
pub(crate) struct MissingWatch {
    records: Vec<MissingRecord>,
    /// Since when each path is missing in this run without a break, and
    /// how: one look is not enough to say it.
    seen: HashMap<(ProfileId, PathBuf), (MissingKind, Duration)>,
}

impl MissingWatch {
    pub(crate) fn new(records: Vec<MissingRecord>) -> Self {
        Self {
            records,
            seen: HashMap::new(),
        }
    }

    pub(crate) fn records(&self) -> &[MissingRecord] {
        &self.records
    }

    /// The computer slept: drives come back one by one, count again.
    pub(crate) fn forget_seen(&mut self) {
        self.seen.clear();
    }

    /// Looks at every save path of `profiles`. `now`: scheduler time,
    /// `wall`: time of day.
    pub(crate) fn look<'a>(
        &mut self,
        profiles: impl Iterator<Item = &'a Watched>,
        now: Duration,
        wall: Timestamp,
        tuning: &Tuning,
    ) -> Found {
        let mut look = Look::default();
        let mut old = std::mem::take(&mut self.records);
        let before = old.clone();
        let mut old_seen = std::mem::take(&mut self.seen);
        let (mut gone, mut away) = (Vec::new(), Vec::new());
        for profile in profiles {
            let mut missing = Vec::new();
            let mut tell = None;
            for path in &profile.paths {
                let known = old
                    .iter()
                    .position(|r| r.profile == profile.id && r.path == *path)
                    .map(|at| old.swap_remove(at));
                let kind = match look.state(path) {
                    PathState::Present => continue,
                    PathState::Unknown => {
                        self.records.extend(known);
                        continue;
                    }
                    PathState::Missing(kind) => kind,
                };
                let key = (profile.id, path.clone());
                let first = match old_seen.remove(&key) {
                    Some((as_kind, first)) if as_kind == kind => first,
                    _ => now,
                };
                self.seen.insert(key, (kind, first));
                let mut record = known.unwrap_or_else(|| MissingRecord {
                    profile: profile.id,
                    path: path.clone(),
                    since: wall,
                    told: None,
                });
                // The clock was set back: count from now.
                record.since = record.since.min(wall);
                let sure = now.saturating_sub(first) >= tuning.missing_confirm;
                let long = Duration::try_from(wall.duration_since(record.since))
                    .is_ok_and(|away| away >= tuning.drive_away_told_after);
                if sure && record.told < Some(kind) && (kind == MissingKind::Gone || long) {
                    record.told = Some(kind);
                    tell = tell.max(Some(kind));
                }
                missing.push((kind, path.display().to_string()));
                self.records.push(record);
            }
            if let Some(kind) = tell {
                let partly = missing.len() < profile.paths.len();
                let saves = MissingSaves {
                    profile: profile.name.clone(),
                    paths: missing
                        .into_iter()
                        .filter(|(as_kind, _)| *as_kind == kind)
                        .map(|(_, path)| path)
                        .collect(),
                    partly,
                };
                match kind {
                    MissingKind::Gone => gone.push(saves),
                    MissingKind::DriveAway => away.push(saves),
                }
            }
        }
        let news = [(MissingKind::Gone, gone), (MissingKind::DriveAway, away)]
            .into_iter()
            .filter(|(_, saves)| !saves.is_empty())
            .collect();
        self.records.sort_by(|a, b| {
            (a.profile.to_string(), &a.path).cmp(&(b.profile.to_string(), &b.path))
        });
        Found {
            news,
            changed: self.records != before,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_and_its_drive_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let mut look = Look::default();
        assert_eq!(look.state(dir.path()), PathState::Present);
        assert_eq!(
            look.state(&dir.path().join("gone")),
            PathState::Missing(MissingKind::Gone)
        );
        assert!(any_missing(&[
            dir.path().to_path_buf(),
            dir.path().join("gone")
        ]));
        assert!(!any_missing(&[dir.path().to_path_buf()]));
    }

    #[cfg(windows)]
    #[test]
    fn a_letter_without_a_drive_is_a_drive_away() {
        // The highest free letter: this computer has no such drive.
        let Some(free) = ('D'..='Z')
            .rev()
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .find(|root| fs::metadata(root).is_err())
        else {
            return;
        };
        assert_eq!(root_of(&free.join("Saves")), Some(free.clone()));
        assert_eq!(
            Look::default().state(&free.join("Saves")),
            PathState::Missing(MissingKind::DriveAway)
        );
        assert_eq!(
            root_of(Path::new(r"\\server\games\saves")),
            Some(PathBuf::from(r"\\server\games\"))
        );
    }

    #[test]
    fn mount_points_are_known() {
        for (path, root) in [
            ("/run/media/me/USB/saves/a", Some("/run/media/me/USB")),
            ("/media/me/USB/saves", Some("/media/me/USB")),
            ("/mnt/games/saves", Some("/mnt/games")),
            ("/Volumes/USB/saves", Some("/Volumes/USB")),
            ("/home/me/saves", None),
            ("/mnt", None),
        ] {
            assert_eq!(
                mount_point(Path::new(path)),
                root.map(PathBuf::from),
                "{path}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_empty_mount_point_is_a_drive_away() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_there(dir.path()));
        fs::write(dir.path().join("a"), b"x").unwrap();
        assert!(is_there(dir.path()));
        assert!(!is_there(&dir.path().join("USB")));
    }
}
