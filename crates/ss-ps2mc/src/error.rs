//! Errors of the memory card crate. They carry data, not user text: the GUI
//! and the CLI write their own messages.

/// Why a memory card image cannot be read or changed. When an operation
/// that changes the card returns one of these, the card in memory is left
/// exactly as it was before the call.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CardError {
    #[error("not a PS2 memory card image")]
    NotACard,
    /// A layout value this crate does not accept (page size, cluster size,
    /// a card larger than any real one).
    #[error("unsupported memory card layout: {0}")]
    Unsupported(&'static str),
    #[error("the memory card image has {actual} bytes, its layout needs {expected}")]
    Truncated { expected: u64, actual: u64 },
    /// The file system on the card is damaged (the detail is for the log).
    #[error("the memory card is damaged: {0}")]
    Corrupt(String),
    #[error("no save folder {0:?} on the memory card")]
    FolderNotFound(String),
    #[error("{0:?} on the memory card is a file, not a folder")]
    NotAFolder(String),
    /// Names on a card are ASCII, at most 32 characters, without `/`.
    #[error("{0:?} cannot be used as a name on a memory card")]
    InvalidName(String),
    #[error("{0:?} is given twice, or both as a file and as a folder")]
    PathConflict(String),
    #[error("the memory card has no free space left for the save")]
    Full,
}

pub(crate) fn corrupt(detail: impl Into<String>) -> CardError {
    CardError::Corrupt(detail.into())
}
