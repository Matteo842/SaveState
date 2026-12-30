//! The cloud settings as the window edits them: one form per provider,
//! with a connection test before saving, and the settings of the sync.
//!
//! A typed password goes to the keychain only when the form is saved; the
//! test keeps it in memory. The window never gets a password back, only
//! whether one is stored.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use ss_cloud::google::{GoogleClient, GoogleEndpoints, GoogleSetup};
use ss_cloud::providers::romm::RommProvider;
use ss_cloud::{
    CLOUD_SETTINGS_FILE_NAME, CloudError, CloudSettings, ProviderConfig, ProviderKind, Quota,
    RemoteFolder, Secret, SecretError, SecretKey, SecretStore, StorageProvider, open_provider,
    provider_config_with, read_cloud_settings, redact_url,
};
use ss_log::Work;

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::AppService;

/// How long "Test Connection" waits. A transfer waits up to a minute or two
/// for a slow server; a test only has to say that nobody answers.
const TEST_WITHIN: Duration = Duration::from_secs(15);

/// The settings of the sync (3.x `cloud_settings_panel.py`), under the same
/// names as in `cloud_settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // the 3.x check boxes
pub struct CloudSyncSettings {
    pub auto_connect_on_startup: bool,
    pub auto_sync_on_startup: bool,
    pub auto_sync_enabled: bool,
    pub auto_sync_interval_hours: f64,
    pub sync_all_profiles: bool,
    pub max_cloud_backups_enabled: bool,
    pub max_cloud_backups_count: u32,
    pub bandwidth_limit_enabled: bool,
    pub bandwidth_limit_mbps: f64,
    pub max_cloud_storage_enabled: bool,
    pub max_cloud_storage_gb: f64,
    pub show_sync_notifications: bool,
}

impl CloudSyncSettings {
    fn of(s: &CloudSettings) -> Self {
        Self {
            auto_connect_on_startup: s.auto_connect_on_startup,
            auto_sync_on_startup: s.auto_sync_on_startup,
            auto_sync_enabled: s.auto_sync_enabled,
            auto_sync_interval_hours: s.auto_sync_interval_hours,
            sync_all_profiles: s.sync_all_profiles,
            max_cloud_backups_enabled: s.max_cloud_backups_enabled,
            max_cloud_backups_count: s.max_cloud_backups_count,
            bandwidth_limit_enabled: s.bandwidth_limit_enabled,
            bandwidth_limit_mbps: s.bandwidth_limit_mbps,
            max_cloud_storage_enabled: s.max_cloud_storage_enabled,
            max_cloud_storage_gb: s.max_cloud_storage_gb,
            show_sync_notifications: s.show_sync_notifications,
        }
    }

    fn apply(&self, s: &mut CloudSettings) {
        s.auto_connect_on_startup = self.auto_connect_on_startup;
        s.auto_sync_on_startup = self.auto_sync_on_startup;
        s.auto_sync_enabled = self.auto_sync_enabled;
        s.auto_sync_interval_hours = self.auto_sync_interval_hours;
        s.sync_all_profiles = self.sync_all_profiles;
        s.max_cloud_backups_enabled = self.max_cloud_backups_enabled;
        s.max_cloud_backups_count = self.max_cloud_backups_count;
        s.bandwidth_limit_enabled = self.bandwidth_limit_enabled;
        s.bandwidth_limit_mbps = self.bandwidth_limit_mbps;
        s.max_cloud_storage_enabled = self.max_cloud_storage_enabled;
        s.max_cloud_storage_gb = self.max_cloud_storage_gb;
        s.show_sync_notifications = self.show_sync_notifications;
    }

    /// The spin boxes of the window allow only positive numbers.
    fn is_valid(&self) -> bool {
        self.max_cloud_backups_count > 0
            && [
                self.auto_sync_interval_hours,
                self.bandwidth_limit_mbps,
                self.max_cloud_storage_gb,
            ]
            .iter()
            .all(|n| n.is_finite() && *n > 0.0)
    }
}

/// Reads the password field: an empty one means "keep the saved one".
fn typed_password<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Secret>, D::Error> {
    let text = Option::<String>::deserialize(from)?;
    Ok(text.filter(|text| !text.is_empty()).map(Secret::new))
}

/// The form of the network folder. Every form is also what the window gets
/// to fill it: `password_saved` is only told, `password` only received.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmbSetup {
    pub path: String,
    pub use_credentials: bool,
    pub username: String,
    pub auto_connect: bool,
    #[serde(default)]
    pub password_saved: bool,
    #[serde(default, skip_serializing, deserialize_with = "typed_password")]
    pub password: Option<Secret>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // the check boxes of the form
