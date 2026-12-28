//! Errors of the updater. Each has a stable [`UpdateError::code`] for the
//! GUI, which picks the translated sentence; the English text is the
//! detail.

use std::io;
use std::path::PathBuf;

use crate::install::{Manager, NotInstallable};
use crate::release::AssetProblem;

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// `releases/latest` answered 404: no stable release yet.
    #[error("no release is published yet")]
    NoRelease,
    #[error("GitHub refused the request for now (rate limit); try again later")]
    RateLimited,
    #[error("the connection timed out")]
    Timeout,
    #[error("{url}: {message}")]
    Network { url: String, message: String },
    #[error("{url} answered HTTP {status}")]
    Status { url: String, status: u16 },
    /// Not https, or (test builds) not on this computer.
    #[error("refused address {0}")]
    RefusedAddress(String),
    #[error("unexpected answer from GitHub: {0}")]
    BadAnswer(String),
    /// The newest release's tag is not a version: never offered (3.x
    /// offered any different tag).
    #[error("the release tag {0:?} is not a version")]
    UnknownVersion(String),
    #[error(transparent)]
    Asset(#[from] AssetProblem),
    #[error(transparent)]
    NotInstallable(#[from] NotInstallable),
    /// The build has no release public key (`SAVESTATE_MINISIGN_PUBLIC_KEY`
    /// was not set when it was compiled).
    #[error(
        "this build has no update signing key (SAVESTATE_MINISIGN_PUBLIC_KEY was not set at build time): updates cannot be verified"
    )]
    NoPublicKey,
    #[error("the update signing key of this build is not valid: {0}")]
    BadPublicKey(String),
    #[error("the signature of {file} is not valid: {reason}")]
    BadSignature { file: String, reason: String },
    /// The signature is valid but was made for another file name (the
    /// trusted comment says `file:<name>`).
    #[error("the signature was made for {signed:?}, not for {file}")]
    WrongFile { file: String, signed: String },
    #[error("download incomplete: {received} of {expected} bytes")]
    SizeMismatch { expected: u64, received: u64 },
    #[error("the file is too big ({size} bytes)")]
    TooBig { size: u64 },
    #[error("download cancelled")]
    Cancelled,
    #[error("the zip has no {0}")]
    ProgramNotInZip(&'static str),
    #[error("the zip cannot be read: {0}")]
    BadZip(String),
    /// Windows: the new `SaveState.exe` has no valid Authenticode signature.
    #[error("the new program has no valid Windows signature (WinVerifyTrust 0x{status:08X})")]
    Authenticode { status: u32 },
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The new version did not start; the old one was put back.
    #[error("the new version did not start ({0}); the previous version was put back")]
    DidNotStart(String),
    /// The swap failed and the old program could not be put back either:
    /// it is still there under the other name.
    #[error(
        "the update failed and the previous program could not be put back: it is at {backup} ({message})"
    )]
    RollbackFailed { backup: PathBuf, message: String },
}

impl UpdateError {
    /// Stable name of the error kind.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoRelease => "updateNoRelease",
            Self::RateLimited => "updateRateLimited",
            Self::Timeout | Self::Network { .. } | Self::Status { .. } => "updateNetwork",
            Self::RefusedAddress(_) => "updateRefusedAddress",
            Self::BadAnswer(_) => "updateBadAnswer",
            Self::UnknownVersion(_) => "updateUnknownVersion",
            Self::Asset(AssetProblem::Missing(_)) => "updateNoAsset",
            Self::Asset(AssetProblem::Unsigned(_)) => "updateUnsigned",
            Self::NotInstallable(NotInstallable::Managed {
                manager: Manager::MicrosoftStore,
            }) => "updateStore",
            Self::NotInstallable(NotInstallable::Managed {
                manager: Manager::Flatpak,
            }) => "updateFlatpak",
            Self::NotInstallable(NotInstallable::Managed { .. }) => "updateManaged",
            Self::NotInstallable(_) => "updateNotInstallable",
            Self::NoPublicKey | Self::BadPublicKey(_) => "updateNoKey",
            Self::BadSignature { .. } | Self::WrongFile { .. } => "updateBadSignature",
            Self::SizeMismatch { .. } | Self::TooBig { .. } => "updateIncomplete",
            Self::Cancelled => "updateCancelled",
            Self::ProgramNotInZip(_) | Self::BadZip(_) => "updateBadZip",
            Self::Authenticode { .. } => "updateAuthenticode",
            Self::Io { .. } => "updateIo",
            Self::DidNotStart(_) => "updateDidNotStart",
            Self::RollbackFailed { .. } => "updateRollbackFailed",
        }
    }
}
