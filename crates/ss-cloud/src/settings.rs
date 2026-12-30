//! `cloud_settings.json`: same file and same keys as 3.x
//! (`cloud_utils/cloud_settings_manager.py`), without passwords.
//!
//! - Reading is as tolerant as 3.x: missing keys take the 3.x defaults,
//!   unknown keys are kept and written back in file order.
//! - Passwords (`ftp_password`, `webdav_password`, `smb_password`) are never
//!   written. A 3.x file that has them is migrated once: the passwords go to
//!   the keychain and are removed from the file and from its mirror in
//!   `<backup folder>/.savestate/` (`03-piano-migrazione.md` §5).
//! - Saving is atomic, under the same `config.lock` as the other files, after
//!   the `backup-v3/` copy of the 3.x files.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use jiff::{Timestamp, ZonedDateTime};
use serde_json::{Map, Number, Value};
use ss_store::{
    BACKUP_V3_DIR_NAME, LOCK_FILE_NAME, Retry, backup_3x_files, file_stamp, write_atomic,
};

use crate::kind::ProviderKind;
use crate::secrets::{Secret, SecretError, SecretKey, SecretKind, SecretStore};

pub const CLOUD_SETTINGS_FILE_NAME: &str = "cloud_settings.json";

const LOCK_WAIT: Duration = Duration::from_secs(10);
const LOCK_POLL: Duration = Duration::from_millis(20);

/// Network folder (`smb_*`).
#[derive(Debug, Clone, PartialEq)]
pub struct SmbSettings {
    pub enabled: bool,
    /// UNC path, `smb://` URI, mapped drive or local folder, as typed.
    pub path: String,
    pub use_credentials: bool,
    /// `user`, `DOMAIN\user` or `user@domain`.
    pub username: String,
    pub auto_connect: bool,
}

/// FTP/FTPS (`ftp_*`).
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // the 3.x keys, one bool each
pub struct FtpSettings {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub base_path: String,
    pub use_tls: bool,
    pub passive_mode: bool,
    pub auto_connect: bool,
    /// New in 4.0 (`ftp_verify_ssl`): check the server certificate. `None`
    /// = the key is not in the file (a 3.x file): not checked, as 3.x never
    /// did (`ftp_provider.py:146`, `CERT_NONE`). A new setup (no file yet)
    /// starts with `Some(true)`.
    pub verify_ssl: Option<bool>,
}

impl FtpSettings {
    /// Whether the certificate is checked.
    pub fn verifies_certificate(&self) -> bool {
        self.verify_ssl.unwrap_or(false)
    }
}

/// `WebDAV` (`webdav_*`).
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // the 3.x keys, one bool each
pub struct WebDavSettings {
    pub enabled: bool,
    pub url: String,
    pub username: String,
    pub verify_ssl: bool,
    pub use_digest: bool,
    pub auto_connect: bool,
}

/// Git repository (`git_*`).
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // the 3.x keys, one bool each
pub struct GitSettings {
    pub enabled: bool,
    pub repo_path: String,
    pub remote_url: String,
    pub branch: String,
    pub auto_push: bool,
    pub auto_pull: bool,
    pub auto_connect: bool,
}

/// `RomM` (`romm_*`, new in 4.1).
#[derive(Debug, Clone, PartialEq)]
pub struct RommSettings {
    pub url: String,
    pub verify_ssl: bool,
    pub auto_connect: bool,
    /// Backup folder -> ID of its game in `RomM`; a game belongs to one
    /// folder only. The IDs are those of the server in `url`.
    pub links: BTreeMap<String, u64>,
}

impl RommSettings {
    /// The computer in `url`, in lower case, without scheme and port:
    /// `http://nas:8080` and `https://NAS/` are the same server.
    fn host(&self) -> String {
        let url = self.url.trim();
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = authority.rsplit('@').next().unwrap_or_default();
        // An IPv6 address has its own colons, between brackets.
        let port_at = host.rfind(':').filter(|at| !host[*at..].contains(']'));
        host[..port_at.unwrap_or(host.len())].to_lowercase()
    }

    /// Forgets the links when `before` was another server: its game IDs
    /// are other games here, and the backups would end up on them.
    pub fn drop_foreign_links(&mut self, before: &Self) {
        if self.host() != before.host() && self.links == before.links {
            self.links.clear();
        }
    }
}

