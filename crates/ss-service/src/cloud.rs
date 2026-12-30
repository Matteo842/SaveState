//! Cloud commands: the settings of `cloud_settings.json` (passwords in the
//! system keychain), the list of profile folders in the cloud, sync up and
//! down, delete, and linking a downloaded folder to a profile.
//!
//! Every write on this computer is checked against the sandbox (the
//! configuration folder, the backup folder, a network folder or Git working
//! tree that is a local path). With a sandbox the system keychain is never
//! used: passwords live in memory for the run.

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use ss_cloud::google::GoogleSetup;
use ss_cloud::google::login::{GoogleLogin, LoginPages, PasteHandle};
use ss_cloud::link::{LinkRequest, LinkTarget, link_profile};
use ss_cloud::sync::{
    Action, Direction, ExecuteOptions, LocalFolder, StorageLimit, SyncPlan, SyncPolicy, SyncReport,
    SyncSelection, execute, local_folder, plan, sync_folders,
};
use ss_cloud::{
    CLOUD_SETTINGS_FILE_NAME, CancelToken, CloudError, CloudSettings, KeychainSecretStore,
    LoadedCloudSettings, MemorySecretStore, OpenedCloudSettings, Progress, ProviderKind,
    RemoteFolder, Secret, SecretKey, SecretStore, StorageProvider, is_transfer_file,
    open_cloud_settings, open_provider, provider_config_with, read_cloud_settings,
    save_cloud_settings, write_cloud_settings,
};
use ss_log::{Work, count, size};
use ss_model::{FolderName, ProfileId, ProfileSet};
use ss_store::BACKUP_CONFIG_DIR_NAME;

use crate::cloud_panel::count_backups;
use crate::cloud_setup::sandbox_google;
use crate::error::ServiceError;
use crate::events::{EventSink, JobKind, PROGRESS_EVERY, ServiceEvent};
use crate::guard::check;
use crate::log_games::some_names;
use crate::service::{AppService, JobGuard};

/// The cloud settings as the GUI shows them: never a password, only
/// whether one is stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // independent yes/no facts for the GUI
pub struct CloudStatusView {
    /// The `active_provider` value (`"webdav"`, `"ftp"`, ...).
    pub active_provider: String,
    /// The active provider has what it needs to connect.
    pub configured: bool,
    pub smb_path: String,
    pub smb_username: String,
    pub ftp_host: String,
    pub ftp_port: u16,
    pub ftp_username: String,
    pub ftp_base_path: String,
    pub ftp_use_tls: bool,
    /// `None`: a 3.x file, the certificate is not checked.
    pub ftp_verify_ssl: Option<bool>,
    pub webdav_url: String,
    pub webdav_username: String,
    pub git_repo_path: String,
    /// Without `user:password@`.
    pub git_remote_url: String,
    pub git_branch: String,
    pub romm_url: String,
    /// Backup folders linked to a game of `RomM`.
    pub romm_links: usize,
    /// `(provider, stored)` for the providers with a password.
    pub passwords: Vec<(String, bool)>,
    /// This build can use Google Drive (it has the Google client).
    pub google_drive_available: bool,
    /// A Google sign-in is stored in the keychain. False on the first 4.0
    /// start after 3.x: the 3.x token file is never read, so the user signs
    /// in once more.
    pub google_drive_signed_in: bool,
    pub sync_all_profiles: bool,
    pub max_cloud_backups: Option<u32>,
    pub max_cloud_storage_bytes: Option<u64>,
    pub bandwidth_bytes_per_second: Option<u64>,
    /// Keys whose value could not be used (defaults were used).
    pub invalid_keys: Vec<String>,
    /// The broken file was copied here and defaults were used.
    pub corrupt_copy: Option<String>,
    /// What opening the file moved to the keychain (a 3.x file with
    /// passwords in clear).
    pub migrated_passwords: Vec<String>,
    /// Passwords removed from the file that the keychain refused: they
    /// must be typed again.
    pub lost_passwords: Vec<String>,
}

/// A profile folder in the cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudFolderRow {
    pub name: String,
    /// `Backup_*.zip` files.
    pub backups: usize,
    /// All files.
    pub size: u64,
    /// The newest backup name.
    pub newest: Option<String>,
    /// The profile whose backup folder this is.
    pub profile: Option<String>,
    /// False when the name cannot be a folder on this computer.
    pub usable: bool,
}

