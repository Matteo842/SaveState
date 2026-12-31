//! Errors of the service. Like the crates below it, an error carries data;
//! [`ServiceError::view`] turns it into a stable code plus English details
//! for the GUI, which picks the translated headline from the code.

use std::io;
use std::path::PathBuf;

use serde::Serialize;
use ss_archive::{ArchiveError, RestoreError, UnreadableFile};
use ss_engine::{
    CardError, LooseArchiveError, PlanError, ProfileError, RestoreFailure, XemuDiskError,
    XemuError, YmirError,
};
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
    /// "Find Games": the Steam game was uninstalled in the meantime.
    #[error("the Steam game {0} is not installed")]
    SteamGameNotInstalled(String),
    /// A theme file longer than a theme can be; it was not read.
    #[error("{0} is too big for a theme")]
    ThemeTooBig(PathBuf),
    /// Not a plain file with text in it, or a name no theme can have.
    #[error("{0} is not a theme file")]
    NotATheme(PathBuf),
    #[error("there are already {0} themes")]
    TooManyThemes(usize),
    /// The list of the save folders was not downloaded, or is not a list.
    #[error("the list of save folders was not updated: {0}")]
    SaveList(String),
    /// Importing the configuration from the `.savestate` mirror, or
    /// switching portable mode, cannot be done (the reason in English, for
    /// the log).
    #[error("{reason}")]
    Config {
        problem: ConfigRefusal,
        reason: String,
    },
}

/// Why the configuration cannot be imported or moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigRefusal {
    /// There is no copy of the configuration in the backup folder.
    NoCopy,
    /// The copy in the backup folder cannot be read.
    BrokenCopy,
    /// Portable mode cannot be used from here.
    PortableUnavailable,
    /// The configuration is already in the place that was asked for.
    AlreadyThere,
    /// Anything else.
    Other,
}

impl ConfigRefusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::NoCopy => "configNoCopy",
            Self::BrokenCopy => "configBrokenCopy",
            Self::PortableUnavailable => "configPortableUnavailable",
            Self::AlreadyThere => "configAlreadyThere",
            Self::Other => "config",
        }
    }
}

pub(crate) fn config_error(problem: ConfigRefusal, reason: impl Into<String>) -> ServiceError {
    ServiceError::Config {
        problem,
        reason: reason.into(),
    }
}

/// What the GUI receives when a command fails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorView {
    /// Stable name of the error kind, for example `"busy"`.
    pub code: &'static str,
    /// One English sentence for the log and the command line. The window
    /// never shows it: its words come from `code`.
    pub message: String,
    /// One line per path or file the error is about.
    pub details: Vec<String>,
    /// The sizes in bytes the text of `code` names, in its order.
    pub sizes: Vec<u64>,
}

impl ErrorView {
    /// An error with a code and the technical sentence only.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: Vec::new(),
            sizes: Vec::new(),
        }
    }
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
            Self::SaveList(_) => "saveList",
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
            Self::SteamGameNotInstalled(_) => "steamGameNotInstalled",
            Self::ThemeTooBig(_) => "themeTooBig",
            Self::NotATheme(_) => "notATheme",
            Self::TooManyThemes(_) => "themeTooMany",
            Self::Config { problem, .. } => problem.code(),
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
            sizes: match self {
                Self::Profile(problem) => profile_sizes(problem),
                _ => Vec::new(),
            },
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
        ProfileError::Sources(problem) => archive_code(problem),
        ProfileError::Unreadable(_) => "unreadable",
        ProfileError::NoFiles => "noFiles",
        ProfileError::TooBig { .. } => "tooBig",
        ProfileError::NotEnoughSpace { .. } => "notEnoughSpace",
        ProfileError::SpaceUnknown { .. } => "spaceUnknown",
        ProfileError::NoBackup => "noBackup",
        ProfileError::List { .. } => "list",
        ProfileError::Restore(problem) => restore_code(problem),
        ProfileError::Card { source, .. } => card_code(source),
        ProfileError::Xemu(problem) => xemu_code(problem),
        ProfileError::Ymir(problem) => ymir_code(problem),
        ProfileError::LooseArchive(problem) => match problem {
            LooseArchiveError::NoManifest
            | LooseArchiveError::BadManifest(_)
            | LooseArchiveError::NoPaths => "looseNoPlace",
            LooseArchiveError::OtherSystem(_) => "looseOtherSystem",
            LooseArchiveError::EmulatorBackup(_) => "looseEmulator",
        },
    }
}

