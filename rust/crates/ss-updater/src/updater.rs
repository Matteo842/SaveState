//! The three steps the GUI and the command line call: check, prepare
//! (download + verify + stage), install (swap + optional restart).

use std::fs;
use std::path::{Path, PathBuf};

use crate::apply::{self, Restart, Staged, Swapped};
use crate::error::UpdateError;
use crate::http::{CancelToken, Http, Progress};
use crate::install::InstallTarget;
use crate::release::{Release, pick_assets};
use crate::verify::{TrustedKey, verify_file};
use crate::version::Version;

/// GitHub's API.
pub const GITHUB_API: &str = "https://api.github.com";
/// SaveState's repository (3.x `config.GITHUB_REPO`).
pub const GITHUB_REPO: &str = "Matteo842/SaveState";
/// The build-time variable with the release public key (the base64 line
/// of `minisign.pub`).
pub const PUBLIC_KEY_ENV: &str = "SAVESTATE_MINISIGN_PUBLIC_KEY";
/// Largest `.minisig` read (an SLH-DSA signature is ~11 KB).
const MAX_SIGNATURE_BYTES: u64 = 64 * 1024;

/// Where to look and which key to trust.
#[derive(Debug, Clone)]
pub struct UpdaterConfig {
    pub api_base: String,
    pub repo: String,
    /// The running version (`4.0.0-alpha.0`).
    pub current_version: String,
    /// The release public key; `None` = this build cannot install updates.
    pub public_key: Option<String>,
    /// Windows: also require a valid Authenticode signature on the new
    /// `SaveState.exe`.
    pub check_authenticode: bool,
}

impl UpdaterConfig {
    /// The configuration of this build: GitHub, the workspace version, the
    /// key given at build time in `SAVESTATE_MINISIGN_PUBLIC_KEY`.
    ///
    /// Test builds (feature `local-test-server`) also read
    /// `SAVESTATE_UPDATER_TEST_API` (fake GitHub address),
    /// `SAVESTATE_UPDATER_TEST_PUBLIC_KEY` and
    /// `SAVESTATE_UPDATER_TEST_NO_AUTHENTICODE=1`, so the command-line
    /// tests can point the real binary at the fake server.
    pub fn release() -> Self {
        let mut config = Self {
            api_base: GITHUB_API.to_owned(),
            repo: GITHUB_REPO.to_owned(),
            current_version: env!("CARGO_PKG_VERSION").to_owned(),
            public_key: option_env!("SAVESTATE_MINISIGN_PUBLIC_KEY")
                .map(str::trim)
                .filter(|key| !key.is_empty())
                .map(str::to_owned),
            check_authenticode: cfg!(windows),
        };
        if cfg!(feature = "local-test-server") {
            if let Ok(api) = std::env::var("SAVESTATE_UPDATER_TEST_API") {
                config.api_base = api;
            }
            if let Ok(key) = std::env::var("SAVESTATE_UPDATER_TEST_PUBLIC_KEY") {
                config.public_key = Some(key);
            }
            if let Ok(version) = std::env::var("SAVESTATE_UPDATER_TEST_VERSION") {
                config.current_version = version;
            }
            if std::env::var_os("SAVESTATE_UPDATER_TEST_NO_AUTHENTICODE").is_some() {
                config.check_authenticode = false;
            }
        }
        config
    }

    fn latest_url(&self) -> String {
        format!(
            "{}/repos/{}/releases/latest",
            self.api_base.trim_end_matches('/'),
            self.repo
        )
    }

    fn trusted_key(&self) -> Result<TrustedKey, UpdateError> {
        TrustedKey::parse(self.public_key.as_deref().ok_or(UpdateError::NoPublicKey)?)
    }
}

/// What the check found.
#[derive(Debug, Clone)]
pub struct CheckOutcome {
    pub current: String,
    /// The newest stable release.
    pub latest: Release,
    /// `latest` is newer than the running version.
    pub newer: bool,
}

/// A downloaded, verified update, written next to the program but not in
/// place yet. Dropping it removes everything it wrote.
#[derive(Debug)]
pub struct Prepared {
    staged: Staged,
    tag: String,
    /// What the signature was checked with, for [`Updater::check_again`].
    signature: String,
    file: PathBuf,
    file_name: String,
    _download: tempfile::TempDir,
}

impl Prepared {
    pub fn tag(&self) -> &str {
        &self.tag
    }

    pub fn staged_path(&self) -> &Path {
        self.staged.path()
    }

    /// The program it will replace.
    pub fn program(&self) -> &Path {
        &self.staged.target().program
    }
}

/// The updater of one build.
#[derive(Debug, Clone)]
pub struct Updater {
    config: UpdaterConfig,
    http: Http,
}

impl Updater {
    pub fn new(config: UpdaterConfig) -> Self {
        Self {
            config,
            http: Http::new(),
        }
    }

    pub fn config(&self) -> &UpdaterConfig {
        &self.config
    }