/// Whether "Sync backups online" of a profile can work with the cloud
/// settings as they are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineSyncView {
    pub available: bool,
    /// The `active_provider` value.
    pub provider: String,
    /// What is missing, as an error code (`cloudNotConfigured`,
    /// `cloudLoginNeeded`, `cloudMissingPassword`, ...).
    pub code: Option<&'static str>,
}

/// Which way a sync goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloudDirection {
    Upload,
    /// Only the newest backup of each folder.
    UploadLatest,
    Download,
}

/// One file the sync could not move or delete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudFailure {
    pub folder: String,
    pub file: Option<String>,
    pub code: &'static str,
    pub message: String,
}

/// Why a folder without a game in `RomM` was left out of a sync of all.
pub(crate) const NOT_LINKED: &str = "notLinked";

/// The result of a sync.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSyncView {
    /// `folder/file`.
    pub uploaded: Vec<String>,
    pub downloaded: Vec<String>,
    /// Old backups removed from the cloud (rotation).
    pub deleted: Vec<String>,
    pub failed: Vec<CloudFailure>,
    /// Not done, with the reason (`rotatedAway`, `storageLimit`,
    /// `unsafeName`, `locksUnreadable`, `notLinked`).
    pub skipped: Vec<(String, &'static str)>,
    /// Already the same on both sides.
    pub unchanged: usize,
    pub cancelled: bool,
}

/// Linking a folder of the backup folder to a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudLinkTarget {
    /// This profile (its id) uses the folder from now on.
    Existing(String),
    /// A new profile with this name.
    New(String),
}

impl AppService {
    /// Uses `store` for the cloud passwords instead of the system keychain
    /// (tests, or a front end with its own store).
    #[must_use]
    pub fn with_secret_store(self, store: Arc<dyn SecretStore>) -> Self {
        *self.secrets.lock().unwrap_or_else(PoisonError::into_inner) = Some(store);
        self
    }

    /// Uses another Google (a local fake server in tests, its client).
    #[must_use]
    pub fn with_google_setup(self, setup: GoogleSetup) -> Self {
        *self.google.lock().unwrap_or_else(PoisonError::into_inner) = Some(setup);
        self
    }

    pub(crate) fn google_setup(&self) -> GoogleSetup {
        self.google
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .or_else(|| sandbox_google(self.sandbox()?.root()))
            .unwrap_or_default()
    }

    /// Whether a Google refresh token is stored for this build's client.
    pub(crate) fn google_signed_in(&self, google: &GoogleSetup) -> Result<bool, ServiceError> {
        let Some(client) = google.client.as_ref() else {
            return Ok(false);
        };
        let secrets = self.secret_store()?;
        Ok(secrets
            .get(&SecretKey::google_drive(&client.client_id))
            .ok()
            .flatten()
            .is_some())
    }

    pub(crate) fn secret_store(&self) -> Result<Arc<dyn SecretStore>, ServiceError> {
        let mut slot = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(store) = slot.as_ref() {
            return Ok(Arc::clone(store));
        }
        let store: Arc<dyn SecretStore> = if self.sandbox().is_some() {
            Arc::new(MemorySecretStore::new())
        } else {
            Arc::new(KeychainSecretStore::open().map_err(ss_cloud::CloudError::from)?)
        };
        *slot = Some(Arc::clone(&store));
        Ok(store)
    }

    /// The configuration folder and the `.savestate` mirror, both checked.
    fn cloud_dirs(&self) -> Result<(PathBuf, PathBuf), ServiceError> {
        let store = self.store();
        let config_dir = store.location().dir.clone();
        let mirror = store
            .settings()
            .backup_base_dir
            .join(BACKUP_CONFIG_DIR_NAME);
        self.before_change(&store)?;
        drop(store);
        check(self.sandbox(), &mirror)?;
        Ok((config_dir, mirror))
    }

    /// Opens `cloud_settings.json`, migrating clear passwords.
    pub(crate) fn open_cloud(&self) -> Result<OpenedCloudSettings, ServiceError> {
        let (config_dir, mirror) = self.cloud_dirs()?;
        let secrets = self.secret_store()?;
        Ok(open_cloud_settings(
            &config_dir,
            Some(&mirror),
            secrets.as_ref(),
            &ZonedDateTime::now(),
        )?)
    }

