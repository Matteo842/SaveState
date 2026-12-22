//! One error type for the whole crate. Each variant stands for one
//! exception class of the 3.x `xemu_lab`, and the messages are the same
//! text, so the parity tests can compare them with the Python ones.

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The image does not follow the QCOW2 format (`QCOW2FormatError`).
    #[error("{0}")]
    Qcow2Format(String),
    /// The image uses a QCOW2 feature this code does not handle safely
    /// (`UnsupportedQCOW2Feature`).
    #[error("{0}")]
    Qcow2Unsupported(String),
    /// A write was refused or failed (`QCOW2WriteError`).
    #[error("{0}")]
    Qcow2Write(String),
    /// An argument out of range (Python `ValueError`), for example a read
    /// past the end of the guest disk.
    #[error("{0}")]
    Value(String),
    /// The FATX structures are not valid (`FATXFormatError`).
    #[error("{0}")]
    FatxFormat(String),
    /// A FATX cluster or offset outside the partition (`FATXBoundsError`).
    #[error("{0}")]
    FatxBounds(String),
    /// A FATX file was expected and a directory was found, or the reverse.
    #[error("{0}")]
    FatxKind(String),
    /// The backup could not be made or read (`BackupError`).
    #[error("{0}")]
    Backup(String),
    /// The cluster remap is not possible (`RemapError`).
    #[error("{0}")]
    Remap(String),
    /// The restore was refused or failed (`RestoreError`).
    #[error("{0}")]
    Restore(String),
    /// The restore failed and the disk could not be put back as it was: it
    /// must not be used (3.x: a `RestoreError` too, only the text differs).
    #[error("{0}")]
    RestoreNotUndone(String),
    /// A safety check refused the operation (`SafetyError`).
    #[error("{0}")]
    Safety(String),
    /// The system could not read or write a file.
    #[error("{0}")]
    Io(#[from] io::Error),
}

impl Error {
    /// The name of the matching 3.x exception class, for the parity tests.
    pub fn python_class(&self) -> &'static str {
        match self {
            Self::Qcow2Format(_) => "QCOW2FormatError",
            Self::Qcow2Unsupported(_) => "UnsupportedQCOW2Feature",
            Self::Qcow2Write(_) => "QCOW2WriteError",
            Self::Value(_) => "ValueError",
            Self::FatxFormat(_) => "FATXFormatError",
            Self::FatxBounds(_) => "FATXBoundsError",
            Self::FatxKind(_) => "IsADirectoryError",
            Self::Backup(_) => "BackupError",
            Self::Remap(_) => "RemapError",
            Self::Restore(_) | Self::RestoreNotUndone(_) => "RestoreError",
            Self::Safety(_) => "SafetyError",
            Self::Io(_) => "OSError",
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