/// Everything `cloud_settings.json` says.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // the 3.x keys, one bool each
pub struct CloudSettings {
    /// `active_provider` as written (3.x default `google_drive`). See
    /// [`CloudSettings::provider`].
    pub active_provider: String,
    pub auto_connect_on_startup: bool,
    pub auto_sync_on_startup: bool,
    pub auto_sync_enabled: bool,
    pub auto_sync_interval_hours: f64,
    pub sync_all_profiles: bool,
    pub bandwidth_limit_enabled: bool,
    pub bandwidth_limit_mbps: f64,
    pub show_sync_notifications: bool,
    pub max_cloud_backups_enabled: bool,
    pub max_cloud_backups_count: u32,
    pub max_cloud_storage_enabled: bool,
    pub max_cloud_storage_gb: f64,
    pub smb: SmbSettings,
    pub ftp: FtpSettings,
    pub webdav: WebDavSettings,
    pub git: GitSettings,
    pub romm: RommSettings,
    /// Keys 4.0 does not know, kept as they were.
    pub extra: Map<String, Value>,
    /// Key order of the file that was read, kept when writing.
    key_order: Vec<String>,
}

impl Default for CloudSettings {
    /// The 3.x defaults (`load_cloud_settings`).
    fn default() -> Self {
        Self {
            active_provider: ProviderKind::GoogleDrive.as_str().to_owned(),
            auto_connect_on_startup: false,
            auto_sync_on_startup: false,
            auto_sync_enabled: false,
            auto_sync_interval_hours: 12.0,
            sync_all_profiles: true,
            bandwidth_limit_enabled: false,
            bandwidth_limit_mbps: 10.0,
            show_sync_notifications: true,
            max_cloud_backups_enabled: false,
            max_cloud_backups_count: 5,
            max_cloud_storage_enabled: false,
            max_cloud_storage_gb: 5.0,
            smb: SmbSettings {
                enabled: false,
                path: String::new(),
                use_credentials: false,
                username: String::new(),
                auto_connect: false,
            },
            ftp: FtpSettings {
                enabled: false,
                host: String::new(),
                port: 21,
                username: "anonymous".to_owned(),
                base_path: "/".to_owned(),
                use_tls: false,
                passive_mode: true,
                auto_connect: false,
                verify_ssl: Some(true),
            },
            webdav: WebDavSettings {
                enabled: false,
                url: String::new(),
                username: String::new(),
                verify_ssl: true,
                use_digest: false,
                auto_connect: false,
            },
            git: GitSettings {
                enabled: false,
                repo_path: String::new(),
                remote_url: String::new(),
                branch: "main".to_owned(),
                auto_push: true,
                auto_pull: true,
                auto_connect: false,
            },
            romm: RommSettings {
                url: String::new(),
                verify_ssl: true,
                auto_connect: false,
                links: BTreeMap::new(),
            },
            extra: Map::new(),
            key_order: Vec::new(),
        }
    }
}

impl CloudSettings {
    /// The active provider, `None` for an unknown value.
    pub fn provider(&self) -> Option<ProviderKind> {
        ProviderKind::parse(&self.active_provider)
    }

    /// Whether the provider has the minimum to connect (3.x
    /// `is_provider_configured`, without Google Drive).
    pub fn is_configured(&self, kind: ProviderKind) -> bool {
        match kind {
            ProviderKind::GoogleDrive => false,
            ProviderKind::Smb => !self.smb.path.trim().is_empty(),
            ProviderKind::Ftp => !self.ftp.host.trim().is_empty(),
            ProviderKind::WebDav => !self.webdav.url.trim().is_empty(),
            ProviderKind::Git => {
                !self.git.repo_path.trim().is_empty() || !self.git.remote_url.trim().is_empty()
            }
            ProviderKind::Romm => !self.romm.url.trim().is_empty(),
        }
    }

    /// The provider's own "connect at startup" box (3.x
    /// `_provider_auto_connect_enabled`).
    pub fn provider_auto_connect(&self, kind: ProviderKind) -> bool {
        match kind {
            ProviderKind::GoogleDrive => false,
            ProviderKind::Smb => self.smb.auto_connect,
            ProviderKind::Ftp => self.ftp.auto_connect,
            ProviderKind::WebDav => self.webdav.auto_connect,
            ProviderKind::Git => self.git.auto_connect,
            ProviderKind::Romm => self.romm.auto_connect,
        }
    }