/// Stable code of a backup that was not written.
pub(crate) fn archive_code(problem: &ArchiveError) -> &'static str {
    match problem {
        ArchiveError::SourceMissing(_) => "pathsMissing",
        ArchiveError::SourceUnreadable { .. } | ArchiveError::Unreadable(_) => "unreadable",
        ArchiveError::UnsupportedName(_) => "badFileName",
        ArchiveError::NoFiles => "noFiles",
        ArchiveError::Cancelled => "cancelled",
        ArchiveError::ConflictingPaths { .. }
        | ArchiveError::AlreadyExists(_)
        | ArchiveError::Io { .. }
        | ArchiveError::Zip { .. }
        | ArchiveError::Verify { .. } => "archive",
    }
}

/// Stable code of a backup that cannot be restored, or was not.
pub(crate) fn restore_code(problem: &RestoreError) -> &'static str {
    match problem {
        RestoreError::Open { .. }
        | RestoreError::NotAZip { .. }
        | RestoreError::UnsafeEntry(_)
        | RestoreError::DuplicateEntry(_)
        | RestoreError::DuplicateNames
        | RestoreError::NoFiles
        | RestoreError::Damaged { .. } => "backupDamaged",
        RestoreError::UnsupportedHandler(_)
        | RestoreError::NoMapping { .. }
        | RestoreError::NothingFor(_)
        | RestoreError::UnmappedEntries(_)
        | RestoreError::AmbiguousEntry(_)
        | RestoreError::FolderOverFile(_)
        | RestoreError::FileOverFolder(_) => "backupMismatch",
        RestoreError::NoDestinations
        | RestoreError::NotAbsolute(_)
        | RestoreError::DestinationIsRoot(_)
        | RestoreError::DuplicateDestination(_)
        | RestoreError::OverlappingDestinations { .. }
        | RestoreError::ArchiveInsideDestination { .. } => "restorePaths",
        RestoreError::Cancelled => "cancelled",
        RestoreError::Io { .. } => "restore",
        RestoreError::Swap { .. } => "savesInUse",
        RestoreError::SwapNotUndone { .. } => "restoreNotUndone",
    }
}

/// Stable code of a planned restore that did not happen.
pub(crate) fn restore_failure_code(problem: &RestoreFailure) -> &'static str {
    match problem {
        RestoreFailure::Archive(problem) => restore_code(problem),
        RestoreFailure::Card { source, .. } => card_code(source),
        RestoreFailure::Io { .. } => "restore",
        RestoreFailure::Xemu(problem) => xemu_code(problem),
        RestoreFailure::Ymir(problem) => ymir_code(problem),
    }
}

