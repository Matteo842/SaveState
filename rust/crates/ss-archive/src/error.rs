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
