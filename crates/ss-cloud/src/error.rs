//! Errors of the cloud code. They carry data, never a password: a URL is
//! shown without its `user:password@` part ([`redact_url`]).

use std::io;
use std::path::PathBuf;

use crate::kind::ProviderKind;
use crate::secrets::SecretError;

#[derive(Debug, thiserror::Error)]
pub enum CloudError {
    /// A required field of `cloud_settings.json` is empty (host, URL, path).
    #[error("{0} is not configured ({1} is empty)")]
    NotConfigured(ProviderKind, &'static str),
    /// Not usable in this build.
    #[error("{0} is not available in this version")]
    NotAvailable(ProviderKind),
    /// This build was compiled without the Google OAuth client (a developer
    /// build without `SAVESTATE_GOOGLE_CLIENT_SECRET_JSON`).
    #[error(
        "this build has no Google client ID, so Google Drive cannot be used (set SAVESTATE_GOOGLE_CLIENT_SECRET_JSON when building)"
    )]
    NoGoogleClient,
    /// No sign-in stored, or the stored one was revoked or expired: the
    /// user must sign in again (Google Drive).
    #[error("sign in to {0} first")]
    LoginNeeded(ProviderKind),
    /// The sign-in in the browser did not complete.
    #[error("sign-in failed: {0}")]
    LoginFailed(String),
    /// Nobody answered in the browser in time.
    #[error(
        "timed out waiting for the browser; if it shows a failed 127.0.0.1 page, paste its full address"
    )]
    LoginTimedOut,
    /// The user (or Google) said no on the consent page.
    #[error("Google did not authorize SaveState ({0})")]
    LoginDenied(String),
    /// Signed in, but the box for Google Drive was not ticked.
    #[error("access to Google Drive was not allowed: sign in again and tick the Drive permission")]
    LoginWithoutDrive,
    #[error("cannot reach {target}: {detail}")]
    Connect { target: String, detail: String },
    #[error("{target} refused the user name or password")]
    Auth { target: String },
    /// Signed in, but not allowed to do this (`RomM`: the token lacks a
    /// permission; before 5.x also a wrong token).
    #[error("{target} does not give this token every permission it needs")]
    Forbidden { target: String },
    /// The file is above the upload limit of the server.
    #[error("{0} is larger than the server accepts")]
    TooLarge(String),
    /// `RomM`: the backup folder has no game to put its backups on.
    #[error("{0} is not linked to a game")]
    NotLinked(String),
    #[error("the TLS certificate of {target} is not trusted: {detail}")]
    Certificate { target: String, detail: String },
    /// The server answered something else than expected.
    #[error("{operation}: the server answered {answer}")]
    Server { operation: String, answer: String },
    #[error("{0} does not exist on the server")]
    NotFound(String),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// A name from the server that cannot be a file or folder here.
    #[error("the remote name {0:?} cannot be used on this computer")]
    UnsafeName(String),
    /// The password is needed and not in the keychain.
    #[error("no password stored for {0}")]
    MissingPassword(ProviderKind),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error("git {command}: {detail}")]
    Git { command: String, detail: String },
    /// A downloaded file is not the same size as on the server, or not a
    /// readable zip: the local file was not replaced.
    #[error("{name}: downloaded file is damaged ({detail})")]
    DamagedDownload { name: String, detail: String },
    #[error("cancelled")]
    Cancelled,
}

impl CloudError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    #[allow(clippy::needless_pass_by_value)] // any status or error type
    pub(crate) fn server(operation: impl Into<String>, answer: impl ToString) -> Self {
        Self::Server {
            operation: operation.into(),
            answer: answer.to_string(),
        }
    }

    /// A stable code for the GUI, which picks the translated text from it.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured(..) => "cloudNotConfigured",
            Self::NotAvailable(_) => "cloudNotAvailable",
            Self::NoGoogleClient => "cloudNoGoogleClient",
            Self::LoginNeeded(_) => "cloudLoginNeeded",
            Self::LoginFailed(_) => "cloudLoginFailed",
            Self::LoginTimedOut => "cloudLoginTimedOut",
            Self::LoginDenied(_) => "cloudLoginDenied",
            Self::LoginWithoutDrive => "cloudLoginWithoutDrive",
            Self::Connect { .. } => "cloudConnect",
            Self::Auth { .. } => "cloudAuth",
            Self::Forbidden { .. } => "cloudForbidden",
            Self::TooLarge(_) => "cloudTooLarge",
            Self::NotLinked(_) => "cloudNotLinked",
            Self::Certificate { .. } => "cloudCertificate",
            Self::Server { .. } => "cloudServer",
            Self::NotFound(_) => "cloudNotFound",
            Self::Io { .. } => "cloudIo",
            Self::UnsafeName(_) => "cloudUnsafeName",
            Self::MissingPassword(_) => "cloudMissingPassword",
            Self::Secret(_) => "cloudKeychain",
            Self::Git { .. } => "cloudGit",
            Self::DamagedDownload { .. } => "cloudDamagedDownload",
            Self::Cancelled => "cancelled",
        }
    }
}

/// `url` without the `user:password@` part, for messages and logs.
/// 3.x wrote the FTP configuration with its password into the log
/// (`cloud_panel.py:2402`).
pub fn redact_url(url: &str) -> String {
    let (scheme, rest) = match url.find("://") {
        Some(at) => url.split_at(at + 3),
        None => ("", url),
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..host_end].rfind('@') {
        Some(at) => format!("{scheme}***@{}", &rest[at + 1..]),
        None => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_lose_their_credentials() {
        assert_eq!(
            redact_url("https://bob:secret@cloud.example/dav/"),
            "https://***@cloud.example/dav/"
        );
        assert_eq!(
            redact_url("https://cloud.example/a@b"),
            "https://cloud.example/a@b"
        );
        assert_eq!(redact_url("ftp.example"), "ftp.example");
    }
}
