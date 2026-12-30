//! The six kinds of cloud storage and the name of their root folder.

use std::fmt;

/// Root folder of `WebDAV`, FTP and Git (3.x `APP_FOLDER_NAME` in
/// `webdav_provider.py`, `ftp_provider.py`, `git_provider.py`).
pub const ROOT_FOLDER_UNDERSCORE: &str = "SaveState_Backups";

/// Root folder of Google Drive and network folders (3.x
/// `google_drive_manager.py`, `smb_provider.py`).
pub const ROOT_FOLDER_SPACE: &str = "SaveState Backups";

/// `active_provider` in `cloud_settings.json` (3.x `ProviderType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    GoogleDrive,
    /// Network folder: SMB share, mapped drive or any local folder.
    Smb,
    Ftp,
    WebDav,
    Git,
    /// Saves of the games of a `RomM` library (new in 4.1).
    Romm,
}

impl ProviderKind {
    pub const ALL: [Self; 6] = [
        Self::GoogleDrive,
        Self::Smb,
        Self::Ftp,
        Self::WebDav,
        Self::Git,
        Self::Romm,
    ];

    /// The 3.x value (`google_drive`, `smb`, `ftp`, `webdav`, `git`), or
    /// `romm`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GoogleDrive => "google_drive",
            Self::Smb => "smb",
            Self::Ftp => "ftp",
            Self::WebDav => "webdav",
            Self::Git => "git",
            Self::Romm => "romm",
        }
    }

    /// Reads the 3.x value; spaces and case are ignored as in
    /// `cloud_sync_availability.is_provider_configured`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    /// The folder that holds one folder per profile. The two spellings are
    /// both 3.x and must not be "fixed": 4.0 would no longer see the
    /// backups 3.x and the Android app put there. `RomM` has no such folder:
    /// it is the one it makes for our saves inside each game.
    pub fn root_folder_name(self) -> &'static str {
        match self {
            Self::GoogleDrive | Self::Smb => ROOT_FOLDER_SPACE,
            Self::Ftp | Self::WebDav | Self::Git => ROOT_FOLDER_UNDERSCORE,
            Self::Romm => crate::providers::romm::EMULATOR,
        }
    }
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_folder_names_are_the_3x_ones() {
        assert_eq!(
            ProviderKind::GoogleDrive.root_folder_name(),
            "SaveState Backups"
        );
        assert_eq!(ProviderKind::Smb.root_folder_name(), "SaveState Backups");
        assert_eq!(ProviderKind::Ftp.root_folder_name(), "SaveState_Backups");
        assert_eq!(ProviderKind::WebDav.root_folder_name(), "SaveState_Backups");
        assert_eq!(ProviderKind::Git.root_folder_name(), "SaveState_Backups");
    }

    #[test]
    fn provider_values_round_trip() {
        for kind in ProviderKind::ALL {
            assert_eq!(ProviderKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(ProviderKind::parse(" WebDAV "), Some(ProviderKind::WebDav));
        assert_eq!(ProviderKind::parse("dropbox"), None);
    }
}
