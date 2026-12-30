//! From `cloud_settings.json` (and the keychain) to a ready provider
//! (3.x `provider_factory.py`).

use std::path::PathBuf;

use crate::error::CloudError;
use crate::google::GoogleSetup;
use crate::kind::ProviderKind;
use crate::provider::StorageProvider;
use crate::providers::Trust;
use crate::providers::ftp::{FtpOptions, FtpProvider};
use crate::providers::gdrive::{GoogleDriveOptions, GoogleDriveProvider};
use crate::providers::git::{GitOptions, GitProvider};
use crate::providers::romm::{RommOptions, RommProvider};
use crate::providers::smb::{SmbCredentials, SmbProvider, parse_share_path};
use crate::providers::webdav::{WebDavOptions, WebDavProvider};
use crate::secrets::{Secret, SecretKey, SecretStore};
use crate::settings::{CloudSettings, RommSettings};

/// Everything a provider needs, password included. Built by
/// [`provider_config`]; fields are public so tests can point a provider
/// at a local server.
#[derive(Debug, Clone)]
pub enum ProviderConfig {
    Smb {
        path: String,
        /// `Some` when "use credentials" is ticked.
        username: Option<String>,
        password: Option<Secret>,
    },
    Ftp(FtpOptions),
    WebDav(WebDavOptions),
    Git(GitOptions),
    GoogleDrive(GoogleDriveOptions),
    Romm(RommOptions),
}

impl ProviderConfig {
    pub fn kind(&self) -> ProviderKind {
        match self {
            Self::GoogleDrive(_) => ProviderKind::GoogleDrive,
            Self::Smb { .. } => ProviderKind::Smb,
            Self::Ftp(_) => ProviderKind::Ftp,
            Self::WebDav(_) => ProviderKind::WebDav,
            Self::Git(_) => ProviderKind::Git,
            Self::Romm(_) => ProviderKind::Romm,
        }
    }

    /// A folder of this computer the provider writes into (the network
    /// folder when it is a local path or mapped drive, the Git working
    /// tree), for the caller's checks. `None` for a server or a share.
    pub fn local_folder(&self) -> Option<PathBuf> {
        match self {
            Self::Smb { path, .. } if parse_share_path(path).is_none() => {
                Some(PathBuf::from(path.trim()))
            }
            Self::Git(options) => Some(options.repo_path.clone()),
            _ => None,
        }
    }
}

/// The configuration of `kind` from the settings, with its password from
/// `secrets`. Google Drive uses the real Google and the client compiled
/// into this build.
///
/// # Errors
/// A required field empty, a password needed but not stored (Google
/// Drive: no sign-in stored), no Google client in this build, the keychain
/// not readable.
pub fn provider_config(
    settings: &CloudSettings,
    kind: ProviderKind,
    secrets: &dyn SecretStore,
) -> Result<ProviderConfig, CloudError> {
    provider_config_with(settings, kind, secrets, &GoogleSetup::default())
}

