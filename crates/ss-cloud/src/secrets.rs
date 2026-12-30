//! Passwords live in the system keychain (Windows Credential Manager,
//! Secret Service on Linux), never in `cloud_settings.json` or the log
//! (`02-architettura-rust.md` rule 8).
//!
//! An entry is tied to the server it belongs to: the key holds the provider,
//! the user and the host (or URL or share). If `cloud_settings.json` is
//! changed to point at another server, the stored password is not sent
//! there; the user is asked again.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use keyring_core::{CredentialStore, Entry};

/// Service name of every SaveState entry in the keychain.
pub const KEYCHAIN_SERVICE: &str = "SaveState";

/// A password. `Debug` never shows it, and the filter of the log knows its
/// text from the moment it exists (`ss_log::redact`): it cannot end up in a
/// log by accident, not even inside the error text of a server.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        ss_log::redact::remember(&value);
        Self(value)
    }

    /// The password itself: only for the provider that sends it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// Which password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKind {
    FtpPassword,
    WebDavPassword,
    SmbPassword,
    /// The Google Drive refresh token (3.x kept it in a pickle file,
    /// `google_drive_token.pickle`, which 4.0 never reads).
    GoogleDriveToken,
    /// A client API token of `RomM` (new in 4.1).
    RommToken,
}

impl SecretKind {
    /// The 3.x key in `cloud_settings.json` (`smb_password` was never
    /// written by 3.x but older versions may have it). The Google token was
    /// never in that file: its name here is only a label.
    pub fn json_key(self) -> &'static str {
        match self {
            Self::FtpPassword => "ftp_password",
            Self::WebDavPassword => "webdav_password",
            Self::SmbPassword => "smb_password",
            Self::GoogleDriveToken => "google_drive_token",
            Self::RommToken => "romm_token",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::FtpPassword => "ftp",
            Self::WebDavPassword => "webdav",
            Self::SmbPassword => "smb",
            Self::GoogleDriveToken => "google_drive",
            Self::RommToken => "romm",
        }
    }
}

/// A keychain entry: the password `kind` for `account` (user and server).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SecretKey {
    pub kind: SecretKind,
    pub account: String,
}

impl SecretKey {
    /// `ftp:<user>@<host>:<port>`.
    pub fn ftp(user: &str, host: &str, port: u16) -> Self {
        Self {
            kind: SecretKind::FtpPassword,
            account: format!("{}@{}:{port}", user.trim(), host.trim().to_lowercase()),
        }
    }

    /// `webdav:<user>@<url>` (the URL without a final `/`).
    pub fn webdav(user: &str, url: &str) -> Self {
        Self {
            kind: SecretKind::WebDavPassword,
            account: format!("{}@{}", user.trim(), url.trim().trim_end_matches('/')),
        }
    }

    /// `smb:<user>@<share path>`.
    pub fn smb(user: &str, path: &str) -> Self {
        Self {
            kind: SecretKind::SmbPassword,
            account: format!("{}@{}", user.trim(), path.trim()),
        }
    }

    /// `romm:<url>` (the URL without a final `/`): the token says who the
    /// user is.
    pub fn romm(url: &str) -> Self {
        Self {
            kind: SecretKind::RommToken,
            account: url.trim().trim_end_matches('/').to_owned(),
        }
    }

    /// `google_drive:<OAuth client ID>`: a token belongs to the client that
    /// asked for it, so a developer build with another client never picks
    /// up (or overwrites) the token of the release build.
    pub fn google_drive(client_id: &str) -> Self {
        Self {
            kind: SecretKind::GoogleDriveToken,
            account: client_id.trim().to_owned(),
        }
    }

    /// The user name of the keychain entry.
    pub fn entry_name(&self) -> String {
        format!("{}:{}", self.kind.prefix(), self.account)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    /// No keychain on this system (some minimal Linux sessions). Then the
    /// password is asked every time and never saved in clear.
    #[error("the system keychain is not available: {0}")]
    Unavailable(String),
    #[error("the system keychain failed: {0}")]
    Failed(String),
}

/// Where passwords are kept. Tests use [`MemorySecretStore`]; they never
/// touch the real keychain.
pub trait SecretStore: Send + Sync {
    /// The stored password, `None` if there is none.
    ///
    /// # Errors
    /// The keychain cannot be used.
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError>;