    /// The cloud settings, without passwords.
    ///
    /// # Errors
    /// Outside the sandbox, the file or the keychain cannot be read.
    pub fn cloud_status(&self) -> Result<CloudStatusView, ServiceError> {
        let opened = self.open_cloud()?;
        let secrets = self.secret_store()?;
        let mut passwords = Vec::new();
        for kind in [
            ProviderKind::Ftp,
            ProviderKind::WebDav,
            ProviderKind::Smb,
            ProviderKind::Romm,
        ] {
            if let Some(key) = opened.settings.secret_key(kind) {
                passwords.push((
                    kind.as_str().to_owned(),
                    secrets.get(&key).ok().flatten().is_some(),
                ));
            }
        }
        let s = &opened.settings;
        let (migrated, lost) = opened
            .migration
            .as_ref()
            .map_or_else(Default::default, |m| {
                (
                    m.moved.iter().map(|k| k.json_key().to_owned()).collect(),
                    m.not_saved
                        .iter()
                        .map(|(k, _)| k.json_key().to_owned())
                        .collect(),
                )
            });
        let google = self.google_setup();
        let signed_in = self.google_signed_in(&google)?;
        Ok(CloudStatusView {
            active_provider: s.active_provider.clone(),
            configured: match s.provider() {
                Some(ProviderKind::GoogleDrive) => signed_in,
                Some(kind) => s.is_configured(kind),
                None => false,
            },
            smb_path: s.smb.path.clone(),
            smb_username: s.smb.username.clone(),
            ftp_host: s.ftp.host.clone(),
            ftp_port: s.ftp.port,
            ftp_username: s.ftp.username.clone(),
            ftp_base_path: s.ftp.base_path.clone(),
            ftp_use_tls: s.ftp.use_tls,
            ftp_verify_ssl: s.ftp.verify_ssl,
            webdav_url: ss_cloud::redact_url(&s.webdav.url),
            webdav_username: s.webdav.username.clone(),
            git_repo_path: s.git.repo_path.clone(),
            git_remote_url: ss_cloud::redact_url(&s.git.remote_url),
            git_branch: s.git.branch.clone(),
            romm_url: ss_cloud::redact_url(&s.romm.url),
            romm_links: s.romm.links.len(),
            passwords,
            google_drive_available: google.client.is_some(),
            google_drive_signed_in: signed_in,
            sync_all_profiles: s.sync_all_profiles,
            max_cloud_backups: s.max_cloud_backups(),
            max_cloud_storage_bytes: s.max_cloud_storage_bytes(),
            bandwidth_bytes_per_second: s.bandwidth_limit(),
            invalid_keys: opened.invalid.clone(),
            corrupt_copy: opened
                .corrupt_copy
                .as_ref()
                .map(|p| p.display().to_string()),
            migrated_passwords: migrated,
            lost_passwords: lost,
        })
    }