/// [`provider_config`] with another Google setup (tests: a local fake
/// server and client).
///
/// # Errors
/// As [`provider_config`].
pub fn provider_config_with(
    settings: &CloudSettings,
    kind: ProviderKind,
    secrets: &dyn SecretStore,
    google: &GoogleSetup,
) -> Result<ProviderConfig, CloudError> {
    let password = |kind: ProviderKind| -> Result<Option<Secret>, CloudError> {
        match settings.secret_key(kind) {
            Some(key) => Ok(secrets.get(&key)?),
            None => Ok(None),
        }
    };
    match kind {
        ProviderKind::GoogleDrive => {
            let client = google.client()?;
            // 3.x's `google_drive_token.pickle` is never read: until the
            // first 4.0 sign-in there is no token and the user is asked.
            let refresh_token = secrets
                .get(&SecretKey::google_drive(&client.client_id))?
                .ok_or(CloudError::LoginNeeded(kind))?;
            Ok(ProviderConfig::GoogleDrive(GoogleDriveOptions {
                setup: google.clone(),
                refresh_token,
                chunk_size: None,
            }))
        }
        ProviderKind::Smb => {
            let smb = &settings.smb;
            if smb.path.trim().is_empty() {
                return Err(CloudError::NotConfigured(kind, "smb_path"));
            }
            let (username, password) = if smb.use_credentials {
                (Some(smb.username.trim().to_owned()), password(kind)?)
            } else {
                (None, None)
            };
            Ok(ProviderConfig::Smb {
                path: smb.path.trim().to_owned(),
                username,
                password,
            })
        }
        ProviderKind::Ftp => {
            let ftp = &settings.ftp;
            if ftp.host.trim().is_empty() {
                return Err(CloudError::NotConfigured(kind, "ftp_host"));
            }
            let user = ftp.username.trim();
            let password = password(kind)?;
            if password.is_none() && !user.is_empty() && !user.eq_ignore_ascii_case("anonymous") {
                return Err(CloudError::MissingPassword(kind));
            }
            Ok(ProviderConfig::Ftp(FtpOptions {
                host: ftp.host.trim().to_owned(),
                port: ftp.port,
                username: user.to_owned(),
                password,
                base_path: ftp.base_path.trim().to_owned(),
                use_tls: ftp.use_tls,
                passive: ftp.passive_mode,
                trust: if ftp.verifies_certificate() {
                    Trust::System
                } else {
                    Trust::Nothing
                },
            }))
        }
        ProviderKind::WebDav => {
            let webdav = &settings.webdav;
            if webdav.url.trim().is_empty() {
                return Err(CloudError::NotConfigured(kind, "webdav_url"));
            }
            let user = webdav.username.trim();
            let password = password(kind)?;
            if password.is_none() && !user.is_empty() {
                return Err(CloudError::MissingPassword(kind));
            }
            Ok(ProviderConfig::WebDav(WebDavOptions {
                url: webdav.url.trim().to_owned(),
                username: user.to_owned(),
                password,
                use_digest: webdav.use_digest,
                trust: if webdav.verify_ssl {
                    Trust::System
                } else {
                    Trust::Nothing
                },
            }))
        }
        ProviderKind::Git => {
            let git = &settings.git;
            if git.repo_path.trim().is_empty() {
                return Err(CloudError::NotConfigured(kind, "git_repo_path"));
            }
            Ok(ProviderConfig::Git(GitOptions {
                repo_path: expand_home(git.repo_path.trim()),
                remote_url: git.remote_url.trim().to_owned(),
                branch: git.branch.trim().to_owned(),
                auto_push: git.auto_push,
                auto_pull: git.auto_pull,
            }))
        }
        ProviderKind::Romm => romm_config(&settings.romm, || password(kind)),
    }
}

/// `token` is asked only when there is an address.
fn romm_config(
    romm: &RommSettings,
    token: impl FnOnce() -> Result<Option<Secret>, CloudError>,
) -> Result<ProviderConfig, CloudError> {
    let kind = ProviderKind::Romm;
    if romm.url.trim().is_empty() {
        return Err(CloudError::NotConfigured(kind, "romm_url"));
    }
    Ok(ProviderConfig::Romm(RommOptions {
        url: romm.url.trim().to_owned(),
        token: token()?.ok_or(CloudError::MissingPassword(kind))?,
        links: romm.links.clone(),
        trust: if romm.verify_ssl {
            Trust::System
        } else {
            Trust::Nothing
        },
    }))
}

/// A provider for `config`, not connected yet.
pub fn open_provider(config: ProviderConfig) -> Box<dyn StorageProvider> {
    match config {
        ProviderConfig::Smb {
            path,
            username,
            password,
        } => Box::new(SmbProvider::new(
            &path,
            username.map(|username| SmbCredentials { username, password }),
        )),
        ProviderConfig::Ftp(options) => Box::new(FtpProvider::new(options)),
        ProviderConfig::WebDav(options) => Box::new(WebDavProvider::new(options)),
        ProviderConfig::Git(options) => Box::new(GitProvider::new(options)),
        ProviderConfig::GoogleDrive(options) => Box::new(GoogleDriveProvider::new(options)),
        ProviderConfig::Romm(options) => Box::new(RommProvider::new(options)),
    }
}

