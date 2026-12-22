//! A backup folder downloaded from the cloud, bound to a profile of this
//! computer (3.x `cloud_utils/profile_linking.py`): either an existing
//! profile takes that folder as its backup folder, or a new profile is made
//! for it with a local save path.
//!
//! Pure functions over the profile list; `ss-service` saves the result.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use ss_archive::{
    MANIFEST_PATH, MAX_MANIFEST_BYTES, Manifest, is_inside, parse_manifest, physical_path,
};
use ss_model::{
    FolderName, Overrides, Profile, ProfileId, ProfileKind, ProfileSet, SaveProfile, SaveSource,
};

/// Who gets the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    Existing(ProfileId),
    New { name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRequest {
    /// The folder inside the backup folder (a [`FolderName`] is always one
    /// safe name, so `..` or `a\b` cannot get here).
    pub folder: FolderName,
    pub target: LinkTarget,
    /// New save paths; `None` keeps those of an existing profile. Required
    /// for a new profile.
    pub save_paths: Option<Vec<PathBuf>>,
}

/// Why a link is refused. Nothing is changed in that case. The 3.x text is
/// noted on each case; the GUI translates from the variant.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// "Enter a profile name."
    #[error("the profile name is empty")]
    EmptyName,
    /// "A profile with this name already exists."
    #[error("a profile named {0:?} already exists")]
    NameTaken(String),
    #[error("no profile with this id")]
    UnknownProfile,
    /// "The selected backup folder is outside the backup directory."
    #[error("the folder is outside the backup folder")]
    OutsideBackupFolder,
    /// "Download a backup for this game before linking it."
    #[error("the folder has no backup yet")]
    NoBackups,
    /// "This backup folder is already linked to '{0}'."
    #[error("the folder is already used by {0:?}")]
    FolderInUse(String),
    /// "A group cannot be linked to one backup folder."
    #[error("a group cannot be linked to one backup folder")]
    Group,
    /// "'{0}' already has backups in '{1}'. Move or merge those backups
    /// before linking this folder. Nothing was changed."
    #[error("{profile:?} already has backups in {folder:?}")]
    OldFolderHasBackups { profile: String, folder: String },
    /// "Choose existing local save files or folders outside the backup
    /// directory." / "This profile has no valid local Save Path."
    #[error("{0} is not a usable save path")]
    InvalidSavePath(PathBuf),
    #[error("a new profile needs a save path")]
    NoSavePath,
    /// New in 4.0: the save location of an emulator profile is not a plain
    /// path list (3.x wrote `paths` next to the emulator fields).
    #[error("the save location of an emulator profile cannot be replaced here")]
    EmulatorProfile,
}

impl LinkError {
    /// A stable code for the GUI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::EmptyName => "linkEmptyName",
            Self::NameTaken(_) => "linkNameTaken",
            Self::UnknownProfile => "linkUnknownProfile",
            Self::OutsideBackupFolder => "linkOutsideBackupFolder",
            Self::NoBackups => "linkNoBackups",
            Self::FolderInUse(_) => "linkFolderInUse",
            Self::Group => "linkGroup",
            Self::OldFolderHasBackups { .. } => "linkOldFolderHasBackups",
            Self::InvalidSavePath(_) => "linkInvalidSavePath",
            Self::NoSavePath => "linkNoSavePath",
            Self::EmulatorProfile => "linkEmulatorProfile",
        }
    }

    /// The names and paths of the sentence, in its order.
    pub fn details(&self) -> Vec<String> {
        match self {
            Self::NameTaken(name) | Self::FolderInUse(name) => vec![name.clone()],
            Self::OldFolderHasBackups { profile, folder } => {
                vec![profile.clone(), folder.clone()]
            }
            Self::InvalidSavePath(path) => vec![path.display().to_string()],
            _ => Vec::new(),
        }
    }
}

