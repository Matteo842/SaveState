//! What the Cloud panel does with the backup folder of this computer: the
//! local side of its table, several folders deleted in one job, and the
//! profiles of the folders that came down from another computer
//! (`cloud_utils/cloud_panel.py`, `profile_linking.py`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use ss_archive::{Handler, Manifest, is_backup_file_name};
use ss_cloud::link::{
    latest_backup_manifest, profile_has_local_save_paths, profile_matches_manifest,
};
use ss_cloud::{CancelToken, CloudError};
use ss_log::Work;
use ss_model::{FolderName, Profile, ProfileSet, SaveSource};
use ss_store::BACKUP_CONFIG_DIR_NAME;

use crate::cloud::{CloudFailure, CloudLinkTarget, without_folders};
use crate::cloud_compare::CloudComparedRow;
use crate::error::ServiceError;
use crate::events::{EventSink, JobKind, ServiceEvent};
use crate::library::read_favorites;
use crate::service::AppService;

/// A folder of the backup folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudLocalRow {
    pub folder: String,
    /// `Backup_*.zip` files.
    pub backups: usize,
    /// It has backups but no profile that could restore them here.
    pub needs_setup: bool,
}

/// A profile, to name the folders of this computer and of the cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudProfileRow {
    pub id: String,
    pub name: String,
    pub favorite: bool,
    /// The backup folder of the profile; of each member for a group.
    pub folders: Vec<String>,
    pub is_group: bool,
    /// Its saves are of a console game.
    pub emulator: bool,
}

/// The side of the table that needs no network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudLocalView {
    pub folders: Vec<CloudLocalRow>,
    pub profiles: Vec<CloudProfileRow>,
    /// Each folder of the two sides against the last listing of the cloud;
    /// `None` when there is none.
    pub compared: Option<Vec<CloudComparedRow>>,
}

/// The result of a deletion in the cloud.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudDeleteView {
    pub deleted: Vec<String>,
    pub failed: Vec<CloudFailure>,
    pub cancelled: bool,
}

/// What happened to the folders that were downloaded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAutoLinkView {
    /// Profiles that can now restore a downloaded folder.
    pub linked: Vec<String>,
    /// Folders the user must give a profile.
    pub needs_setup: Vec<String>,
}

/// A profile that can take a downloaded folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkCandidate {
    pub id: String,
    pub name: String,
    pub paths: Vec<String>,
    /// Its save location is not a list of paths and stays as it is.
    pub emulator: bool,
}

/// The dialog "Set Up Downloaded Backup".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudLinkInfo {
    pub folder: String,
    /// `Windows` or `Linux`, where the backup was made.
    pub platform: Option<String>,
    pub suggested_name: String,
    /// The save paths on that computer; empty = the backup does not tell.
    pub paths: Vec<String>,
    /// An emulator restores it in its own way: it needs the profile of
    /// that emulator, not plain paths.
    pub special: bool,
    pub candidates: Vec<LinkCandidate>,
    /// The candidate to propose.
    pub preferred: Option<String>,
}

/// Restored by an emulator handler, not by copying files.
fn is_special(manifest: &Manifest) -> bool {
    manifest
        .handler
        .as_deref()
        .is_some_and(|handler| handler != Handler::Generic.as_str())
        || manifest.extra.contains_key("emulator")
}

pub(crate) fn owner<'a>(profiles: &'a ProfileSet, folder: &str) -> Option<&'a Profile> {
    profiles.profiles.iter().find(|profile| {
        profile
            .as_saves()
            .is_some_and(|saves| saves.backup_folder.as_str() == folder)
    })
}

fn named<'a>(profiles: &'a ProfileSet, name: &str) -> Option<&'a Profile> {
    let name = name.to_lowercase();
    profiles
        .profiles
        .iter()
        .find(|profile| profile.as_saves().is_some() && profile.name.to_lowercase() == name)
}

pub(crate) fn count_backups(dir: &Path) -> usize {
    fs::read_dir(dir).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| {
                is_backup_file_name(&entry.file_name().to_string_lossy())
                    && entry.file_type().is_ok_and(|kind| kind.is_file())
            })
            .count()
    })
}

