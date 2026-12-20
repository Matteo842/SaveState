//! Which profiles the scheduler watches, read from the profile list. The
//! keys and their meaning are the 3.x ones (`auto_backup` of each
//! profile); nothing new is stored.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ss_model::{AutoBackupMode, FolderName, ProfileId, ProfileSet};
use ss_platform::process::normalize_process_name;

/// One profile with automatic backup on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub id: ProfileId,
    pub name: String,
    pub folder: FolderName,
    /// `<backup folder>/<profile folder>`.
    pub profile_dir: PathBuf,
    pub mode: AutoBackupMode,
    /// The interval of the two interval modes.
    pub interval: Duration,
    /// Normalized names ([`normalize_process_name`]), each once.
    pub process_names: Vec<String>,
    /// Upload the new backup to the cloud.
    pub sync_online: bool,
    /// The save paths on disk (files or folders).
    pub paths: Vec<PathBuf>,
    /// Another profile uses the same backup folder (the profile file
    /// reports it as a problem): the newest backup there may be the other
    /// profile's, so it says nothing about this one.
    pub shared_folder: bool,
}

impl Watched {
    /// Same trigger: the timers and the process state can be kept on a
    /// reload (3.x kept them for every profile that stayed enabled, even
    /// when its mode changed).
    pub(crate) fn same_trigger(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self.paths == other.paths
            && self.process_names == other.process_names
            && self.profile_dir == other.profile_dir
    }
}

/// The profiles with automatic backup enabled, in list order. Groups have
/// no `auto_backup` of their own.
pub fn watched_profiles(profiles: &ProfileSet, backup_root: &Path) -> Vec<Watched> {
    // Compared without case, as Windows does (and as ss-model reports it).
    let folders: Vec<String> = profiles
        .profiles
        .iter()
        .filter_map(|p| p.as_saves())
        .map(|s| s.backup_folder.as_str().to_lowercase())
        .collect();
    let mut out = Vec::new();
    for profile in &profiles.profiles {
        let Some(saves) = profile.as_saves() else {
            continue;
        };
        let Some(auto) = saves.auto_backup.as_ref().filter(|auto| auto.enabled) else {
            continue;
        };
        let mut process_names: Vec<String> = Vec::new();
        for name in &auto.process_names {
            let name = normalize_process_name(name);
            if !name.is_empty() && !process_names.contains(&name) {
                process_names.push(name);
            }
        }
        out.push(Watched {
            id: profile.id,
            name: profile.name.clone(),
            folder: saves.backup_folder.clone(),
            profile_dir: backup_root.join(saves.backup_folder.as_str()),
            mode: auto.mode,
            interval: Duration::from_mins(u64::from(auto.interval_minutes.max(1))),
            process_names,
            sync_online: auto.sync_online,
            paths: saves.source.paths().into_iter().cloned().collect(),
            shared_folder: {
                let own = saves.backup_folder.as_str().to_lowercase();
                folders.iter().filter(|f| **f == own).count() > 1
            },
        });
    }
    out
}
