//! Cloud storage of the backups (`cloud_utils/` in 3.x).
//!
//! - [`StorageProvider`]: one trait for every place backups can go (`WebDAV`,
//!   FTP/FTPS, network folder, Git, Google Drive, `RomM`). A provider
//!   only lists, sends, fetches and deletes files; everything else is shared.
//! - Remote layout identical to 3.x: `<root>/<profile backup folder>/<zip>`,
//!   where `<root>` is `SaveState_Backups` or `SaveState Backups` depending
//!   on the provider ([`ProviderKind::root_folder_name`]). 3.x, 4.0 and the
//!   Android app share the same cloud.
//! - [`CloudSettings`]: `cloud_settings.json` with the 3.x keys. Passwords
//!   never go into the file or the log: they live in the system keychain
//!   behind [`SecretStore`]. A 3.x file with passwords in clear is migrated.
//! - [`sync::plan`]: a pure function that decides what to upload, download
//!   and delete; [`sync::execute`] runs the plan with progress, cancel and
//!   the bandwidth limit.
//! - [`link`]: a downloaded backup folder bound to a profile
//!   (`profile_linking.py`).
//!
//! Every intended difference from 3.x has a `differs_from_3x_*` test.

mod error;
mod factory;
pub mod google;
mod kind;
pub mod link;
mod names;
mod provider;
pub mod providers;
mod secrets;
mod settings;
pub mod sync;
mod transfer;

pub use error::{CloudError, redact_url};
pub use factory::{ProviderConfig, open_provider, provider_config, provider_config_with};
pub use kind::{ProviderKind, ROOT_FOLDER_SPACE, ROOT_FOLDER_UNDERSCORE};
pub use names::{is_safe_remote_name, is_transfer_file};
pub use provider::{Quota, RemoteFile, RemoteFolder, StorageProvider};
pub use secrets::{
    KeychainSecretStore, MemorySecretStore, Secret, SecretError, SecretKey, SecretKind, SecretStore,
};
pub use settings::{
    CLOUD_SETTINGS_FILE_NAME, CloudSaveReport, CloudSettings, CloudSettingsError, FtpSettings,
    GitSettings, LoadedCloudSettings, Migration, OpenedCloudSettings, RommSettings, SmbSettings,
    WebDavSettings, open_cloud_settings, read_cloud_settings, save_cloud_settings,
    write_cloud_settings,
};
pub use transfer::{CancelToken, NoProgress, Progress};
