//! The [`StorageProvider`] trait: what every kind of cloud storage does.
//!
//! The trait is blocking: a provider runs on a worker thread of the caller
//! (the GUI, the scheduler or the CLI), one operation at a time. Cancel,
//! progress and the bandwidth limit are applied by the caller to the
//! reader/writer it passes in, so providers stay small.

use std::io::{Read, Write};

use jiff::Timestamp;
use ss_model::FolderName;

use crate::error::CloudError;
use crate::kind::ProviderKind;

/// A file in a remote profile folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFile {
    pub name: String,
    pub size: u64,
    /// Time the server reports, when it reports one.
    pub modified: Option<Timestamp>,
}

/// A folder in the root folder: normally one profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFolder {
    /// The name as the server has it (it may not be a valid name here:
    /// see [`crate::is_safe_remote_name`]).
    pub name: String,
    /// Plain files only, every name (also non-backups).
    pub files: Vec<RemoteFile>,
}

impl RemoteFolder {
    /// Total size of the files.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    pub fn file(&self, name: &str) -> Option<&RemoteFile> {
        self.files.iter().find(|file| file.name == name)
    }
}

/// Space on the server, as far as it says (3.x `get_storage_info`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quota {
    pub total: Option<u64>,
    pub used: Option<u64>,
    pub free: Option<u64>,
    /// Space taken by the SaveState root folder, when known without a
    /// full listing (network folder, Git).
    pub app_usage: Option<u64>,
}

/// One kind of cloud storage, configured and ready to connect.
///
/// Every path is `<root>/<folder>/<file>`: `<root>` is
/// [`ProviderKind::root_folder_name`], `<folder>` a profile's backup folder.
/// Writes go to `<file>.tmp` first and become `<file>` only when complete,
/// so an interrupted upload never looks like a backup (3.x wrote the final
/// name directly). Google Drive gets the same result from its resumable
/// upload, where the file appears only when the last byte has arrived.
pub trait StorageProvider: Send {
    fn kind(&self) -> ProviderKind;

    /// Where the backups go, for messages (no password in it).
    fn target(&self) -> String;

    /// Connects and creates the root folder if it is missing (3.x
    /// `connect`). Calling it again reconnects.
    ///
    /// # Errors
    /// Server unreachable, login refused, root folder not creatable.
    fn connect(&mut self) -> Result<(), CloudError>;

    /// Whether backups of `folder` have a place there. `RomM` needs a game
    /// for each folder; the others make a folder for any profile.
    fn accepts(&self, _folder: &FolderName) -> bool {
        true
    }

    /// Every folder of the root folder with its files.
    ///
    /// # Errors
    /// The listing failed.
    fn list(&mut self) -> Result<Vec<RemoteFolder>, CloudError>;

    /// One folder, or `None` when it does not exist.
    ///
    /// # Errors
    /// The listing failed.
    fn list_folder(&mut self, folder: &FolderName) -> Result<Option<RemoteFolder>, CloudError>;

    /// Stores `size` bytes from `body` as `<folder>/<name>`, creating the
    /// folder, replacing a file with that name.
    ///
    /// # Errors
    /// The transfer failed or `body` returned an error (cancel).
    fn upload(
        &mut self,
        folder: &FolderName,
        name: &str,
        body: &mut dyn Read,
        size: u64,
    ) -> Result<(), CloudError>;

    /// Writes `<folder>/<file>` into `out`.
    ///
    /// # Errors
    /// The transfer failed or `out` returned an error (cancel).
    fn download(
        &mut self,
        folder: &FolderName,
        file: &RemoteFile,
        out: &mut dyn Write,
    ) -> Result<(), CloudError>;

    /// Deletes one file.
    ///
    /// # Errors
    /// The server refused.
    fn delete_file(&mut self, folder: &FolderName, name: &str) -> Result<(), CloudError>;

    /// Deletes a profile folder with everything in it (3.x
    /// `delete_cloud_backup`).
    ///
    /// # Errors
    /// The folder does not exist or the server refused.
    fn delete_folder(&mut self, folder: &FolderName) -> Result<(), CloudError>;

    /// Space on the server, `None` when the server does not tell.
    ///
    /// # Errors
    /// The request failed.
    fn quota(&mut self) -> Result<Option<Quota>, CloudError>;

    /// Called once after a batch of changes. Git commits and pushes here;
    /// the others have nothing to do.
    ///
    /// # Errors
    /// The commit or push failed.
    fn finish(&mut self, _message: &str) -> Result<(), CloudError> {
        Ok(())
    }
}