pub struct FtpSetup {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub base_path: String,
    pub use_tls: bool,
    /// Check the certificate of the server.
    pub verify_ssl: bool,
    pub passive_mode: bool,
    pub auto_connect: bool,
    #[serde(default)]
    pub password_saved: bool,
    #[serde(default, skip_serializing, deserialize_with = "typed_password")]
    pub password: Option<Secret>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // the check boxes of the form
pub struct WebDavSetup {
    /// Without `user:password@` when the file has it.
    pub url: String,
    pub username: String,
    pub verify_ssl: bool,
    pub use_digest: bool,
    pub auto_connect: bool,
    #[serde(default)]
    pub password_saved: bool,
    #[serde(default, skip_serializing, deserialize_with = "typed_password")]
    pub password: Option<Secret>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSetup {
    pub repo_path: String,
    /// Without `user:password@` when the file has it.
    pub remote_url: String,
    pub branch: String,
    pub auto_push: bool,
    pub auto_pull: bool,
    pub auto_connect: bool,
}

/// `RomM`: the token is its password.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RommSetup {
    /// Without `user:password@` when the file has it.
    pub url: String,
    pub verify_ssl: bool,
    pub auto_connect: bool,
    #[serde(default)]
    pub password_saved: bool,
    #[serde(default, skip_serializing, deserialize_with = "typed_password")]
    pub password: Option<Secret>,
}

/// A form the user filled.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProviderSetup {
    Smb(SmbSetup),
    Ftp(FtpSetup),
    #[serde(rename = "webdav")]
    WebDav(WebDavSetup),
    Git(GitSetup),
    Romm(RommSetup),
}

/// `typed` unless it is what the window was shown for `saved`: then the
/// address with its credentials stays.
fn keep_redacted(typed: &str, saved: &str) -> String {
    let typed = typed.trim();
    if typed == redact_url(saved) {
        saved.to_owned()
    } else {
        typed.to_owned()
    }
}

impl ProviderSetup {
    pub fn kind(&self) -> ProviderKind {
        match self {
            Self::Smb(_) => ProviderKind::Smb,
            Self::Ftp(_) => ProviderKind::Ftp,
            Self::WebDav(_) => ProviderKind::WebDav,
            Self::Git(_) => ProviderKind::Git,
            Self::Romm(_) => ProviderKind::Romm,
        }
    }

    fn password(&self) -> Option<&Secret> {
        match self {
            Self::Smb(form) if form.use_credentials => form.password.as_ref(),
            Self::Ftp(form) => form.password.as_ref(),
            Self::WebDav(form) => form.password.as_ref(),
            Self::Romm(form) => form.password.as_ref(),
            Self::Smb(_) | Self::Git(_) => None,
        }
    }

    fn apply(&self, s: &mut CloudSettings) {
        match self {
            Self::Smb(form) => {
                s.smb.enabled = true;
                form.path.trim().clone_into(&mut s.smb.path);
                s.smb.use_credentials = form.use_credentials;
                form.username.trim().clone_into(&mut s.smb.username);
                s.smb.auto_connect = form.auto_connect;
            }
            Self::Ftp(form) => {
                s.ftp.enabled = true;
                form.host.trim().clone_into(&mut s.ftp.host);
                s.ftp.port = form.port;
                form.username.trim().clone_into(&mut s.ftp.username);
                s.ftp.base_path = match form.base_path.trim() {
                    "" => "/".to_owned(),
                    path => path.to_owned(),
                };
                s.ftp.use_tls = form.use_tls;
                s.ftp.verify_ssl = Some(form.verify_ssl);
                s.ftp.passive_mode = form.passive_mode;
                s.ftp.auto_connect = form.auto_connect;
            }
            Self::WebDav(form) => {
                s.webdav.enabled = true;
                s.webdav.url = keep_redacted(&form.url, &s.webdav.url);
                form.username.trim().clone_into(&mut s.webdav.username);
                s.webdav.verify_ssl = form.verify_ssl;
                s.webdav.use_digest = form.use_digest;
                s.webdav.auto_connect = form.auto_connect;
            }
            Self::Git(form) => {
                s.git.enabled = true;
                form.repo_path.trim().clone_into(&mut s.git.repo_path);
                s.git.remote_url = keep_redacted(&form.remote_url, &s.git.remote_url);
                s.git.branch = match form.branch.trim() {
                    "" => "main".to_owned(),
                    branch => branch.to_owned(),
                };
                s.git.auto_push = form.auto_push;
                s.git.auto_pull = form.auto_pull;
                s.git.auto_connect = form.auto_connect;
            }
            Self::Romm(form) => {
                s.romm.url = keep_redacted(&form.url, &s.romm.url);
                s.romm.verify_ssl = form.verify_ssl;
                s.romm.auto_connect = form.auto_connect;
            }
        }
    }
}