    /// Reads `cloud_settings.json` and changes nothing: a 3.x file with
    /// passwords in clear is not migrated here.
    pub(crate) fn read_cloud(&self) -> Result<LoadedCloudSettings, ServiceError> {
        let path = self.config_dir().join(CLOUD_SETTINGS_FILE_NAME);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => "{}".to_owned(),
            Err(source) => return Err(ServiceError::Io { path, source }),
        };
        Ok(read_cloud_settings(&text)?)
    }

    /// Whether an automatic backup could be uploaded: the active provider
    /// has its address and its password or sign-in. Only reads: a 3.x file
    /// with passwords in clear is not migrated here.
    ///
    /// 3.x also asked for an open connection and for an answer from two
    /// public internet servers, so the box could not be ticked while
    /// offline, nor with a network folder at home. 4.0 connects for each
    /// upload and tries again later when there is no network (test
    /// `differs_from_3x_online_sync_needs_settings_not_a_connection`).
    ///
    /// # Errors
    /// The settings file cannot be read (a missing one means nothing is
    /// set up).
    pub fn online_sync(&self) -> Result<OnlineSyncView, ServiceError> {
        let loaded = self.read_cloud()?;
        let provider = loaded.settings.active_provider.clone();
        let problem = match loaded.settings.provider() {
            None => Some("cloudNotConfigured"),
            Some(kind) => provider_config_with(
                &loaded.settings,
                kind,
                self.secret_store()?.as_ref(),
                &self.google_setup(),
            )
            .err()
            .map(|error| error.code())
            // Still in clear in the 3.x file: the first cloud use moves it.
            .filter(|code| *code != "cloudMissingPassword" || loaded.clear_secrets.is_empty()),
        };
        Ok(OnlineSyncView {
            available: problem.is_none(),
            provider,
            code: problem,
        })
    }

    /// Changes the cloud settings and saves them (the mirror too).
    ///
    /// # Errors
    /// Outside the sandbox, the file cannot be written.
    pub fn update_cloud_settings(
        &self,
        change: impl FnOnce(&mut CloudSettings),
    ) -> Result<CloudStatusView, ServiceError> {
        let mut opened = self.open_cloud()?;
        let before = write_cloud_settings(&opened.settings);
        let romm = opened.settings.romm.clone();
        change(&mut opened.settings);
        opened.settings.romm.drop_foreign_links(&romm);
        let (config_dir, mirror) = self.cloud_dirs()?;
        save_cloud_settings(
            &config_dir,
            Some(&mirror),
            &opened.settings,
            &ZonedDateTime::now(),
        )?;
        crate::log::cloud_changes(&before, &write_cloud_settings(&opened.settings));
        self.cloud_status()
    }

    /// Stores (or with `None` removes) the password of `kind` in the
    /// keychain, under the server and user now in the settings.
    ///
    /// # Errors
    /// The provider has no password (Git, Google Drive), the keychain
    /// refused.
    pub fn set_cloud_password(
        &self,
        kind: ProviderKind,
        password: Option<&Secret>,
    ) -> Result<(), ServiceError> {
        let opened = self.open_cloud()?;
        let key = opened
            .settings
            .secret_key(kind)
            .ok_or(ServiceError::InvalidValue("cloud password"))?;
        let secrets = self.secret_store()?;
        match password {
            Some(secret) => secrets.set(&key, secret),
            None => secrets.delete(&key),
        }
        .map_err(ss_cloud::CloudError::from)?;
        tracing::info!(
            "Cloud: password of {kind} {} the keychain of the system",
            if password.is_some() {
                "saved in"
            } else {
                "removed from"
            }
        );
        Ok(())
    }

    /// Signs in to Google Drive in the browser and makes it the active
    /// provider. `show` gets the address to open (the caller opens the
    /// browser and shows the address too) and a handle to pass the address
    /// the browser ended on, when it cannot reach this computer's loopback
    /// address. Waits at most `timeout`; [`AppService::cancel`] stops it.
    /// The refresh token goes to the keychain (with a sandbox: to memory).
    /// The browser shows English pages: see
    /// [`AppService::cloud_google_login_with`].
    ///
    /// # Errors
    /// Busy, no Google client in this build, the sign-in failed or was
    /// cancelled, the keychain refused the token.
    pub fn cloud_google_login(
        &self,
        show: &mut dyn FnMut(&str, PasteHandle),
        timeout: Duration,
    ) -> Result<CloudStatusView, ServiceError> {
        self.cloud_google_login_with(LoginPages::default(), show, timeout)
    }

    /// [`AppService::cloud_google_login`] with the words of the pages the
    /// browser shows at the end.
    ///
    /// # Errors
    /// As [`AppService::cloud_google_login`].
    pub fn cloud_google_login_with(
        &self,
        pages: LoginPages,
        show: &mut dyn FnMut(&str, PasteHandle),
        timeout: Duration,
    ) -> Result<CloudStatusView, ServiceError> {
        let job = self.start_job()?;
        let google = self.google_setup();
        let work = Work::start("Google sign-in, the user answers in the browser");
        let client_id = google.client()?.client_id.clone();
        tracing::info!("Google sign-in starts in the browser");
        let login = GoogleLogin::start(&google)?.with_pages(pages);
        show(login.auth_url(), login.paste_handle());
        let cancel = CancelToken::from_flag(Arc::clone(self.cancel_arc()));
        let tokens = login.wait(&cancel, timeout)?;
        self.secret_store()?
            .set(&SecretKey::google_drive(&client_id), &tokens.refresh_token)
            .map_err(ss_cloud::CloudError::from)?;
        tracing::info!("Google sign-in done in {}", work.took());
        drop(work);
        drop(job);
        self.update_cloud_settings(|settings| {
            ProviderKind::GoogleDrive
                .as_str()
                .clone_into(&mut settings.active_provider);
        })
    }

    /// Forgets the Google sign-in (3.x "Logout": the token is deleted).
    /// The grant is not revoked at Google: 3.x on this computer may still
    /// use it. Returns whether a sign-in was stored. A build without a
    /// Google client never signed in: nothing to forget, not an error.
    ///
    /// # Errors
    /// The keychain failed.
    pub fn cloud_google_logout(&self) -> Result<bool, ServiceError> {
        let google = self.google_setup();
        let Ok(client) = google.client() else {
            return Ok(false);
        };
        let key = SecretKey::google_drive(&client.client_id);
        let secrets = self.secret_store()?;
        let stored = secrets
            .get(&key)
            .map_err(ss_cloud::CloudError::from)?
            .is_some();
        secrets.delete(&key).map_err(ss_cloud::CloudError::from)?;
        tracing::info!("Google sign-out");
        Ok(stored)
    }

    /// The active provider, connected. Local folders it writes into are
    /// checked against the sandbox first.
    pub(crate) fn connect_cloud(
        &self,
        settings: &CloudSettings,
    ) -> Result<Box<dyn StorageProvider>, ServiceError> {
        let kind = settings
            .provider()
            .ok_or(ServiceError::InvalidValue("active_provider"))?;
        let secrets = self.secret_store()?;
        let config = provider_config_with(settings, kind, secrets.as_ref(), &self.google_setup())?;
        if let Some(folder) = config.local_folder() {
            check(self.sandbox(), &folder)?;
        }
        let work = Work::start(format!("connecting to {kind}"));
        let mut provider = open_provider(config);
        provider.connect()?;
        tracing::info!("Cloud: connected to {kind} in {}", work.took());
        Ok(provider)
    }

    /// Git works in a folder of this computer: looking at it while a sync
    /// changes it would fail or see half of it, so for Git also a look is
    /// a job. The other providers can be read at any time.
    pub(crate) fn git_job(
        &self,
        settings: &CloudSettings,
    ) -> Result<Option<JobGuard<'_>>, ServiceError> {
        if settings.provider() == Some(ProviderKind::Git) {
            self.start_job().map(Some)
        } else {
            Ok(None)
        }
    }

    /// The profile folders in the cloud.
    ///
    /// # Errors
    /// Not configured, cannot connect, the listing failed; for Git, busy.
    pub fn cloud_folders(&self) -> Result<Vec<CloudFolderRow>, ServiceError> {
        let opened = self.open_cloud()?;
        let _job = self.git_job(&opened.settings)?;
        let work = Work::start("reading the list of the cloud");
        let changes = self.listing_changes();
        let listed = self
            .connect_cloud(&opened.settings)
            .and_then(|mut provider| Ok(provider.list()?));
        let remote = match listed {
            Ok(remote) => remote,
            Err(error) => {
                // The last listing is no proof any more.
                self.listing_changed(|_| None);
                return Err(error);
            }
        };
        self.keep_listing(changes, &remote);
        tracing::info!(
            "Cloud: {} listed in {}",
            count(remote.len(), "folder"),
            work.took()
        );
        let ctx = self.context();
        let root = &ctx.settings.backup_base_dir;
        let (here, cloud_only): (Vec<&str>, Vec<&str>) = remote
            .iter()
            .map(|folder| folder.name.as_str())
            .partition(|name| {
                FolderName::from_stored(name).is_some() && count_backups(&root.join(name)) > 0
            });
        for (names, place) in [
            (cloud_only, "only in the cloud"),
            (here, "also on this computer"),
        ] {
            if !names.is_empty() {
                tracing::info!(
                    "Cloud: {} {place}: {}",
                    count(names.len(), "folder"),
                    names.join(", ")
                );
            }
        }
        Ok(remote
            .iter()
            .map(|folder| {
                let backups: Vec<&str> = folder
                    .files
                    .iter()
                    .map(|f| f.name.as_str())
                    .filter(|name| is_transfer_file(name))
                    .collect();
                let profile = ctx.profiles.profiles.iter().find_map(|p| {
                    p.as_saves()
                        .filter(|s| s.backup_folder.as_str() == folder.name)
                        .map(|_| p.name.clone())
                });
                CloudFolderRow {
                    name: folder.name.clone(),
                    backups: backups.len(),
                    size: folder.size(),
                    newest: backups.iter().max().map(|n| (*n).to_owned()),
                    profile,
                    usable: FolderName::from_stored(&folder.name).is_some(),
                }
            })
            .collect())
    }

    /// Syncs with the cloud. `folders`: the backup folders to sync; `None`
    /// = upload the profiles "Sync all profiles" selects, or download every
    /// folder of the cloud. One job at a time, like backups; `cancel` stops
    /// it.
    ///
    /// # Errors
    /// Busy, not configured, cannot connect, the backup folder is outside
    /// the sandbox. Problems with single files are in the result.
    #[allow(clippy::too_many_lines)] // One round: plan, folders, end.
    pub fn cloud_sync(
        &self,
        direction: CloudDirection,
        folders: Option<&[String]>,
        sink: &dyn EventSink,
    ) -> Result<CloudSyncView, ServiceError> {
        let _job = self.start_job()?;
        let work = Work::start("cloud sync");
        let ctx = self.context();
        let backup_root = ctx.settings.backup_base_dir.clone();
        check(self.sandbox(), &backup_root)?;
        let opened = self.open_cloud()?;
        let settings = &opened.settings;
        let mut provider = self.connect_cloud(settings)?;
        let remote = provider.list()?;
        let time_zone = TimeZone::system();

        let profile_of = |folder: &FolderName| {
            ctx.profiles.profiles.iter().find_map(|p| {
                p.as_saves()
                    .filter(|s| &s.backup_folder == folder)
                    .map(|_| p.name.clone())
            })
        };
        let chosen = chosen_folders(
            &ctx.profiles,
            &remote,
            direction,
            folders,
            settings.sync_all_profiles,
        )?;
        // RomM: a folder without a game has no place there. Asked for by
        // name it is a problem to tell, in "all the profiles" it is not.
        let (chosen, homeless): (Vec<_>, Vec<_>) = if direction == CloudDirection::Download {
            (chosen, Vec::new())
        } else {
            chosen
                .into_iter()
                .partition(|folder| provider.accepts(folder))
        };
        if folders.is_some()
            && chosen.is_empty()
            && let Some(first) = homeless.first()
        {
            return Err(CloudError::NotLinked(first.as_str().to_owned()).into());
        }
        let mut local: Vec<LocalFolder> = Vec::new();
        for folder in &chosen {
            let name = profile_of(folder);
            local.push(
                local_folder(
                    &backup_root,
                    folder,
                    name.as_deref(),
                    &ctx.locked,
                    &time_zone,
                )
                .map_err(|source| ServiceError::Io {
                    path: backup_root.join(folder.as_str()),
                    source,
                })?,
            );
        }
        let remote_chosen: Vec<_> = remote
            .iter()
            .filter(|r| {
                folders.is_none() && direction == CloudDirection::Download
                    || chosen.iter().any(|c| c.as_str() == r.name)
            })
            .cloned()
            .collect();
        let policy = sync_policy(settings, direction, &remote, time_zone);
        let planned = plan(&local, &remote_chosen, &policy);
        let total_bytes = planned.upload_bytes() + planned.download_bytes();
        sink.emit(ServiceEvent::JobStarted {
            kind: JobKind::Cloud,
            profiles: chosen.iter().map(|f| f.as_str().to_owned()).collect(),
            bytes: total_bytes,
        });
        tracing::info!(
            "Cloud sync starts ({}): {} to compare, {} to move: {}",
            match direction {
                CloudDirection::Upload => "upload",
                CloudDirection::UploadLatest => "upload of the newest backups",
                CloudDirection::Download => "download",
            },
            count(chosen.len(), "folder"),
            size(total_bytes),
            some_names(chosen.iter().map(FolderName::as_str))
        );
        let message = match direction {
            CloudDirection::Download => "SaveState: download".to_owned(),
            _ => sync_commit_message(
                &planned
                    .actions
                    .iter()
                    .map(|action| action.folder().as_str())
                    .collect::<Vec<_>>(),
            ),
        };
        let mut progress = SinkProgress {
            sink,
            done_before: 0,
            current: 0,
            total: total_bytes,
            last: None,
        };
        let cancel = CancelToken::from_flag(Arc::clone(self.cancel_arc()));
        let report = execute(
            provider.as_mut(),
            &planned,
            &ExecuteOptions {
                backup_root: &backup_root,
                bytes_per_second: settings.bandwidth_limit(),
                commit_message: &message,
            },
            &mut progress,
            &cancel,
        );
        self.listing_changed(|_| report.listing_after(remote));
        sink.emit(ServiceEvent::JobFinished {
            kind: JobKind::Cloud,
        });

        let mut view = sync_view(&planned, &report);
        for folder in homeless {
            let folder = folder.as_str().to_owned();
            if folders.is_some() {
                let error = CloudError::NotLinked(folder.clone());
                view.failed.push(CloudFailure {
                    folder,
                    file: None,
                    code: error.code(),
                    message: error.to_string(),
                });
            } else {
                view.skipped.push((folder, NOT_LINKED));
            }
        }
        crate::log::cloud_done(&view, &work);
        Ok(view)
    }

    /// Deletes a profile folder from the cloud with all its backups.
    ///
    /// # Errors
    /// Busy, not configured, cannot connect, the folder is not there.
    pub fn cloud_delete_folder(&self, folder: &str) -> Result<(), ServiceError> {
        let _job = self.start_job()?;
        let name = FolderName::from_stored(folder)
            .ok_or_else(|| ServiceError::UnknownProfile(folder.to_owned()))?;
        let opened = self.open_cloud()?;
        let mut provider = self.connect_cloud(&opened.settings)?;
        // Until the end, what is in the cloud is not known.
        let mut before = None;
        self.listing_changed(|remote| {
            before = remote;
            None
        });
        provider.delete_folder(&name)?;
        provider.finish(&format!("SaveState: remove {folder}"))?;
        self.listing_changed(|_| without_folders(before, &[name.as_str()]));
        tracing::info!("Deleted from the cloud: {folder}");
        Ok(())
    }

    /// Binds a folder of the backup folder (typically just downloaded) to a
    /// profile: an existing one, or a new one (3.x `profile_linking.py`).
    /// Returns the profile id.
    ///
    /// # Errors
    /// See [`ss_cloud::link::LinkError`]; outside the sandbox; the
    /// profiles cannot be saved.
    pub fn cloud_link(
        &self,
        folder: &str,
        target: &CloudLinkTarget,
        save_paths: Option<Vec<PathBuf>>,
    ) -> Result<String, ServiceError> {
        let folder = FolderName::from_stored(folder)
            .ok_or_else(|| ServiceError::UnknownProfile(folder.to_owned()))?;
        let target = match target {
            CloudLinkTarget::Existing(id) => LinkTarget::Existing(
                ProfileId::parse(id).ok_or_else(|| ServiceError::UnknownProfile(id.clone()))?,
            ),
            CloudLinkTarget::New(name) => LinkTarget::New { name: name.clone() },
        };
        let request = LinkRequest {
            folder,
            target,
            save_paths,
        };
        let mut store = self.store();
        let backup_root = store.settings().backup_base_dir.clone();
        self.before_change(&store)?;
        // Checked once before saving, so a refused link writes nothing.
        link_profile(store.profiles(), &backup_root, &request)?;
        let mut result = Ok(());
        store.update_profiles(&ZonedDateTime::now(), |profiles| {
            match link_profile(profiles, &backup_root, &request) {
                Ok(updated) => *profiles = updated,
                Err(error) => result = Err(error),
            }
        })?;
        result?;
        tracing::info!("Cloud: the folder '{}' is linked", request.folder.as_str());
        let id = linked_id(store.profiles(), &request).ok_or(ServiceError::InvalidValue("link"))?;
        Ok(id.to_string())
    }
}

