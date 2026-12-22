//! Errors of the service. Like the crates below it, an error carries data;
//! [`ServiceError::view`] turns it into a stable code plus English details
//! for the GUI, which picks the translated headline from the code.

use std::io;
use std::path::PathBuf;

use serde::Serialize;
use ss_engine::{PlanError, ProfileError, XemuError};
use ss_store::{LocationError, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("cannot find the configuration folder: {0}")]
    Location(#[from] LocationError),
    /// One backup or restore at a time, as in 3.x.
    #[error("another backup or restore is running")]
    Busy,
    /// The text is what was asked for: an id, a name (`--backup`) or a
    /// backup folder (cloud link), so the message names none of them.
    #[error("no profile {0:?}")]
    UnknownProfile(String),
    /// A write outside the sandbox folder was refused (development safety
    /// net: the GUI must never touch real saves or real backups by mistake).
    #[error("{path} is outside the sandbox folder {root}")]
    OutsideSandbox { path: PathBuf, root: PathBuf },
    #[error("{0} is not a backup of this profile")]
    NotABackupOfProfile(PathBuf),
    #[error("{0} is locked: unlock it first")]
    LockedBackup(PathBuf),
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Store(#[from] StoreError),
    /// New profile: "A profile named '{0}' already exists."
    #[error("a profile named {0:?} already exists")]
    ProfileExists(String),
    #[error("the profile name is empty")]
    ProfileNameEmpty,
    /// New Profile: nothing usable is left of the typed name.
    #[error("the profile name {0:?} has only characters that cannot be used")]
    InvalidProfileName(String),
    /// New profile: "The path cannot be empty."
    #[error("the save path is empty")]
    PathEmpty,
    /// New profile: a drive root is not a save folder.
    #[error("{0} is a drive root")]
    PathIsRoot(PathBuf),
    /// New profile: the save folder (or file) does not exist.
    #[error("{0} does not exist")]
    PathNotFound(PathBuf),
    /// Edit Profile: the save path is the backup folder or inside it.
    #[error("{0} is inside the backup folder")]
    PathInsideBackupFolder(PathBuf),
    /// The picked icon is not a picture, or the program has no icon.
    #[error(transparent)]
    Icon(#[from] ss_platform::game_icon::IconError),
    /// A value the page sent is out of range (the 3.x setting name).
    #[error("invalid value for {0}")]
    InvalidValue(&'static str),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The cloud provider or the keychain failed (`code` says which way).
    #[error(transparent)]
    Cloud(#[from] ss_cloud::CloudError),
    /// `cloud_settings.json` cannot be read or written.
    #[error(transparent)]
    CloudSettings(#[from] ss_cloud::CloudSettingsError),
    /// A cloud folder cannot be linked to the profile.
    #[error(transparent)]
    CloudLink(#[from] ss_cloud::link::LinkError),
    /// An automatic backup found no backup folder (a drive not plugged in,
    /// a share not mounted). It never creates it: on an unmounted Linux
    /// drive that would fill the system disk.
    #[error("the backup folder {0} does not exist")]
    BackupFolderMissing(PathBuf),
    /// Another automatic backup already runs on this configuration (the
    /// GUI or another command line).
    #[error("automatic backup already runs for this configuration ({0})")]
    AutoBackupRunning(PathBuf),
    /// "When the game is closed" without a program to watch.
    #[error("no game process to watch was chosen")]
    NoGameProcess,
    #[error(transparent)]
    ProcessList(#[from] ss_platform::process::ProcessError),
    /// The program the shortcuts and scripts launch was not found.
    #[error(transparent)]
    AppExe(#[from] ss_platform::exe::AppExeError),
    #[error("cannot find the desktop folder")]
    NoDesktopFolder,
    #[error(transparent)]
    Shortcut(#[from] ss_platform::shortcut::ShortcutError),
    #[error(transparent)]
    Autostart(#[from] ss_platform::autostart::AutostartError),
    /// A system setting cannot be changed while a sandbox guards the writes.
    #[error("{0} cannot be changed with a sandbox")]
    NotWithSandbox(&'static str),
    #[error(transparent)]
    OpenFolder(#[from] ss_platform::open::OpenError),
    /// None of the save paths of the profile exists.
    #[error("no save folder of {0:?} exists")]
    SaveFolderMissing(String),
    /// Checking or installing an update of SaveState failed.
    #[error(transparent)]
    Update(#[from] ss_updater::UpdateError),
    /// A group was needed (group edit).
    #[error("{0:?} is not a group")]
    NotAGroup(String),
    /// "Cannot add group '{0}' to another group".
    #[error("{0:?} is a group: a group cannot be inside a group")]
    NestedGroup(String),
    /// "Profile '{0}' is already a member of group '{1}'".
    #[error("{profile:?} is already in the group {group:?}")]
    AlreadyInGroup { profile: String, group: String },
    /// "At least one profile must be selected for the group".
    #[error("a group needs at least one profile")]
    GroupWithoutMembers,
    /// The Steam window: no Steam on this computer.
    #[error("Steam was not found")]
    SteamNotFound,
    /// The Steam window: the game was uninstalled in the meantime.
    #[error("the Steam game {0} is not installed")]
    SteamGameNotInstalled(String),
    /// Importing the configuration from the `.savestate` mirror, or
    /// switching portable mode, cannot be done (the reason in English).
    #[error("{0}")]
    Config(String),
}

/// What the GUI receives when a command fails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorView {
    /// Stable name of the error kind, for example `"busy"`.
    pub code: &'static str,
    /// One English sentence (the detail under the translated headline).
    pub message: String,
    /// One line per path or file the error is about.
    pub details: Vec<String>,
}

impl ServiceError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Location(_) => "location",
            Self::Busy => "busy",
            Self::UnknownProfile(_) => "unknownProfile",
            Self::OutsideSandbox { .. } => "outsideSandbox",
            Self::NotABackupOfProfile(_) => "notABackup",
            Self::LockedBackup(_) => "lockedBackup",
            Self::Plan(_) => "plan",
            Self::Profile(problem) => profile_code(problem),
            Self::Store(_) => "store",
            Self::ProfileExists(_) => "profileExists",
            Self::ProfileNameEmpty => "profileNameEmpty",
            Self::InvalidProfileName(_) => "invalidProfileName",
            Self::PathEmpty => "pathEmpty",
            Self::PathIsRoot(_) => "pathIsRoot",
            Self::PathNotFound(_) => "pathNotFound",
            Self::PathInsideBackupFolder(_) => "pathInsideBackup",
            Self::Icon(_) => "icon",
            Self::InvalidValue(_) => "invalidValue",
            Self::Io { .. } => "io",
            Self::Cloud(error) => error.code(),
            Self::CloudSettings(_) => "cloudSettings",
            Self::CloudLink(error) => error.code(),
            Self::BackupFolderMissing(_) => "backupFolderMissing",
            Self::AutoBackupRunning(_) => "autoBackupRunning",
            Self::NoGameProcess => "noGameProcess",
            Self::ProcessList(ss_platform::process::ProcessError::Unsupported) => {
                "processListUnsupported"
            }
            Self::ProcessList(_) => "processList",
            Self::AppExe(_) => "appExeNotFound",
            Self::NoDesktopFolder => "noDesktopFolder",
            Self::Shortcut(_) => "shortcut",
            Self::Autostart(ss_platform::autostart::AutostartError::Unsupported(_)) => {
                "autostartUnsupported"
            }
            Self::Autostart(_) => "autostart",
            Self::NotWithSandbox(_) => "notWithSandbox",
            Self::OpenFolder(_) => "openFolder",
            Self::SaveFolderMissing(_) => "folderNotFound",
            Self::Update(error) => error.code(),
            Self::NotAGroup(_) => "notAGroup",
            Self::NestedGroup(_) => "nestedGroup",
            Self::AlreadyInGroup { .. } => "alreadyInGroup",
            Self::GroupWithoutMembers => "groupWithoutMembers",
            Self::SteamNotFound => "steamNotFound",
            Self::SteamGameNotInstalled(_) => "steamGameNotInstalled",
            Self::Config(_) => "config",
        }
    }

    /// For the user; also writes the error in the log, so every failure the
    /// window or the command line shows is there too.
    pub fn view(&self) -> ErrorView {
        let view = self.quiet_view();
        crate::log::error(view.code, &view.message, &view.details);
        view
    }

    /// The same for something that is no failure, such as a choice this
    /// system does not have: not in the log.
    pub fn quiet_view(&self) -> ErrorView {
        let details = match self {
            Self::Profile(problem) => profile_details(problem),
            Self::CloudLink(error) => error.details(),
            // The page puts these into the 3.x sentence.
            Self::ProfileExists(name)
            | Self::InvalidProfileName(name)
            | Self::SteamGameNotInstalled(name) => vec![name.clone()],
            Self::PathIsRoot(path)
            | Self::PathNotFound(path)
            | Self::PathInsideBackupFolder(path)
            | Self::BackupFolderMissing(path) => vec![path.display().to_string()],
            _ => Vec::new(),
        };
        ErrorView {
            code: self.code(),
            message: self.to_string(),
            details,
        }
    }
}

/// Stable code of an engine problem with one profile.
pub(crate) fn profile_code(problem: &ProfileError) -> &'static str {
    match problem {
        ProfileError::UnknownProfile(_) => "unknownProfile",
        ProfileError::IsAGroup => "isAGroup",
        ProfileError::NestedGroup => "nestedGroup",
        ProfileError::EmptyGroup => "emptyGroup",
        ProfileError::HandlerMissing(_) => "handlerMissing",
        ProfileError::BackupFolder(_) => "backupFolder",
        ProfileError::PathsMissing(_) => "pathsMissing",
        ProfileError::Path { .. } => "path",
        ProfileError::InsideBackupFolder { .. } => "insideBackupFolder",
        ProfileError::ContainsBackupFolder { .. } => "containsBackupFolder",
        ProfileError::Sources(_) => "sources",
        ProfileError::Unreadable(_) => "unreadable",
        ProfileError::NoFiles => "noFiles",
        ProfileError::TooBig { .. } => "tooBig",
        ProfileError::NotEnoughSpace { .. } => "notEnoughSpace",
        ProfileError::SpaceUnknown { .. } => "spaceUnknown",
        ProfileError::NoBackup => "noBackup",
        ProfileError::List { .. } => "list",
        ProfileError::Restore(_) => "restore",
        ProfileError::Card { .. } => "card",
        ProfileError::Xemu(XemuError::Running) => "xemuRunning",
        ProfileError::Xemu(_) => "xemu",
        ProfileError::Ymir(_) => "ymir",
        ProfileError::LooseArchive(_) => "looseArchive",
    }
}

/// The paths or files an engine problem is about, one per line.
pub(crate) fn profile_details(problem: &ProfileError) -> Vec<String> {
    match problem {
        ProfileError::PathsMissing(paths) => paths
            .iter()
            .map(|path| path.display().to_string())
            .collect(),
        ProfileError::Unreadable(files) => files
            .iter()
            .map(|file| format!("{}: {}", file.path.display(), file.error))
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_paths_are_listed_one_per_line() {
        let error = ServiceError::Profile(ProfileError::PathsMissing(vec![
            PathBuf::from("a"),
            PathBuf::from("b"),
        ]));
        let view = error.view();
        assert_eq!(view.code, "pathsMissing");
        assert_eq!(view.details, ["a", "b"]);
    }
}