/// Everything the Cloud panel and its dialogs show, without a password.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSetupView {
    /// The `active_provider` value.
    pub active_provider: String,
    /// The providers with their address (Google Drive: signed in).
    pub configured: Vec<&'static str>,
    /// Connect as soon as the window is open.
    pub connect_at_start: bool,
    /// This build has the Google client.
    pub google_available: bool,
    pub google_signed_in: bool,
    pub sync: CloudSyncSettings,
    pub smb: SmbSetup,
    pub ftp: FtpSetup,
    pub webdav: WebDavSetup,
    pub git: GitSetup,
    pub romm: RommSetup,
    /// Backup folder -> ID of its game in `RomM`.
    pub romm_links: BTreeMap<String, u64>,
    /// The broken file was copied here and the defaults are used.
    pub corrupt_copy: Option<String>,
    /// Passwords of a 3.x file the keychain refused: to be typed again.
    pub lost_passwords: Vec<String>,
}

/// Space in the cloud.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudStorageView {
    /// `None`: the server does not tell.
    pub total: Option<u64>,
    pub used: Option<u64>,
    pub free: Option<u64>,
    /// What the backups of SaveState take.
    pub app_usage: u64,
}

/// The saved passwords with the typed one in front, for a test: nothing
/// reaches the keychain.
struct TypedPassword {
    typed: Option<(SecretKey, Secret)>,
    saved: Arc<dyn SecretStore>,
}

impl SecretStore for TypedPassword {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        match &self.typed {
            Some((typed_for, secret)) if typed_for == key => Ok(Some(secret.clone())),
            _ => self.saved.get(key),
        }
    }

    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        self.saved.set(key, secret)
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        self.saved.delete(key)
    }
}

/// Connects, and for `RomM` also looks at the library: without that
/// permission of the token no profile could be linked to a game.
fn try_provider(config: ProviderConfig) -> Result<(), CloudError> {
    if let ProviderConfig::Romm(options) = config {
        let mut romm = RommProvider::new(options);
        romm.connect()?;
        return romm.find_games("").map(drop);
    }
    open_provider(config).connect()
}

/// In the root folder of a sandbox: a fake Google on this computer, for
/// trying the sign-in of the window (`cargo run -p ss-cloud-testkit --bin
/// cloud-servers` writes it). Without a sandbox it is never looked for.
const SANDBOX_GOOGLE_FILE_NAME: &str = "google-test.json";

/// The Google of the sandbox, only when every address is on this computer.
pub(crate) fn sandbox_google(root: &Path) -> Option<GoogleSetup> {
    #[derive(Deserialize)]
    struct File {
        authorize: String,
        token: String,
        api: String,
    }
    let text = std::fs::read_to_string(root.join(SANDBOX_GOOGLE_FILE_NAME)).ok()?;
    let file: File = serde_json::from_str(&text).ok()?;
    let local = [&file.authorize, &file.token, &file.api]
        .iter()
        .all(|url| url.starts_with("http://127.0.0.1:"));
    if !local {
        return None;
    }
    Some(GoogleSetup {
        client: GoogleClient::from_json(&text).ok(),
        endpoints: GoogleEndpoints {
            authorize: file.authorize,
            token: file.token,
            api: file.api,
        },
        ..GoogleSetup::default()
    })
}