    /// Bytes per second, `None` when there is no limit.
    pub fn bandwidth_limit(&self) -> Option<u64> {
        if self.bandwidth_limit_enabled {
            crate::transfer::bytes_per_second(self.bandwidth_limit_mbps)
        } else {
            None
        }
    }

    /// Backups kept per profile in the cloud, `None` = all.
    pub fn max_cloud_backups(&self) -> Option<u32> {
        self.max_cloud_backups_enabled
            .then_some(self.max_cloud_backups_count.max(1))
    }

    /// Largest total size of the root folder, `None` = no limit. 1 GB =
    /// 1024³ bytes, as 3.x (`check_storage_limit`).
    pub fn max_cloud_storage_bytes(&self) -> Option<u64> {
        if !self.max_cloud_storage_enabled
            || !self.max_cloud_storage_gb.is_finite()
            || self.max_cloud_storage_gb <= 0.0
        {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some((self.max_cloud_storage_gb * 1024.0 * 1024.0 * 1024.0) as u64)
    }

    /// The keychain entry of a provider's password, `None` when the
    /// provider has none (Git uses git's own credentials).
    pub fn secret_key(&self, kind: ProviderKind) -> Option<SecretKey> {
        match kind {
            ProviderKind::Ftp => Some(SecretKey::ftp(
                &self.ftp.username,
                &self.ftp.host,
                self.ftp.port,
            )),
            ProviderKind::WebDav => {
                Some(SecretKey::webdav(&self.webdav.username, &self.webdav.url))
            }
            ProviderKind::Smb => Some(SecretKey::smb(&self.smb.username, &self.smb.path)),
            ProviderKind::Romm => Some(SecretKey::romm(&self.romm.url)),
            ProviderKind::GoogleDrive | ProviderKind::Git => None,
        }
    }

    /// The keychain entry of a password found in the file (`None` for the
    /// Google token, which was never in it).
    fn secret_key_for(&self, kind: SecretKind) -> Option<SecretKey> {
        match kind {
            SecretKind::FtpPassword => Some(SecretKey::ftp(
                &self.ftp.username,
                &self.ftp.host,
                self.ftp.port,
            )),
            SecretKind::WebDavPassword => {
                Some(SecretKey::webdav(&self.webdav.username, &self.webdav.url))
            }
            SecretKind::SmbPassword => Some(SecretKey::smb(&self.smb.username, &self.smb.path)),
            SecretKind::RommToken => Some(SecretKey::romm(&self.romm.url)),
            SecretKind::GoogleDriveToken => None,
        }
    }
}

/// The result of reading the text of `cloud_settings.json`.
#[derive(Debug, Clone)]
pub struct LoadedCloudSettings {
    pub settings: CloudSettings,
    /// Keys whose value could not be used (the default was used).
    pub invalid: Vec<String>,
    /// Passwords found in clear (a 3.x file), to be moved to the keychain.
    pub clear_secrets: Vec<(SecretKind, Secret)>,
    /// True when the text had at least one password key, even empty.
    pub had_secret_keys: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum CloudSettingsError {
    #[error("not valid JSON: {0}")]
    InvalidJson(#[source] serde_json::Error),
    #[error("the file is not a JSON object")]
    NotAnObject,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("another SaveState is saving the configuration in {0}")]
    Locked(PathBuf),
}

impl CloudSettingsError {
    fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

/// Order of the keys in a file written from scratch: the 3.x defaults
/// (`load_cloud_settings`), with `auto_connect_on_startup` first as in the
/// settings panel.
const KEY_ORDER: &[&str] = &[
    "auto_connect_on_startup",
    "auto_sync_on_startup",
    "auto_sync_enabled",
    "auto_sync_interval_hours",
    "sync_all_profiles",
    "bandwidth_limit_enabled",
    "bandwidth_limit_mbps",
    "show_sync_notifications",
    "max_cloud_backups_enabled",
    "max_cloud_backups_count",
    "max_cloud_storage_enabled",
    "max_cloud_storage_gb",
    "active_provider",
    "smb_enabled",
    "smb_path",
    "smb_use_credentials",
    "smb_username",
    "smb_auto_connect",
    "ftp_enabled",
    "ftp_host",
    "ftp_port",
    "ftp_username",
    "ftp_base_path",
    "ftp_use_tls",
    "ftp_passive_mode",
    "ftp_auto_connect",
    "ftp_verify_ssl",
    "webdav_enabled",
    "webdav_url",
    "webdav_username",
    "webdav_verify_ssl",
    "webdav_use_digest",
    "webdav_auto_connect",
    "git_enabled",
    "git_repo_path",
    "git_remote_url",
    "git_branch",
    "git_auto_push",
    "git_auto_pull",
    "git_auto_connect",
    "romm_url",
    "romm_verify_ssl",
    "romm_auto_connect",
    "romm_links",
];

const SECRET_KINDS: [SecretKind; 4] = [
    SecretKind::FtpPassword,
    SecretKind::WebDavPassword,
    SecretKind::SmbPassword,
    // Never written either, but someone may type it in the file by hand.
    SecretKind::RommToken,
];

/// Reads the values with the 3.x tolerance.
struct Reader<'a> {
    map: &'a Map<String, Value>,
    invalid: Vec<String>,
}

impl Reader<'_> {
    fn bad(&mut self, key: &str) {
        self.invalid.push(key.to_owned());
    }