    /// Asks GitHub for the newest stable release (`releases/latest`
    /// leaves out drafts and pre-releases; one marked so anyway is never
    /// offered).
    ///
    /// # Errors
    /// Network or GitHub errors, no release, or a tag that is not a version.
    pub fn check(&self) -> Result<CheckOutcome, UpdateError> {
        let json = self.http.get_json(&self.config.latest_url())?;
        let latest: Release =
            serde_json::from_value(json).map_err(|e| UpdateError::BadAnswer(e.to_string()))?;
        let current = Version::parse(&self.config.current_version)
            .ok_or_else(|| UpdateError::UnknownVersion(self.config.current_version.clone()))?;
        let found = Version::parse(&latest.tag_name)
            .ok_or_else(|| UpdateError::UnknownVersion(latest.tag_name.clone()))?;
        let stable = !latest.draft && !latest.prerelease && !found.is_pre_release();
        let newer = stable && found.compare(&current).is_gt();
        Ok(CheckOutcome {
            current: self.config.current_version.clone(),
            latest,
            newer,
        })
    }

    /// Downloads the release file for `target` and its signature, checks
    /// the signature (and, on Windows, Authenticode), and writes the new
    /// program next to the old one. Nothing is replaced yet.
    ///
    /// # Errors
    /// No key in this build, no file for this system, download failed or
    /// cancelled, bad signature, bad zip, not signed for Windows.
    pub fn prepare(
        &self,
        release: &Release,
        target: &InstallTarget,
        progress: &mut dyn FnMut(Progress),
        cancel: &CancelToken,
    ) -> Result<Prepared, UpdateError> {
        // Before any download: a build without key could never install.
        let key = self.config.trusted_key()?;
        let pair = pick_assets(release, target.package)?;
        if pair.signature.size > MAX_SIGNATURE_BYTES {
            return Err(UpdateError::TooBig {
                size: pair.signature.size,
            });
        }
        let download = tempfile::Builder::new()
            .prefix("savestate-update")
            .tempdir()
            .map_err(|source| UpdateError::Io {
                path: std::env::temp_dir(),
                source,
            })?;
        let signature_path = download.path().join("signature.minisig");
        self.http.download(
            &pair.signature.browser_download_url,
            &signature_path,
            pair.signature.size,
            &mut |_| {},
            cancel,
        )?;
        let signature =
            fs::read_to_string(&signature_path).map_err(|e| UpdateError::BadSignature {
                file: pair.file.name.clone(),
                reason: e.to_string(),
            })?;
        let file_path = download.path().join("update.bin");
        self.http.download(
            &pair.file.browser_download_url,
            &file_path,
            pair.file.size,
            progress,
            cancel,
        )?;
        verify_file(&key, &file_path, &signature, &pair.file.name)?;
        if cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        let staged = apply::stage(target, &file_path)?;
        self.check_program(staged.path())?;
        Ok(Prepared {
            staged,
            tag: release.tag_name.clone(),
            signature,
            file: file_path,
            file_name: pair.file.name.clone(),
            _download: download,
        })
    }

    /// For an update that waited on the disk between the download and the
    /// installation: checks the downloaded file again, writes the new
    /// program from it again and checks that too, so what is installed is
    /// what was signed, whatever happened to the files meanwhile.
    ///
    /// # Errors
    /// Bad signature, bad zip, not signed for Windows, or a file cannot be
    /// read or written.
    pub fn check_again(&self, prepared: &Prepared) -> Result<(), UpdateError> {
        let key = self.config.trusted_key()?;
        verify_file(
            &key,
            &prepared.file,
            &prepared.signature,
            &prepared.file_name,
        )?;
        let staged = apply::stage(prepared.staged.target(), &prepared.file)?;
        let checked = self.check_program(staged.path());
        // The same file as `prepared.staged`, which goes on owning it.
        std::mem::forget(staged);
        checked
    }

    #[cfg(windows)]
    fn check_program(&self, program: &Path) -> Result<(), UpdateError> {
        if self.config.check_authenticode {
            crate::authenticode::check(program)
                .map_err(|status| UpdateError::Authenticode { status })?;
        }
        Ok(())
    }

    #[cfg(not(windows))]
    #[allow(clippy::unused_self, clippy::unnecessary_wraps)]
    fn check_program(&self, _program: &Path) -> Result<(), UpdateError> {
        Ok(())
    }

    /// Puts the prepared program in place; with [`Restart::AndConfirm`]
    /// starts it and undoes the swap if it does not confirm.
    ///
    /// # Errors
    /// See [`apply::swap`] and [`apply::restart_and_confirm`]; in every
    /// case but [`UpdateError::RollbackFailed`] the old program is in place.
    pub fn install(&self, prepared: Prepared, restart: &Restart) -> Result<Swapped, UpdateError> {
        let Prepared {
            staged, _download, ..
        } = prepared;
        let swapped = apply::swap(staged)?;
        if let Restart::AndConfirm { args, timeout } = restart {
            apply::restart_and_confirm(&swapped, args, *timeout)?;
        }
        Ok(swapped)
    }
}