/// `~/x` and `~\x` in the user's home folder (3.x `os.path.expanduser`).
fn expand_home(path: &str) -> PathBuf {
    let rest = path
        .strip_prefix("~/")
        .or_else(|| path.strip_prefix("~\\"))
        .or_else(|| (path == "~").then_some(""));
    if let Some(rest) = rest
        && let Some(home) = std::env::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::{MemorySecretStore, SecretKey};
    use crate::settings::read_cloud_settings;

    fn settings(json: &str) -> CloudSettings {
        read_cloud_settings(json).unwrap().settings
    }

    #[test]
    fn passwords_come_from_the_keychain() {
        let s = settings(r#"{"ftp_host": "nas", "ftp_username": "bob"}"#);
        let store = MemorySecretStore::new();
        assert!(matches!(
            provider_config(&s, ProviderKind::Ftp, &store),
            Err(CloudError::MissingPassword(ProviderKind::Ftp))
        ));
        store
            .set(&SecretKey::ftp("bob", "nas", 21), &Secret::new("pw"))
            .unwrap();
        let ProviderConfig::Ftp(ftp) = provider_config(&s, ProviderKind::Ftp, &store).unwrap()
        else {
            panic!("FTP expected");
        };
        assert_eq!(ftp.password.unwrap().expose(), "pw");
        assert!(matches!(ftp.trust, Trust::Nothing), "3.x file: no check");
    }

    #[test]
    fn anonymous_ftp_needs_no_password() {
        let s = settings(r#"{"ftp_host": "nas"}"#);
        let config = provider_config(&s, ProviderKind::Ftp, &MemorySecretStore::new());
        assert!(config.is_ok());
    }

    #[test]
    fn missing_fields_and_google_drive() {
        let s = settings("{}");
        let store = MemorySecretStore::new();
        for kind in [
            ProviderKind::Smb,
            ProviderKind::Ftp,
            ProviderKind::WebDav,
            ProviderKind::Git,
            ProviderKind::Romm,
        ] {
            assert!(matches!(
                provider_config(&s, kind, &store),
                Err(CloudError::NotConfigured(..))
            ));
        }
        let no_client = GoogleSetup {
            client: None,
            ..GoogleSetup::default()
        };
        assert!(matches!(
            provider_config_with(&s, ProviderKind::GoogleDrive, &store, &no_client),
            Err(CloudError::NoGoogleClient)
        ));
    }

    #[test]
    fn google_drive_needs_a_sign_in() {
        let s = settings("{}");
        let store = MemorySecretStore::new();
        let client = crate::google::GoogleClient {
            client_id: "id-1".to_owned(),
            client_secret: Secret::new("s"),
        };
        let google = GoogleSetup {
            client: Some(client),
            ..GoogleSetup::default()
        };
        assert!(matches!(
            provider_config_with(&s, ProviderKind::GoogleDrive, &store, &google),
            Err(CloudError::LoginNeeded(ProviderKind::GoogleDrive))
        ));
        store
            .set(&SecretKey::google_drive("id-1"), &Secret::new("refresh"))
            .unwrap();
        let ProviderConfig::GoogleDrive(options) =
            provider_config_with(&s, ProviderKind::GoogleDrive, &store, &google).unwrap()
        else {
            panic!("Google Drive expected");
        };
        assert_eq!(options.refresh_token.expose(), "refresh");
        // A token of another client (a developer build) is not used.
        let other = GoogleSetup {
            client: Some(crate::google::GoogleClient {
                client_id: "id-2".to_owned(),
                client_secret: Secret::new("s"),
            }),
            ..GoogleSetup::default()
        };
        assert!(matches!(
            provider_config_with(&s, ProviderKind::GoogleDrive, &store, &other),
            Err(CloudError::LoginNeeded(_))
        ));
    }

    #[test]
    fn local_folders_are_reported_for_checks() {
        let store = MemorySecretStore::new();
        let share = settings(r#"{"smb_path": "\\\\nas\\backups"}"#);
        let config = provider_config(&share, ProviderKind::Smb, &store).unwrap();
        assert_eq!(config.local_folder(), None);
        let local = settings(r#"{"smb_path": "Z:\\backups"}"#);
        let config = provider_config(&local, ProviderKind::Smb, &store).unwrap();
        assert_eq!(config.local_folder(), Some(PathBuf::from("Z:\\backups")));
        let git = settings(r#"{"git_repo_path": "/srv/repo"}"#);
        let config = provider_config(&git, ProviderKind::Git, &store).unwrap();
        assert_eq!(config.local_folder(), Some(PathBuf::from("/srv/repo")));
    }

    #[test]
    fn home_is_expanded() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(expand_home("~/repo"), home.join("repo"));
        assert_eq!(expand_home("/srv/repo"), PathBuf::from("/srv/repo"));
    }
}