/// The profile list after the link. The input is not changed.
///
/// # Errors
/// See [`LinkError`].
pub fn link_profile(
    profiles: &ProfileSet,
    backup_root: &Path,
    request: &LinkRequest,
) -> Result<ProfileSet, LinkError> {
    let folder = &request.folder;
    let folder_dir = backup_root.join(folder.as_str());
    let root_real = physical_path(backup_root).map_err(|_| LinkError::OutsideBackupFolder)?;
    let folder_real = physical_path(&folder_dir).map_err(|_| LinkError::OutsideBackupFolder)?;
    if folder_real.parent() != Some(root_real.as_path()) {
        return Err(LinkError::OutsideBackupFolder);
    }
    if !has_zip(&folder_dir) {
        return Err(LinkError::NoBackups);
    }

    let target_id = match &request.target {
        LinkTarget::Existing(id) => Some(*id),
        LinkTarget::New { .. } => None,
    };
    for other in &profiles.profiles {
        if Some(other.id) == target_id {
            continue;
        }
        if let Some(saves) = other.as_saves()
            && saves.backup_folder.as_str().to_lowercase() == folder.as_str().to_lowercase()
        {
            return Err(LinkError::FolderInUse(other.name.clone()));
        }
    }

    let mut updated = profiles.clone();
    match &request.target {
        LinkTarget::Existing(id) => {
            let profile = updated
                .profiles
                .iter_mut()
                .find(|p| p.id == *id)
                .ok_or(LinkError::UnknownProfile)?;
            let name = profile.name.clone();
            let ProfileKind::Saves(saves) = &mut profile.kind else {
                return Err(LinkError::Group);
            };
            if saves.backup_folder != *folder {
                let old_dir = backup_root.join(saves.backup_folder.as_str());
                let has_files = fs::read_dir(&old_dir).is_ok_and(|mut e| e.next().is_some());
                if has_files {
                    return Err(LinkError::OldFolderHasBackups {
                        profile: name,
                        folder: saves.backup_folder.as_str().to_owned(),
                    });
                }
            }
            if let Some(paths) = &request.save_paths {
                let SaveSource::Files { paths: current } = &mut saves.source else {
                    return Err(LinkError::EmulatorProfile);
                };
                *current = valid_paths(paths, backup_root)?;
            } else if let SaveSource::Files { paths } = &saves.source {
                if paths.is_empty() {
                    return Err(LinkError::NoSavePath);
                }
                for path in paths {
                    if !is_valid_save_path(path, backup_root) {
                        return Err(LinkError::InvalidSavePath(path.clone()));
                    }
                }
            }
            saves.backup_folder = folder.clone();
        }
        LinkTarget::New { name } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(LinkError::EmptyName);
            }
            if profiles
                .profiles
                .iter()
                .any(|p| p.name.to_lowercase() == name.to_lowercase())
            {
                return Err(LinkError::NameTaken(name.to_owned()));
            }
            let paths = request.save_paths.as_ref().ok_or(LinkError::NoSavePath)?;
            let paths = valid_paths(paths, backup_root)?;
            updated.profiles.push(Profile {
                id: ProfileId::random(),
                name: name.to_owned(),
                kind: ProfileKind::Saves(SaveProfile {
                    backup_folder: folder.clone(),
                    source: SaveSource::Files { paths },
                    overrides: Overrides::default(),
                    auto_backup: None,
                }),
                extra: serde_json::Map::new(),
            });
        }
    }
    Ok(updated)
}

/// At least one `.zip` file in the folder (3.x checks `*.zip`).
fn has_zip(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .to_lowercase()
                .ends_with(".zip")
                && entry.file_type().is_ok_and(|t| t.is_file())
        })
    })
}

fn valid_paths(paths: &[PathBuf], backup_root: &Path) -> Result<Vec<PathBuf>, LinkError> {
    if paths.is_empty() {
        return Err(LinkError::NoSavePath);
    }
    paths
        .iter()
        .map(|path| {
            let clean: PathBuf = path.components().collect();
            if is_valid_save_path(&clean, backup_root) {
                Ok(clean)
            } else {
                Err(LinkError::InvalidSavePath(path.clone()))
            }
        })
        .collect()
}

/// 3.x `_valid_save_path`: exists, is not a drive root, is not the backup
/// folder, inside it, or a folder that contains it.
pub fn is_valid_save_path(path: &Path, backup_root: &Path) -> bool {
    if path.as_os_str().is_empty() || !path.exists() {
        return false;
    }
    let Ok(target) = physical_path(path) else {
        return false;
    };
    if target
        .components()
        .all(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
    {
        return false;
    }
    match physical_path(backup_root) {
        Ok(root) => !is_inside(&target, &root) && !is_inside(&root, &target),
        Err(_) => true,
    }
}

/// 3.x `profile_has_local_save_paths`: a profile can receive a downloaded
/// folder without asking for a path.
pub fn profile_has_local_save_paths(profile: &Profile, backup_root: &Path) -> bool {
    match profile.as_saves().map(|s| &s.source) {
        Some(SaveSource::Files { paths }) => {
            !paths.is_empty() && paths.iter().all(|p| is_valid_save_path(p, backup_root))
        }
        Some(SaveSource::Emulator(_)) => true,
        None => false,
    }
}

/// The manifest of the newest backup of a folder (newest by name, like
/// 3.x `latest_backup_manifest`), read without unpacking the saves.
pub fn latest_backup_manifest(folder_dir: &Path) -> Option<Manifest> {
    let newest = fs::read_dir(folder_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.to_lowercase().ends_with(".zip"))
        .max()?;
    let file = File::open(folder_dir.join(newest)).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let entry = zip.by_name(MANIFEST_PATH).ok()?;
    if entry.size() > MAX_MANIFEST_BYTES {
        return None;
    }
    let mut text = String::new();
    entry
        .take(MAX_MANIFEST_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    parse_manifest(&text).ok()
}

/// The profile has as many save paths as the backup. A backup without a
/// manifest, or of an emulator handler (no paths), always matches.
///
/// 3.x `profile_matches_manifest_shape` also compared `multiple_paths`, but
/// every backup of a profile with its paths in a list says `true` there, one
/// path or many (4.0 always writes it): a backup with one path never matched
/// its own profile (test `differs_from_3x_the_number_of_paths_decides`).
pub fn profile_matches_manifest(profile: &Profile, manifest: Option<&Manifest>) -> bool {
    let Some(saves) = profile.as_saves() else {
        return false;
    };
    manifest.is_none_or(|manifest| {
        manifest.paths.is_empty() || saves.source.paths().len() == manifest.paths.len()
    })
}

#[cfg(test)]
mod tests;