/// The paths a failed restore is about: the ones that need a look.
pub(crate) fn restore_failure_details(problem: &RestoreFailure) -> Vec<String> {
    match problem {
        RestoreFailure::Archive(RestoreError::SwapNotUndone { problems, .. }) => problems
            .iter()
            .map(|problem| {
                tracing::error!(
                    "Not put back: {}: {}",
                    problem.path.display(),
                    problem.detail
                );
                problem.path.display().to_string()
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn card_code(problem: &CardError) -> &'static str {
    match problem {
        CardError::Full => "cardFull",
        CardError::FolderNotFound(_) => "cardNoSave",
        _ => "card",
    }
}

fn xemu_code(problem: &XemuError) -> &'static str {
    match problem {
        XemuError::Running => "xemuRunning",
        XemuError::TitleMismatch { .. } => "backupMismatch",
        XemuError::Backup { .. } => "backupDamaged",
        XemuError::Disk {
            source: XemuDiskError::RestoreNotUndone(_),
            ..
        } => "xemuNotUndone",
        XemuError::Disk { .. } => "xemu",
    }
}

fn ymir_code(problem: &YmirError) -> &'static str {
    match problem {
        YmirError::SaveMismatch { .. } => "backupMismatch",
        YmirError::Backup { .. } => "backupDamaged",
        YmirError::BackupRam { .. } => "ymir",
    }
}

/// The sizes in bytes an engine problem is about, in the order of its text.
pub(crate) fn profile_sizes(problem: &ProfileError) -> Vec<u64> {
    match problem {
        ProfileError::TooBig { bytes, limit } => vec![*bytes, *limit],
        ProfileError::NotEnoughSpace {
            available, needed, ..
        } => vec![*needed, *available],
        _ => Vec::new(),
    }
}

/// The files that could not be read. Why goes into the log only: the
/// system says it in its own words.
pub(crate) fn unreadable_paths(files: &[UnreadableFile]) -> Vec<String> {
    files
        .iter()
        .map(|file| {
            tracing::warn!("Cannot read {}: {}", file.path.display(), file.error);
            file.path.display().to_string()
        })
        .collect()
}

/// The paths or files an engine problem is about, one per line.
pub(crate) fn profile_details(problem: &ProfileError) -> Vec<String> {
    match problem {
        ProfileError::PathsMissing(paths) => paths
            .iter()
            .map(|path| path.display().to_string())
            .collect(),
        ProfileError::Unreadable(files)
        | ProfileError::Sources(ArchiveError::Unreadable(files)) => unreadable_paths(files),
        ProfileError::Path { path, .. }
        | ProfileError::Sources(
            ArchiveError::SourceMissing(path)
            | ArchiveError::SourceUnreadable { path, .. }
            | ArchiveError::UnsupportedName(path),
        )
        | ProfileError::InsideBackupFolder { path, .. }
        | ProfileError::ContainsBackupFolder { path, .. } => vec![path.display().to_string()],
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
        assert_eq!(view.sizes, Vec::<u64>::new());
    }

    #[test]
    fn sizes_travel_as_bytes_in_the_order_of_the_text() {
        let too_big = ServiceError::Profile(ProfileError::TooBig {
            bytes: 750 << 20,
            limit: 500 << 20,
        });
        assert_eq!(too_big.quiet_view().sizes, [750 << 20, 500 << 20]);
        let no_space = ServiceError::Profile(ProfileError::NotEnoughSpace {
            folder: PathBuf::from("a"),
            available: 1,
            needed: 2,
        });
        assert_eq!(no_space.quiet_view().sizes, [2, 1]);
    }

    #[test]
    fn a_failed_restore_says_what_the_user_can_do() {
        let in_use = RestoreFailure::Archive(RestoreError::Swap {
            destination: PathBuf::from("a"),
            source: io::Error::other("in use"),
        });
        assert_eq!(restore_failure_code(&in_use), "savesInUse");
        let halfway = RestoreFailure::Archive(RestoreError::SwapNotUndone {
            destination: PathBuf::from("a"),
            source: io::Error::other("in use"),
            problems: vec![ss_archive::RollbackProblem {
                path: PathBuf::from("b"),
                detail: "in use".to_owned(),
            }],
        });
        assert_eq!(restore_failure_code(&halfway), "restoreNotUndone");
        assert_eq!(restore_failure_details(&halfway), ["b"]);
        // The disk of xemu is broken: "cannot be used" would not be enough.
        let xemu = |source| {
            RestoreFailure::Xemu(XemuError::Disk {
                path: PathBuf::from("a"),
                source,
            })
        };
        let undone = xemu(XemuDiskError::Restore("undone".to_owned()));
        assert_eq!(restore_failure_code(&undone), "xemu");
        let broken = xemu(XemuDiskError::RestoreNotUndone("not undone".to_owned()));
        assert_eq!(restore_failure_code(&broken), "xemuNotUndone");
    }
}