/// A listing after some of its folders were deleted.
pub(crate) fn without_folders(
    listing: Option<Vec<RemoteFolder>>,
    deleted: &[&str],
) -> Option<Vec<RemoteFolder>> {
    let mut listing = listing?;
    listing.retain(|folder| !deleted.contains(&folder.name.as_str()));
    Some(listing)
}

/// Rotation and storage limit from the settings.
pub(crate) fn sync_policy(
    settings: &CloudSettings,
    direction: CloudDirection,
    remote: &[RemoteFolder],
    time_zone: TimeZone,
) -> SyncPolicy {
    SyncPolicy {
        direction: match direction {
            CloudDirection::Upload => Direction::Upload,
            CloudDirection::UploadLatest => Direction::UploadLatest,
            CloudDirection::Download => Direction::Download,
        },
        max_backups: settings.max_cloud_backups(),
        storage: settings
            .max_cloud_storage_bytes()
            .map(|max_bytes| StorageLimit {
                max_bytes,
                used_bytes: remote.iter().map(RemoteFolder::size).sum(),
            }),
        time_zone,
    }
}

/// What the sync did, for the GUI.
fn sync_view(planned: &SyncPlan, report: &SyncReport) -> CloudSyncView {
    let mut view = CloudSyncView {
        unchanged: planned.unchanged,
        cancelled: report.cancelled,
        skipped: planned
            .skipped
            .iter()
            .map(|s| {
                let place = match &s.file {
                    Some(file) => format!("{}/{file}", s.folder),
                    None => s.folder.clone(),
                };
                (place, s.reason.code())
            })
            .collect(),
        ..CloudSyncView::default()
    };
    for outcome in &report.outcomes {
        let place = format!(
            "{}/{}",
            outcome.action.folder().as_str(),
            outcome.action.file_name()
        );
        match (&outcome.result, &outcome.action) {
            (Ok(()), Action::Upload { .. }) => view.uploaded.push(place),
            (Ok(()), Action::Download { .. }) => view.downloaded.push(place),
            (Ok(()), Action::DeleteRemote { .. }) => view.deleted.push(place),
            (Err(error), action) => view.failed.push(CloudFailure {
                folder: action.folder().as_str().to_owned(),
                file: Some(action.file_name().to_owned()),
                code: error.code(),
                message: error.to_string(),
            }),
        }
    }
    if let Some(Err(error)) = &report.finish {
        view.failed.push(CloudFailure {
            folder: String::new(),
            file: None,
            code: error.code(),
            message: error.to_string(),
        });
    }
    view
}
/// The folders a sync works on: the named ones, else every cloud folder
/// (download) or what "Sync all profiles" selects (upload).
fn chosen_folders(
    profiles: &ProfileSet,
    remote: &[RemoteFolder],
    direction: CloudDirection,
    folders: Option<&[String]>,
    sync_all_profiles: bool,
) -> Result<Vec<FolderName>, ServiceError> {
    Ok(match folders {
        Some(names) => names
            .iter()
            .map(|name| {
                FolderName::from_stored(name)
                    .ok_or_else(|| ServiceError::UnknownProfile(name.clone()))
            })
            .collect::<Result<_, _>>()?,
        None if direction == CloudDirection::Download => remote
            .iter()
            .filter_map(|r| FolderName::from_stored(&r.name))
            .collect(),
        None => sync_folders(
            profiles,
            remote,
            SyncSelection::from_setting(sync_all_profiles),
        )
        .into_iter()
        .map(|(folder, _)| folder)
        .collect(),
    })
}