impl AppService {
    /// The forms and settings of the Cloud panel. No network.
    ///
    /// # Errors
    /// Outside the sandbox, the file or the keychain cannot be read.
    pub fn cloud_setup(&self) -> Result<CloudSetupView, ServiceError> {
        let opened = self.open_cloud()?;
        let s = &opened.settings;
        let secrets = self.secret_store()?;
        let saved = |kind: ProviderKind| {
            s.secret_key(kind)
                .is_some_and(|key| secrets.get(&key).ok().flatten().is_some())
        };
        let google = self.google_setup();
        let google_signed_in = self.google_signed_in(&google)?;
        let mut configured: Vec<&'static str> = [
            ProviderKind::Smb,
            ProviderKind::Ftp,
            ProviderKind::WebDav,
            ProviderKind::Git,
            ProviderKind::Romm,
        ]
        .into_iter()
        .filter(|kind| s.is_configured(*kind))
        .map(ProviderKind::as_str)
        .collect();
        if google_signed_in {
            configured.push(ProviderKind::GoogleDrive.as_str());
        }
        let connect_at_start = s.provider().is_some_and(|kind| {
            configured.contains(&kind.as_str())
                && (s.auto_connect_on_startup || s.provider_auto_connect(kind))
        });
        Ok(CloudSetupView {
            active_provider: s.active_provider.clone(),
            connect_at_start,
            google_available: google.client.is_some(),
            google_signed_in,
            sync: CloudSyncSettings::of(s),
            smb: SmbSetup {
                path: s.smb.path.clone(),
                use_credentials: s.smb.use_credentials,
                username: s.smb.username.clone(),
                auto_connect: s.smb.auto_connect,
                password_saved: saved(ProviderKind::Smb),
                password: None,
            },
            ftp: FtpSetup {
                host: s.ftp.host.clone(),
                port: s.ftp.port,
                username: s.ftp.username.clone(),
                base_path: s.ftp.base_path.clone(),
                use_tls: s.ftp.use_tls,
                // A 3.x file that uses FTP: not checked, as 3.x never did.
                // No server yet: a new setup, checked.
                verify_ssl: s
                    .ftp
                    .verify_ssl
                    .unwrap_or_else(|| !s.is_configured(ProviderKind::Ftp)),
                passive_mode: s.ftp.passive_mode,
                auto_connect: s.ftp.auto_connect,
                password_saved: saved(ProviderKind::Ftp),
                password: None,
            },
            webdav: WebDavSetup {
                url: redact_url(&s.webdav.url),
                username: s.webdav.username.clone(),
                verify_ssl: s.webdav.verify_ssl,
                use_digest: s.webdav.use_digest,
                auto_connect: s.webdav.auto_connect,
                password_saved: saved(ProviderKind::WebDav),
                password: None,
            },
            git: GitSetup {
                repo_path: s.git.repo_path.clone(),
                remote_url: redact_url(&s.git.remote_url),
                branch: s.git.branch.clone(),
                auto_push: s.git.auto_push,
                auto_pull: s.git.auto_pull,
                auto_connect: s.git.auto_connect,
            },
            romm: RommSetup {
                url: redact_url(&s.romm.url),
                verify_ssl: s.romm.verify_ssl,
                auto_connect: s.romm.auto_connect,
                password_saved: saved(ProviderKind::Romm),
                password: None,
            },
            romm_links: s.romm.links.clone(),
            configured,
            corrupt_copy: opened
                .corrupt_copy
                .as_ref()
                .map(|path| path.display().to_string()),
            lost_passwords: opened.migration.as_ref().map_or_else(Vec::new, |m| {
                m.not_saved
                    .iter()
                    .map(|(kind, _)| kind.json_key().to_owned())
                    .collect()
            }),
        })
    }

    /// The provider chosen in the panel.
    ///
    /// # Errors
    /// Outside the sandbox, the file cannot be written.
    pub fn cloud_set_provider(&self, kind: ProviderKind) -> Result<(), ServiceError> {
        self.update_cloud_settings(|s| kind.as_str().clone_into(&mut s.active_provider))
            .map(drop)
    }

    /// Saves the settings of the sync.
    ///
    /// # Errors
    /// A number that is not positive; outside the sandbox, the file cannot
    /// be written.
    pub fn cloud_save_sync(&self, edit: &CloudSyncSettings) -> Result<(), ServiceError> {
        if !edit.is_valid() {
            return Err(ServiceError::InvalidValue("cloud settings"));
        }
        self.update_cloud_settings(|s| edit.apply(s)).map(drop)
    }

    /// Whether the user wants notifications of the cloud transfers. Only
    /// reads the file.
    pub fn cloud_notifications(&self) -> bool {
        std::fs::read_to_string(self.config_dir().join(CLOUD_SETTINGS_FILE_NAME))
            .ok()
            .and_then(|text| read_cloud_settings(&text).ok())
            .is_none_or(|loaded| loaded.settings.show_sync_notifications)
    }

    /// The settings with `setup` in them, and the passwords to use with
    /// them. Refuses a form that could not connect: no address, no
    /// password for a user.
    ///
    /// A saved password belongs to its server and user. When one of them
    /// changes, the password must be typed again, so it is never sent to
    /// another server (test
    /// `differs_from_3x_a_saved_password_is_not_sent_to_another_server`).
    fn with_setup(
        &self,
        setup: &ProviderSetup,
    ) -> Result<(CloudSettings, TypedPassword), ServiceError> {
        let mut settings = self.open_cloud()?.settings;
        setup.apply(&mut settings);
        let kind = setup.kind();
        let secrets = TypedPassword {
            typed: settings.secret_key(kind).zip(setup.password().cloned()),
            saved: self.secret_store()?,
        };
        provider_config_with(&settings, kind, &secrets, &self.google_setup())?;
        Ok((settings, secrets))
    }

    /// Connects with the values of a form without saving them ("Test
    /// Connection").
    ///
    /// # Errors
    /// What is missing in the form, or why the server cannot be used.
    pub fn cloud_test(&self, setup: &ProviderSetup) -> Result<(), ServiceError> {
        let kind = setup.kind();
        let work = Work::start(format!("connection test of {kind}"));
        tracing::info!("Cloud: connection test of {kind}");
        self.cloud_test_within(setup, TEST_WITHIN)?;
        tracing::info!("Cloud: connection test of {kind} good in {}", work.took());
        Ok(())
    }

    /// [`AppService::cloud_test`] with its own limit (tests).
    ///
    /// # Errors
    /// As [`AppService::cloud_test`].
    pub fn cloud_test_within(
        &self,
        setup: &ProviderSetup,
        limit: Duration,
    ) -> Result<(), ServiceError> {
        let (settings, secrets) = self.with_setup(setup)?;
        let config = provider_config_with(&settings, setup.kind(), &secrets, &self.google_setup())?;
        if let Some(folder) = config.local_folder() {
            check(self.sandbox(), &folder)?;
        }
        // Git works in a folder of this computer that a sync may be using.
        if matches!(setup, ProviderSetup::Git(_)) {
            let _job = self.start_job()?;
            open_provider(config).connect()?;
            return Ok(());
        }
        // After the limit the attempt goes on alone until its own timeouts:
        // it only connects, and nobody listens to it any more.
        let target = setup.kind().to_string();
        let (tell, answer) = mpsc::channel();
        thread::spawn(move || {
            let _ = tell.send(try_provider(config));
        });
        match answer.recv_timeout(limit) {
            Ok(connected) => Ok(connected?),
            Err(_) => Err(CloudError::Connect {
                target,
                detail: format!("no answer within {} seconds", limit.as_secs()),
            }
            .into()),
        }
    }

    /// Saves a form: the values in `cloud_settings.json`, the typed
    /// password in the keychain. The password of the server that was there
    /// before is forgotten.
    ///
    /// # Errors
    /// What is missing in the form (nothing is saved then), the keychain
    /// refused, the file cannot be written.
    pub fn cloud_save_setup(&self, setup: &ProviderSetup) -> Result<(), ServiceError> {
        let (settings, secrets) = self.with_setup(setup)?;
        let old_key = self.open_cloud()?.settings.secret_key(setup.kind());
        // The password first: settings without it could not connect.
        if let Some((key, password)) = &secrets.typed {
            secrets.saved.set(key, password).map_err(CloudError::from)?;
            tracing::info!("Cloud: password of {} saved in the keychain", setup.kind());
        }
        self.update_cloud_settings(|s| setup.apply(s))?;
        let new_key = settings.secret_key(setup.kind());
        let unused = match setup {
            ProviderSetup::Smb(form) if !form.use_credentials => true,
            _ => old_key != new_key,
        };
        if unused && let Some(old_key) = old_key {
            // Left behind it would do no harm: not a reason to fail.
            let _ = secrets.saved.delete(&old_key);
        }
        Ok(())
    }

    /// Space on the server and what SaveState uses of it.
    ///
    /// # Errors
    /// Not configured, cannot connect, the request failed.
    pub fn cloud_storage(&self) -> Result<CloudStorageView, ServiceError> {
        let opened = self.open_cloud()?;
        let _job = self.git_job(&opened.settings)?;
        let mut provider = self.connect_cloud(&opened.settings)?;
        let Quota {
            total,
            used,
            free,
            app_usage,
        } = provider.quota()?.unwrap_or_default();
        let app_usage = match app_usage {
            Some(bytes) => bytes,
            None => provider.list()?.iter().map(RemoteFolder::size).sum(),
        };
        Ok(CloudStorageView {
            total,
            used,
            free,
            app_usage,
        })
    }
}