    /// Stores (or replaces) a password.
    ///
    /// # Errors
    /// The keychain cannot be used.
    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError>;

    /// Removes a password; no error when there is none.
    ///
    /// # Errors
    /// The keychain cannot be used.
    fn delete(&self, key: &SecretKey) -> Result<(), SecretError>;
}

/// Passwords in memory only, for tests and for a session without keychain.
#[derive(Default)]
pub struct MemorySecretStore(Mutex<HashMap<String, Secret>>);

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Secret>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Number of stored passwords (tests).
    pub fn len(&self) -> usize {
        self.map().len()
    }

    pub fn is_empty(&self) -> bool {
        self.map().is_empty()
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        Ok(self.map().get(&key.entry_name()).cloned())
    }

    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        self.map().insert(key.entry_name(), secret.clone());
        Ok(())
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        self.map().remove(&key.entry_name());
        Ok(())
    }
}

/// The system keychain.
pub struct KeychainSecretStore {
    store: Arc<CredentialStore>,
}

impl KeychainSecretStore {
    /// Opens the keychain of this system.
    ///
    /// # Errors
    /// [`SecretError::Unavailable`] when the system has none (or on a
    /// system 4.0 does not support).
    pub fn open() -> Result<Self, SecretError> {
        Ok(Self {
            store: system_store()?,
        })
    }

    fn entry(&self, key: &SecretKey) -> Result<Entry, SecretError> {
        Entry::new_in_store(&self.store, KEYCHAIN_SERVICE, &key.entry_name()).map_err(convert)
    }
}

#[cfg(windows)]
fn system_store() -> Result<Arc<CredentialStore>, SecretError> {
    let store: Arc<CredentialStore> = windows_native_keyring_store::Store::new()
        .map_err(|error| SecretError::Unavailable(error.to_string()))?;
    Ok(store)
}

#[cfg(target_os = "linux")]
fn system_store() -> Result<Arc<CredentialStore>, SecretError> {
    let store: Arc<CredentialStore> = zbus_secret_service_keyring_store::Store::new()
        .map_err(|error| SecretError::Unavailable(error.to_string()))?;
    Ok(store)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system_store() -> Result<Arc<CredentialStore>, SecretError> {
    Err(SecretError::Unavailable(
        "no keychain support on this system".to_owned(),
    ))
}

fn convert(error: keyring_core::Error) -> SecretError {
    match error {
        keyring_core::Error::NoStorageAccess(_) | keyring_core::Error::NoDefaultStore => {
            SecretError::Unavailable(error.to_string())
        }
        other => SecretError::Failed(other.to_string()),
    }
}

impl SecretStore for KeychainSecretStore {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        match self.entry(key)?.get_password() {
            Ok(password) => Ok(Some(Secret(password))),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(error) => Err(convert(error)),
        }
    }

    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        self.entry(key)?
            .set_password(secret.expose())
            .map_err(convert)
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(error) => Err(convert(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_never_show_in_debug() {
        let secret = Secret::new("hunter2");
        assert_eq!(format!("{secret:?}"), "Secret(***)");
        assert_eq!(secret.expose(), "hunter2");
    }

    #[test]
    fn keys_are_tied_to_the_server() {
        let a = SecretKey::ftp("bob", "NAS.local", 21);
        assert_eq!(a.entry_name(), "ftp:bob@nas.local:21");
        assert_ne!(a, SecretKey::ftp("bob", "evil.example", 21));
        assert_eq!(
            SecretKey::webdav("bob", "https://c.example/dav/").entry_name(),
            "webdav:bob@https://c.example/dav"
        );
    }

    #[test]
    fn memory_store_round_trip() {
        let store = MemorySecretStore::new();
        let key = SecretKey::webdav("u", "https://x");
        assert_eq!(store.get(&key).unwrap(), None);
        store.set(&key, &Secret::new("p")).unwrap();
        assert_eq!(store.get(&key).unwrap(), Some(Secret::new("p")));
        store.delete(&key).unwrap();
        store.delete(&key).unwrap();
        assert!(store.is_empty());
    }
}