    /// Python truthiness, as 3.x uses these values (`if settings.get(...)`).
    fn flag(&self, key: &str, default: bool) -> bool {
        match self.map.get(key) {
            None => default,
            Some(Value::Null) => false,
            Some(Value::Bool(flag)) => *flag,
            Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
            Some(Value::String(text)) => !text.is_empty(),
            Some(Value::Array(items)) => !items.is_empty(),
            Some(Value::Object(fields)) => !fields.is_empty(),
        }
    }

    /// A string; `null` counts as empty (3.x `(value or '').strip()`).
    fn text(&mut self, key: &str, default: &str) -> String {
        match self.map.get(key) {
            None => default.to_owned(),
            Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(_) => {
                self.bad(key);
                default.to_owned()
            }
        }
    }

    /// A positive number (int or float, as the spin boxes and `float()`).
    fn positive(&mut self, key: &str, default: f64) -> f64 {
        match self.map.get(key) {
            None => default,
            Some(value) => match number(value) {
                Some(n) if n.is_finite() && n > 0.0 => n,
                _ => {
                    self.bad(key);
                    default
                }
            },
        }
    }

    fn count(&mut self, key: &str, default: u32) -> u32 {
        let value = self.positive(key, f64::from(default));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = value.trunc().min(f64::from(u32::MAX)) as u32;
        whole.max(1)
    }

    fn port(&mut self, key: &str, default: u16) -> u16 {
        match self.map.get(key) {
            None => default,
            Some(value) => match number(value) {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Some(n) if n.fract() == 0.0 && (1.0..=65535.0).contains(&n) => n as u16,
                _ => {
                    self.bad(key);
                    default
                }
            },
        }
    }
}

impl Reader<'_> {
    /// Folder name -> game ID. An entry that is not a number, or a game
    /// that already belongs to another folder, is left out: the backups of
    /// two profiles must not end up together.
    fn links(&mut self, key: &str) -> BTreeMap<String, u64> {
        let mut links = BTreeMap::new();
        let mut games = HashSet::new();
        let mut good = true;
        match self.map.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::Object(entries)) => {
                for (folder, id) in entries {
                    match id.as_u64().filter(|id| *id > 0 && games.insert(*id)) {
                        Some(id) => {
                            links.insert(folder.clone(), id);
                        }
                        None => good = false,
                    }
                }
            }
            Some(_) => good = false,
        }
        if !good {
            self.bad(key);
        }
        links
    }
}