impl AppService {
    /// The local side of the table of the Cloud panel, compared with the
    /// last listing of the cloud. No network.
    pub fn cloud_local(&self) -> CloudLocalView {
        let ctx = self.context();
        let root = &ctx.settings.backup_base_dir;
        let favorites = read_favorites(&self.config_dir());
        let mut folders: Vec<CloudLocalRow> = fs::read_dir(root).map_or_default(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| {
                    name != BACKUP_CONFIG_DIR_NAME && FolderName::from_stored(name).is_some()
                })
                .map(|folder| {
                    let backups = count_backups(&root.join(&folder));
                    let ready = owner(&ctx.profiles, &folder)
                        .is_some_and(|profile| profile_has_local_save_paths(profile, root));
                    CloudLocalRow {
                        folder,
                        backups,
                        needs_setup: backups > 0 && !ready,
                    }
                })
                .collect()
        });
        folders.sort_by(|a, b| a.folder.cmp(&b.folder));
        let profiles = ctx
            .profiles
            .profiles
            .iter()
            .map(|profile| CloudProfileRow {
                id: profile.id.to_string(),
                name: profile.name.clone(),
                favorite: favorites.get(&profile.name).copied().unwrap_or(false),
                folders: match profile.as_saves() {
                    Some(saves) => vec![saves.backup_folder.as_str().to_owned()],
                    None => ctx
                        .profiles
                        .members_of(profile)
                        .into_iter()
                        .filter_map(Profile::as_saves)
                        .map(|saves| saves.backup_folder.as_str().to_owned())
                        .collect(),
                },
                is_group: profile.as_group().is_some(),
                emulator: profile
                    .as_saves()
                    .is_some_and(|saves| matches!(saves.source, SaveSource::Emulator(_))),
            })
            .collect();
        let compared = self.compare_with_cloud(&ctx, &folders);
        CloudLocalView {
            folders,
            profiles,
            compared,
        }
    }

    /// Deletes profile folders from the cloud, one after the other. One
    /// job at a time, like backups; `cancel` stops it between two folders.
    ///
    /// # Errors
    /// Busy, not configured, cannot connect. Problems with single folders
    /// are in the result.
    pub fn cloud_delete_folders(
        &self,
        folders: &[String],
        sink: &dyn EventSink,
    ) -> Result<CloudDeleteView, ServiceError> {
        let _job = self.start_job()?;
        let names = folders
            .iter()
            .map(|folder| {
                FolderName::from_stored(folder)
                    .ok_or_else(|| ServiceError::UnknownProfile(folder.clone()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let opened = self.open_cloud()?;
        let work = Work::start("deleting folders from the cloud");
        tracing::info!("The user deletes from the cloud: {}", folders.join(", "));
        let mut provider = self.connect_cloud(&opened.settings)?;
        let total = names.len() as u64;
        sink.emit(ServiceEvent::JobStarted {
            kind: JobKind::Cloud,
            profiles: folders.to_vec(),
            bytes: 0,
        });
        let cancel = CancelToken::from_flag(Arc::clone(self.cancel_arc()));
        let mut view = CloudDeleteView::default();
        // Until the end, what is in the cloud is not known.
        let mut before = None;
        self.listing_changed(|remote| {
            before = remote;
            None
        });
        let failure = |folder: &str, error: &CloudError| CloudFailure {
            folder: folder.to_owned(),
            file: None,
            code: error.code(),
            message: error.to_string(),
        };
        for (index, name) in names.iter().enumerate() {
            if cancel.is_cancelled() {
                view.cancelled = true;
                break;
            }
            sink.emit(ServiceEvent::JobProgress {
                kind: JobKind::Cloud,
                done: index as u64,
                total,
            });
            match provider.delete_folder(name) {
                Ok(()) => view.deleted.push(name.as_str().to_owned()),
                Err(error) => view.failed.push(failure(name.as_str(), &error)),
            }
        }
        // Git sends its commit here.
        if !view.deleted.is_empty()
            && let Err(error) =
                provider.finish(&format!("SaveState: remove {}", view.deleted.join(", ")))
        {
            view.failed.push(failure("", &error));
        }
        let known = before.filter(|_| view.failed.is_empty());
        let deleted: Vec<&str> = view.deleted.iter().map(String::as_str).collect();
        self.listing_changed(|_| without_folders(known, &deleted));
        sink.emit(ServiceEvent::JobFinished {
            kind: JobKind::Cloud,
        });
        crate::log::cloud_deleted(&view, &work);
        Ok(view)
    }

    /// Gives downloaded folders their profile without asking, when there
    /// is only one right answer: the profile of the folder, else the one
    /// with the name in the backup, else a new profile when the backup was
    /// made on the same system and its save paths exist here too.
    pub fn cloud_auto_link(&self, folders: &[String]) -> CloudAutoLinkView {
        let mut view = CloudAutoLinkView::default();
        for folder in folders {
            match self.auto_link(folder) {
                AutoLink::Ready => {}
                AutoLink::Linked(profile) => view.linked.push(profile),
                AutoLink::NeedsSetup => view.needs_setup.push(folder.clone()),
            }
        }
        if !view.linked.is_empty() {
            tracing::info!("Cloud: linked by themselves: {}", view.linked.join(", "));
        }
        if !view.needs_setup.is_empty() {
            tracing::info!(
                "Cloud: the user has to link: {}",
                view.needs_setup.join(", ")
            );
        }
        view
    }

    fn auto_link(&self, folder: &str) -> AutoLink {
        let ctx = self.context();
        let root = &ctx.settings.backup_base_dir;
        if FolderName::from_stored(folder).is_none() {
            return AutoLink::NeedsSetup;
        }
        let manifest = latest_backup_manifest(&root.join(folder));
        let owner = owner(&ctx.profiles, folder);
        if owner.is_some_and(|profile| {
            profile_has_local_save_paths(profile, root)
                && profile_matches_manifest(profile, manifest.as_ref())
        }) {
            return AutoLink::Ready;
        }
        let Some(manifest) = manifest.filter(|manifest| !is_special(manifest)) else {
            return AutoLink::NeedsSetup;
        };
        let Some(name) = manifest
            .profile_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            return AutoLink::NeedsSetup;
        };
        let (target, paths) = match owner.or_else(|| named(&ctx.profiles, name)) {
            Some(profile) if profile_matches_manifest(profile, Some(&manifest)) => {
                (CloudLinkTarget::Existing(profile.id.to_string()), None)
            }
            None if manifest.platform.as_deref() == Some(this_platform())
                && !manifest.paths.is_empty() =>
            {
                let paths = manifest.paths.iter().map(PathBuf::from).collect();
                (CloudLinkTarget::New(name.to_owned()), Some(paths))
            }
            Some(_) | None => return AutoLink::NeedsSetup,
        };
        match self.cloud_link(folder, &target, paths) {
            Ok(id) => AutoLink::Linked(self.profiles_by_id(&id).unwrap_or_else(|| name.to_owned())),
            Err(_) => AutoLink::NeedsSetup,
        }
    }

    fn profiles_by_id(&self, id: &str) -> Option<String> {
        self.context()
            .profiles
            .profiles
            .iter()
            .find(|profile| profile.id.to_string() == id)
            .map(|profile| profile.name.clone())
    }

    /// What the dialog "Set Up Downloaded Backup" shows for a folder of
    /// the backup folder.
    ///
    /// # Errors
    /// The name cannot be a folder.
    pub fn cloud_link_info(&self, folder: &str) -> Result<CloudLinkInfo, ServiceError> {
        let name = FolderName::from_stored(folder)
            .ok_or_else(|| ServiceError::UnknownProfile(folder.to_owned()))?;
        let ctx = self.context();
        let manifest = latest_backup_manifest(&ctx.settings.backup_base_dir.join(name.as_str()));
        let suggested_name = manifest
            .as_ref()
            .and_then(|m| m.profile_name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(folder)
            .to_owned();
        let mut candidates: Vec<LinkCandidate> = ctx
            .profiles
            .profiles
            .iter()
            .filter_map(|profile| {
                let saves = profile.as_saves()?;
                Some(LinkCandidate {
                    id: profile.id.to_string(),
                    name: profile.name.clone(),
                    paths: saves
                        .source
                        .paths()
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect(),
                    emulator: matches!(saves.source, SaveSource::Emulator(_)),
                })
            })
            .collect();
        candidates.sort_by_cached_key(|candidate| candidate.name.to_lowercase());
        let preferred = owner(&ctx.profiles, folder)
            .or_else(|| named(&ctx.profiles, &suggested_name))
            .map(|profile| profile.id.to_string());
        Ok(CloudLinkInfo {
            folder: folder.to_owned(),
            platform: manifest.as_ref().and_then(|m| m.platform.clone()),
            suggested_name,
            special: manifest.as_ref().is_some_and(is_special),
            paths: manifest.map_or_else(Vec::new, |m| m.paths),
            candidates,
            preferred,
        })
    }
}

enum AutoLink {
    /// The profile of the folder can already restore it.
    Ready,
    /// The name of the profile.
    Linked(String),
    NeedsSetup,
}

/// Python `platform.system()`, as the backups have it.
fn this_platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Darwin",
        _ => "Linux",
    }
}
