//! Errors of the backup RAM crate. They carry data, not user text: the GUI
//! and the CLI write their own messages.

/// Why a backup RAM image or a save file cannot be read or changed. When
/// an operation that changes the backup RAM returns one of these, the
/// backup RAM in memory is left exactly as it was before the call.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BupError {
    /// Not 32 KiB, 512 KiB, 1, 2 or 4 MiB (or twice that, interleaved).
    #[error("{0} bytes is not the size of a Saturn backup RAM")]
    UnknownSize(u64),
    /// The first block is not `BackUpRam Format` repeated, or the second
    /// block is not empty. Ymir formats such an image (erasing it) when it
    /// starts, so nothing in it can be trusted.
    #[error("not a formatted Saturn backup RAM")]
    NotFormatted,
    /// A save on the backup RAM is damaged (the detail is for the log).
    #[error("the backup RAM is damaged: {0}")]
    Damaged(String),
    #[error("no save {0:?} in the backup RAM")]
    SaveNotFound(String),
    #[error("the save {0:?} is already in the backup RAM")]
    SaveExists(String),
    #[error("the save needs {needed} blocks of the backup RAM, {available} are free")]
    NoSpace { needed: u64, available: u64 },
    /// Neither a `.bup` (`Vmem`) nor a `.ymbup` (`YmBP`) file.
    #[error("not a Saturn save file (.bup or .ymbup)")]
    NotASaveFile,
    #[error("the save file is cut short: {expected} bytes needed, {actual} found")]
    Truncated { expected: u64, actual: u64 },
    /// A save without a name cannot be found again on the backup RAM.
    #[error("the save file has no name")]
    NoName,
    /// The backup RAM written in memory did not read back as expected.
    /// Never seen; the check is there so a bug cannot reach the disk.
    #[error("the new backup RAM did not pass the check: {0}")]
    WriteCheck(String),
}
