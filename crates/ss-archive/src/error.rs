//! Errors of the backup format. Each one carries the data the GUI needs to
//! build its own message; no user text is built here.

use std::io;
use std::path::{Path, PathBuf};

/// A file that could not be read for the backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableFile {
    pub path: PathBuf,
    /// The system error, for the log and the details view.
    pub error: String,
}

impl UnreadableFile {
    pub(crate) fn new(path: &Path, error: &io::Error) -> Self {
        Self {
            path: path.to_path_buf(),
            error: error.to_string(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("source path not found: {0}")]
    SourceMissing(PathBuf),
    #[error("cannot open source path {path}: {source}")]
    SourceUnreadable {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{0}: the name cannot be stored in a zip (not valid Unicode)")]
    UnsupportedName(PathBuf),
    /// Unlike 3.x, a file that cannot be read stops the backup; the list
    /// holds every such file, not only the first one.
    #[error("{} file(s) could not be read; no backup was written", .0.len())]
    Unreadable(Vec<UnreadableFile>),
    /// Unlike 3.x, a backup with no file at all is not written: it would
    /// count in the rotation and push out a good backup.
    #[error("there is no file to back up")]
    NoFiles,
    #[error("{first} and {second} would have the same name in the backup")]
    ConflictingPaths { first: String, second: String },
    #[error("a backup with this name already exists: {0}")]
    AlreadyExists(PathBuf),
    #[error("backup cancelled")]
    Cancelled,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{path}: {source}")]
    Zip {
        path: PathBuf,
        #[source]
        source: zip::result::ZipError,
    },
    /// The archive just written does not read back as written.
    #[error("{path} failed verification: {detail}")]
    Verify { path: PathBuf, detail: String },
}

/// Something left behind while undoing a failed restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackProblem {
    pub path: PathBuf,
    pub detail: String,
}

/// Why a restore did not happen. Every error before [`RestoreError::Swap`]
/// leaves the saves exactly as they were.
#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error("cannot open the backup {path}: {source}")]
    Open {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{path} is not a readable zip: {source}")]
    NotAZip {
        path: PathBuf,
        #[source]
        source: zip::result::ZipError,
    },
    #[error("there is no destination to restore to")]
    NoDestinations,
    #[error("{0} is not a full path")]
    NotAbsolute(PathBuf),
    #[error("{0} is the root of a disk and cannot be replaced")]
    DestinationIsRoot(PathBuf),
    #[error("{0} is listed twice")]
    DuplicateDestination(PathBuf),
    #[error("{first} and {second} are one inside the other")]
    OverlappingDestinations { first: PathBuf, second: PathBuf },
    #[error("the backup {archive} is inside {destination}, which the restore replaces")]
    ArchiveInsideDestination {
        archive: PathBuf,
        destination: PathBuf,
    },
    /// A name that could write outside the destination (Zip Slip) or that
    /// this system cannot store safely.
    #[error("unsafe name in the backup: {0}")]
    UnsafeEntry(String),
    #[error("the name {0} appears twice in the backup")]
    DuplicateEntry(String),
    #[error("the backup lists the same name twice")]
    DuplicateNames,
    #[error("the backup has no save files")]
    NoFiles,
    /// Made by another handler (an emulator): the generic restore does not
    /// know its layout.
    #[error("the backup was made by the {0} handler")]
    UnsupportedHandler(String),
    #[error(
        "the backup has {sources} path(s) and the profile {destinations}, with different names: \
         cannot tell which goes where"
    )]
    NoMapping { sources: usize, destinations: usize },
    #[error("the backup has no files for {0}")]
    NothingFor(PathBuf),
    #[error(
        "{} file(s) in the backup belong to no destination, for example {}",
        .0.len(),
        .0.first().map_or("", String::as_str)
    )]
    UnmappedEntries(Vec<String>),
    #[error("{0} in the backup fits more than one destination")]
    AmbiguousEntry(String),
    #[error("{0} is a file, but the backup has a folder for it")]
    FolderOverFile(PathBuf),
    #[error("{0} is a folder, but the backup has a single file for it")]
    FileOverFolder(PathBuf),
    #[error("{entry} in the backup is damaged: {detail}")]
    Damaged { entry: String, detail: String },
    #[error("restore cancelled; the saves were not changed")]
    Cancelled,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The new saves could not be put in place (often: the game is running
    /// and holds a file). Everything was put back as it was.
    #[error("could not replace {destination}: {source}; the saves were put back as they were")]
    Swap {
        destination: PathBuf,
        #[source]
        source: io::Error,
    },
    /// As [`RestoreError::Swap`], but putting things back failed too: the
    /// paths in `problems` need a look.
    #[error(
        "could not replace {destination}: {source}; {} problem(s) while putting the saves back",
        .problems.len()
    )]
    SwapNotUndone {
        destination: PathBuf,
        #[source]
        source: io::Error,
        problems: Vec<RollbackProblem>,
    },
}