/// The profile the link touched.
fn linked_id(profiles: &ss_model::ProfileSet, request: &LinkRequest) -> Option<ProfileId> {
    match &request.target {
        LinkTarget::Existing(id) => Some(*id),
        LinkTarget::New { .. } => profiles.profiles.iter().find_map(|p| {
            p.as_saves()
                .filter(|s| s.backup_folder == request.folder)
                .map(|_| p.id)
        }),
    }
}

/// Byte progress of the whole sync as service events.
struct SinkProgress<'a> {
    sink: &'a dyn EventSink,
    /// Bytes of the files already finished.
    done_before: u64,
    /// Bytes of the current file so far.
    current: u64,
    total: u64,
    /// When the last event was sent: at most one every
    /// [`PROGRESS_EVERY`], as for a backup, plus one at the end of each file
    /// (the server may take long to confirm it, and the bar must not wait on
    /// an old number).
    last: Option<Instant>,
}

impl Progress for SinkProgress<'_> {
    fn step(&mut self, _index: usize, _total: usize, _label: &str) {
        self.done_before += self.current;
        self.current = 0;
    }

    fn bytes(&mut self, done: u64, total: u64) {
        self.current = done;
        let now = Instant::now();
        let all = self.done_before + done;
        ss_log::step(|| format!("{} of {}", size(all), size(self.total)));
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < PROGRESS_EVERY)
            && done < total
        {
            return;
        }
        self.last = Some(now);
        self.sink.emit(ServiceEvent::JobProgress {
            kind: JobKind::Cloud,
            done: self.done_before + done,
            total: self.total,
        });
    }
}

/// The Git commit message of an upload: the profile folders that have
/// something sent or deleted, each once (3.x committed one profile at a
/// time with `SaveState: sync <profile>`; a sync of many profiles named
/// also those with nothing to send).
fn sync_commit_message(changed: &[&str]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for name in changed {
        if !names.contains(name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        "SaveState: sync".to_owned()
    } else {
        format!("SaveState: sync {}", names.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commit_message_names_only_folders_with_changes() {
        assert_eq!(
            sync_commit_message(&["Alpha", "Alpha", "Gamma"]),
            "SaveState: sync Alpha, Gamma"
        );
        assert_eq!(sync_commit_message(&[]), "SaveState: sync");
    }
}