/// A JSON number, or a string holding one (`int("21")` works in 3.x).
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Reads the text of `cloud_settings.json`.
///
/// # Errors
/// Not JSON, or not an object (3.x then uses the defaults; the file
/// functions below do the same after keeping a copy).
pub fn read_cloud_settings(text: &str) -> Result<LoadedCloudSettings, CloudSettingsError> {
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(CloudSettingsError::InvalidJson)?;
    let Value::Object(map) = value else {
        return Err(CloudSettingsError::NotAnObject);
    };
    let d = CloudSettings::default();
    let mut r = Reader {
        map: &map,
        invalid: Vec::new(),
    };
    let ftp_verify_ssl = map
        .contains_key("ftp_verify_ssl")
        .then(|| r.flag("ftp_verify_ssl", false));
    let settings = CloudSettings {
        active_provider: r.text("active_provider", &d.active_provider),
        auto_connect_on_startup: r.flag("auto_connect_on_startup", d.auto_connect_on_startup),
        auto_sync_on_startup: r.flag("auto_sync_on_startup", d.auto_sync_on_startup),
        auto_sync_enabled: r.flag("auto_sync_enabled", d.auto_sync_enabled),
        auto_sync_interval_hours: r
            .positive("auto_sync_interval_hours", d.auto_sync_interval_hours),
        sync_all_profiles: r.flag("sync_all_profiles", d.sync_all_profiles),
        bandwidth_limit_enabled: r.flag("bandwidth_limit_enabled", d.bandwidth_limit_enabled),
        bandwidth_limit_mbps: r.positive("bandwidth_limit_mbps", d.bandwidth_limit_mbps),
        show_sync_notifications: r.flag("show_sync_notifications", d.show_sync_notifications),
        max_cloud_backups_enabled: r.flag("max_cloud_backups_enabled", d.max_cloud_backups_enabled),
        max_cloud_backups_count: r.count("max_cloud_backups_count", d.max_cloud_backups_count),
        max_cloud_storage_enabled: r.flag("max_cloud_storage_enabled", d.max_cloud_storage_enabled),
        max_cloud_storage_gb: r.positive("max_cloud_storage_gb", d.max_cloud_storage_gb),
        smb: SmbSettings {
            enabled: r.flag("smb_enabled", d.smb.enabled),
            path: r.text("smb_path", &d.smb.path),
            use_credentials: r.flag("smb_use_credentials", d.smb.use_credentials),
            username: r.text("smb_username", &d.smb.username),
            auto_connect: r.flag("smb_auto_connect", d.smb.auto_connect),
        },
        ftp: FtpSettings {
            enabled: r.flag("ftp_enabled", d.ftp.enabled),
            host: r.text("ftp_host", &d.ftp.host),
            port: r.port("ftp_port", d.ftp.port),
            username: r.text("ftp_username", &d.ftp.username),
            base_path: r.text("ftp_base_path", &d.ftp.base_path),
            use_tls: r.flag("ftp_use_tls", d.ftp.use_tls),
            passive_mode: r.flag("ftp_passive_mode", d.ftp.passive_mode),
            auto_connect: r.flag("ftp_auto_connect", d.ftp.auto_connect),
            verify_ssl: ftp_verify_ssl,
        },
        webdav: WebDavSettings {
            enabled: r.flag("webdav_enabled", d.webdav.enabled),
            url: r.text("webdav_url", &d.webdav.url),
            username: r.text("webdav_username", &d.webdav.username),
            verify_ssl: r.flag("webdav_verify_ssl", d.webdav.verify_ssl),
            use_digest: r.flag("webdav_use_digest", d.webdav.use_digest),
            auto_connect: r.flag("webdav_auto_connect", d.webdav.auto_connect),
        },
        git: GitSettings {
            enabled: r.flag("git_enabled", d.git.enabled),
            repo_path: r.text("git_repo_path", &d.git.repo_path),
            remote_url: r.text("git_remote_url", &d.git.remote_url),
            branch: r.text("git_branch", &d.git.branch),
            auto_push: r.flag("git_auto_push", d.git.auto_push),
            auto_pull: r.flag("git_auto_pull", d.git.auto_pull),
            auto_connect: r.flag("git_auto_connect", d.git.auto_connect),
        },
        romm: RommSettings {
            url: r.text("romm_url", &d.romm.url),
            verify_ssl: r.flag("romm_verify_ssl", d.romm.verify_ssl),
            auto_connect: r.flag("romm_auto_connect", d.romm.auto_connect),
            links: r.links("romm_links"),
        },
        extra: map
            .iter()
            .filter(|(key, _)| {
                !KEY_ORDER.contains(&key.as_str())
                    && !SECRET_KINDS
                        .iter()
                        .any(|kind| kind.json_key() == key.as_str())
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        key_order: map.keys().cloned().collect(),
    };
    let mut invalid = r.invalid;
    invalid.sort();
    let mut clear_secrets = Vec::new();
    let mut had_secret_keys = false;
    for kind in SECRET_KINDS {
        if let Some(value) = map.get(kind.json_key()) {
            had_secret_keys = true;
            if let Some(text) = value.as_str().filter(|text| !text.is_empty()) {
                clear_secrets.push((kind, Secret::new(text)));
            }
        }
    }
    Ok(LoadedCloudSettings {
        settings,
        invalid,
        clear_secrets,
        had_secret_keys,
    })
}

/// A JSON number written like 3.x: `12` for whole numbers, `1.5` otherwise.
fn number_value(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        #[allow(clippy::cast_possible_truncation)]
        Value::Number(Number::from(n as i64))
    } else {
        Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

/// The text of `cloud_settings.json`: every 3.x key, never a password,
/// 4-space indent like 3.x `json.dump(..., indent=4)`. Keys keep the order
/// of the file that was read; new keys follow in the 3.x order.
pub fn write_cloud_settings(settings: &CloudSettings) -> String {
    let s = settings;
    let text = |t: &str| Value::String(t.to_owned());
    let mut known: Map<String, Value> = Map::new();
    let mut put = |key: &str, value: Value| {
        known.insert(key.to_owned(), value);
    };
    put(
        "auto_connect_on_startup",
        Value::Bool(s.auto_connect_on_startup),
    );
    put("auto_sync_on_startup", Value::Bool(s.auto_sync_on_startup));
    put("auto_sync_enabled", Value::Bool(s.auto_sync_enabled));
    put(
        "auto_sync_interval_hours",
        number_value(s.auto_sync_interval_hours),
    );
    put("sync_all_profiles", Value::Bool(s.sync_all_profiles));
    put(
        "bandwidth_limit_enabled",
        Value::Bool(s.bandwidth_limit_enabled),
    );
    put("bandwidth_limit_mbps", number_value(s.bandwidth_limit_mbps));
    put(
        "show_sync_notifications",
        Value::Bool(s.show_sync_notifications),
    );
    put(
        "max_cloud_backups_enabled",
        Value::Bool(s.max_cloud_backups_enabled),
    );
    put(
        "max_cloud_backups_count",
        Value::from(s.max_cloud_backups_count),
    );
    put(
        "max_cloud_storage_enabled",
        Value::Bool(s.max_cloud_storage_enabled),
    );
    put("max_cloud_storage_gb", number_value(s.max_cloud_storage_gb));
    put("active_provider", text(&s.active_provider));
    put("smb_enabled", Value::Bool(s.smb.enabled));
    put("smb_path", text(&s.smb.path));
    put("smb_use_credentials", Value::Bool(s.smb.use_credentials));
    put("smb_username", text(&s.smb.username));
    put("smb_auto_connect", Value::Bool(s.smb.auto_connect));
    put("ftp_enabled", Value::Bool(s.ftp.enabled));
    put("ftp_host", text(&s.ftp.host));
    put("ftp_port", Value::from(s.ftp.port));
    put("ftp_username", text(&s.ftp.username));
    put("ftp_base_path", text(&s.ftp.base_path));
    put("ftp_use_tls", Value::Bool(s.ftp.use_tls));
    put("ftp_passive_mode", Value::Bool(s.ftp.passive_mode));
    put("ftp_auto_connect", Value::Bool(s.ftp.auto_connect));
    if let Some(verify) = s.ftp.verify_ssl {
        put("ftp_verify_ssl", Value::Bool(verify));
    }
    put("webdav_enabled", Value::Bool(s.webdav.enabled));
    put("webdav_url", text(&s.webdav.url));
    put("webdav_username", text(&s.webdav.username));
    put("webdav_verify_ssl", Value::Bool(s.webdav.verify_ssl));
    put("webdav_use_digest", Value::Bool(s.webdav.use_digest));
    put("webdav_auto_connect", Value::Bool(s.webdav.auto_connect));
    put("git_enabled", Value::Bool(s.git.enabled));
    put("git_repo_path", text(&s.git.repo_path));
    put("git_remote_url", text(&s.git.remote_url));
    put("git_branch", text(&s.git.branch));
    put("git_auto_push", Value::Bool(s.git.auto_push));
    put("git_auto_pull", Value::Bool(s.git.auto_pull));
    put("git_auto_connect", Value::Bool(s.git.auto_connect));
    put("romm_url", text(&s.romm.url));
    put("romm_verify_ssl", Value::Bool(s.romm.verify_ssl));
    put("romm_auto_connect", Value::Bool(s.romm.auto_connect));
    let links = s.romm.links.iter();
    let links = links.map(|(folder, id)| (folder.clone(), Value::from(*id)));
    put("romm_links", Value::Object(links.collect()));

    let mut out = Map::new();
    for key in &s.key_order {
        if let Some(value) = known.remove(key) {
            out.insert(key.clone(), value);
        } else if let Some(value) = s.extra.get(key) {
            out.insert(key.clone(), value.clone());
        }
    }
    for key in KEY_ORDER {
        if let Some(value) = known.remove(*key) {
            out.insert((*key).to_owned(), value);
        }
    }
    for (key, value) in &s.extra {
        if !out.contains_key(key) {
            out.insert(key.clone(), value.clone());
        }
    }
    pretty(&Value::Object(out))
}

fn pretty(value: &Value) -> String {
    use serde::Serialize;
    let mut bytes = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut bytes, formatter);
    // Writing a `Value` into memory cannot fail.
    let _ = value.serialize(&mut serializer);
    String::from_utf8(bytes).unwrap_or_default()
}

/// What the first 4.0 opening did to a 3.x file with passwords in clear.
#[derive(Debug, Default)]
pub struct Migration {
    /// Passwords now in the keychain.
    pub moved: Vec<SecretKind>,
    /// Passwords removed from the file but not saved: the keychain did not
    /// work. The user must type them again (never kept in clear).
    pub not_saved: Vec<(SecretKind, SecretError)>,
    /// Copy of the 3.x files made before the change.
    pub backup_v3: Option<PathBuf>,
    /// The mirror had passwords and was cleaned.
    pub mirror_cleaned: bool,
}

/// The settings as found at startup.
#[derive(Debug)]
pub struct OpenedCloudSettings {
    pub settings: CloudSettings,
    /// Keys whose value could not be used.
    pub invalid: Vec<String>,
    /// The file was broken: it was copied to this path and defaults are used
    /// (3.x used the defaults and overwrote it at the next save).
    pub corrupt_copy: Option<PathBuf>,
    /// Set when passwords had to be moved out of the file.
    pub migration: Option<Migration>,
}

/// Reads `<config_dir>/cloud_settings.json` and, when it still holds
/// passwords (a 3.x file), moves them to `secrets` and saves the file and
/// the mirror without them. `mirror_dir` is `<backup folder>/.savestate`.
///
/// # Errors
/// The file cannot be read or rewritten (permissions), or another
/// SaveState holds the configuration lock.
pub fn open_cloud_settings(
    config_dir: &Path,
    mirror_dir: Option<&Path>,
    secrets: &dyn SecretStore,
    now: &ZonedDateTime,
) -> Result<OpenedCloudSettings, CloudSettingsError> {
    let path = config_dir.join(CLOUD_SETTINGS_FILE_NAME);
    let text = match fs::read(&path) {
        Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(CloudSettingsError::io(&path, error)),
    };
    let mut migration = None;
    let mirror_cleaned = clean_mirror(config_dir, mirror_dir);
    let Some(text) = text else {
        return Ok(OpenedCloudSettings {
            settings: CloudSettings::default(),
            invalid: Vec::new(),
            corrupt_copy: None,
            migration: mirror_cleaned.then(|| Migration {
                mirror_cleaned,
                ..Migration::default()
            }),
        });
    };
    let Ok(loaded) = read_cloud_settings(&text) else {
        let copy = copy_aside(&path).ok();
        return Ok(OpenedCloudSettings {
            settings: CloudSettings::default(),
            invalid: Vec::new(),
            corrupt_copy: copy,
            migration: None,
        });
    };
    if loaded.had_secret_keys {
        let mut done = Migration {
            mirror_cleaned,
            ..Migration::default()
        };
        // The keychain first: if saving the file failed afterwards, the
        // passwords would still be in it, never lost.
        for (kind, secret) in &loaded.clear_secrets {
            let Some(key) = loaded.settings.secret_key_for(*kind) else {
                continue;
            };
            match secrets.set(&key, secret) {
                Ok(()) => done.moved.push(*kind),
                Err(error) => done.not_saved.push((*kind, error)),
            }
        }
        let report = save_cloud_settings(config_dir, mirror_dir, &loaded.settings, now)?;
        done.backup_v3 = report.backup_v3;
        migration = Some(done);
    } else if mirror_cleaned {
        migration = Some(Migration {
            mirror_cleaned,
            ..Migration::default()
        });
    }
    Ok(OpenedCloudSettings {
        settings: loaded.settings,
        invalid: loaded.invalid,
        corrupt_copy: None,
        migration,
    })
}

/// What a save did.
#[derive(Debug, Default)]
pub struct CloudSaveReport {
    pub backup_v3: Option<PathBuf>,
    /// The main file is saved; only the mirror failed (as 3.x, a warning).
    pub mirror_error: Option<String>,
}

/// Saves `cloud_settings.json` and its mirror (3.x mirrors it into
/// `<backup folder>/.savestate/` when not portable; `mirror_dir` is that
/// folder, skipped when it is the configuration folder itself).
///
/// # Errors
/// The lock, the `backup-v3/` copy or the main file failed.
pub fn save_cloud_settings(
    config_dir: &Path,
    mirror_dir: Option<&Path>,
    settings: &CloudSettings,
    now: &ZonedDateTime,
) -> Result<CloudSaveReport, CloudSettingsError> {
    fs::create_dir_all(config_dir).map_err(|e| CloudSettingsError::io(config_dir, e))?;
    let _lock = lock(config_dir)?;
    let path = config_dir.join(CLOUD_SETTINGS_FILE_NAME);
    let backup_v3 = backup_3x_files(config_dir, now)
        .map_err(|e| CloudSettingsError::io(&config_dir.join(BACKUP_V3_DIR_NAME), e))?;
    let mut report = CloudSaveReport {
        backup_v3,
        mirror_error: None,
    };
    let text = write_cloud_settings(settings);
    write_atomic(&path, text.as_bytes(), Retry::DEFAULT)
        .map_err(|e| CloudSettingsError::io(&path, e))?;
    if let Some(mirror_dir) = mirror_dir.filter(|dir| !same_dir(dir, config_dir)) {
        let mirror = mirror_dir.join(CLOUD_SETTINGS_FILE_NAME);
        let result = fs::create_dir_all(mirror_dir)
            .and_then(|()| write_atomic(&mirror, text.as_bytes(), Retry::DEFAULT));
        if let Err(error) = result {
            report.mirror_error = Some(format!("{}: {error}", mirror.display()));
        }
    }
    Ok(report)
}

/// Removes passwords from the mirror file, in place. Returns true when it
/// had some.
fn clean_mirror(config_dir: &Path, mirror_dir: Option<&Path>) -> bool {
    let Some(mirror_dir) = mirror_dir.filter(|dir| !same_dir(dir, config_dir)) else {
        return false;
    };
    let mirror = mirror_dir.join(CLOUD_SETTINGS_FILE_NAME);
    let Ok(bytes) = fs::read(&mirror) else {
        return false;
    };
    let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    let before = map.len();
    for kind in SECRET_KINDS {
        map.remove(kind.json_key());
    }
    if map.len() == before {
        return false;
    }
    write_atomic(
        &mirror,
        pretty(&Value::Object(map)).as_bytes(),
        Retry::DEFAULT,
    )
    .is_ok()
}

/// `<name>.corrupt-<YYYYMMDD_HHMMSS>` with the time of the broken file, as
/// `ss-store` does for the other files.
fn copy_aside(path: &Path) -> io::Result<PathBuf> {
    let modified = fs::metadata(path)?.modified()?;
    let time = Timestamp::try_from(modified)
        .map_err(io::Error::other)?
        .to_zoned_datetime(jiff::tz::TimeZone::system());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".corrupt-{}", file_stamp(&time)));
    let copy = path.with_file_name(name);
    if !copy.exists() {
        fs::copy(path, &copy)?;
    }
    Ok(copy)
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// The same lock file `ss-store` takes while it saves.
fn lock(dir: &Path) -> Result<Option<File>, CloudSettingsError> {
    let path = dir.join(LOCK_FILE_NAME);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| CloudSettingsError::io(&path, e))?;
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => thread::sleep(LOCK_POLL),
            Err(TryLockError::WouldBlock) => {
                return Err(CloudSettingsError::Locked(dir.to_path_buf()));
            }
            Err(TryLockError::Error(error)) if error.kind() == io::ErrorKind::Unsupported => {
                return Ok(None);
            }
            Err(TryLockError::Error(error)) => return Err(CloudSettingsError::io(&path, error)),
        }
    }
}

#[cfg(test)]
mod tests;
