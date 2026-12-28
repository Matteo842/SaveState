//! Updates of SaveState itself (3.x Settings "Check for updates at
//! startup" and the update dialog). The work is in `ss-updater`; this
//! layer reads the settings, picks the program to replace, checks the
//! sandbox and turns the result into views.
//!
//! - The automatic check at startup runs only when
//!   `check_updates_on_startup` is on; a missing key means **on**, as the
//!   3.x default `True` (Matteo's choice, 2026-12-21; the 3.x comment
//!   "Disabled by default" was wrong). A file with the key keeps its value.
//! - `skip_update_tag` (3.x: "Skip this version") hides that release from
//!   the automatic check; an explicit check still shows it, marked.

use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::ZonedDateTime;
use serde::Serialize;
use serde_json::Value;
use ss_log::Work;
use ss_model::Settings;
use ss_platform::exe::current_app_exe;
use ss_updater::install::{SystemView, detect};
use ss_updater::{
    CancelToken, NotInstallable, Prepared, Progress, Restart, UpdateError, Updater, UpdaterConfig,
};

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::AppService;

/// `settings.json`: check GitHub at startup (3.x key).
pub const CHECK_UPDATES_KEY: &str = "check_updates_on_startup";
/// `settings.json`: the release tag the user chose to skip (3.x key).
pub const SKIP_UPDATE_TAG_KEY: &str = "skip_update_tag";
/// The automatic check when the key is missing (see the module text).
pub const CHECK_UPDATES_DEFAULT: bool = true;

/// In the root of a sandbox: the fake GitHub the window may ask, for builds
/// with the feature `local-test-server` (never a release build):
/// `{"api": "http://127.0.0.1:<port>", "publicKey": "...", "version": "4.0.0"}`.
/// Without it a sandbox never looks for updates.
pub const SANDBOX_UPDATE_FILE_NAME: &str = "update-test.json";

/// What the check found, for the page and the command line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub current: String,
    /// The newest stable release's tag.
    pub latest: String,
    /// `latest` is newer than `current`.
    pub newer: bool,
    /// The user chose to skip `latest` (`skip_update_tag`).
    pub skipped: bool,
    pub release_name: Option<String>,
    pub release_url: Option<String>,
    pub notes: Option<String>,
    pub published_at: Option<String>,
    pub install: InstallView,
}

/// Whether this program can install the update itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallView {
    pub can_install: bool,
    /// The program that would be replaced.
    pub program: Option<String>,
    /// Why not (stable code, see `ss_updater::UpdateError::code`).
    pub problem_code: Option<&'static str>,
    pub problem: Option<String>,
    /// Flatpak, Snap, `WinGet`: the command that updates SaveState.
    pub manager_command: Option<&'static str>,
}

/// The result of an installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstalledView {
    /// False: nothing newer, nothing changed.
    pub updated: bool,
    pub tag: String,
    pub program: String,
    /// The previous program, kept until the new one cleans it up.
    pub previous: Option<String>,
}

fn flag(settings: &Settings, key: &str) -> Option<bool> {
    settings.extra.get(key).and_then(Value::as_bool)
}

/// The program to replace: `program`, or this SaveState (`$APPIMAGE` on
/// Linux, the window program next to the command line).
fn program_path(program: Option<&Path>) -> Result<PathBuf, ServiceError> {
    match program {
        Some(path) => Ok(std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())),
        None => Ok(current_app_exe()?),
    }
}

/// A downloaded and checked update, waiting next to the program for "Install
/// and restart". Dropping it removes what was downloaded.
#[derive(Debug)]
pub struct DownloadedUpdate {
    prepared: Prepared,
}

impl DownloadedUpdate {
    pub fn tag(&self) -> &str {
        self.prepared.tag()
    }
}

fn install_view(updater: &Updater, program: Option<&Path>) -> InstallView {
    let path = match program_path(program) {
        Ok(path) => path,
        Err(error) => {
            return InstallView {
                can_install: false,
                program: None,
                problem_code: Some(error.code()),
                problem: Some(error.to_string()),
                manager_command: None,
            };
        }
    };
    let shown = Some(path.display().to_string());
    match detect(&path, &SystemView::real()) {
        Ok(_) => {
            // Said before the download, not after it.
            let problem = updater
                .config()
                .public_key
                .is_none()
                .then_some(UpdateError::NoPublicKey);
            InstallView {
                can_install: problem.is_none(),
                program: shown,
                problem_code: problem.as_ref().map(UpdateError::code),
                problem: problem.as_ref().map(ToString::to_string),
                manager_command: None,
            }
        }
        Err(problem) => {
            let manager_command = match &problem {
                NotInstallable::Managed { manager } => manager.update_command(),
                _ => None,
            };
            let error = ss_updater::UpdateError::NotInstallable(problem);
            InstallView {
                can_install: false,
                program: shown,
                problem_code: Some(error.code()),
                problem: Some(error.to_string()),
                manager_command,
            }
        }
    }
}

impl AppService {
    /// The automatic check at startup is allowed (`check_updates_on_startup`).
    /// Never from the Microsoft Store: it brings the updates itself, some
    /// days after GitHub.
    pub fn update_check_on_startup(&self) -> bool {
        let from_store = std::env::current_exe()
            .is_ok_and(|exe| ss_platform::exe::store_package_family(&exe).is_some());
        !from_store
            && flag(self.store().settings(), CHECK_UPDATES_KEY).unwrap_or(CHECK_UPDATES_DEFAULT)
    }

    /// The release tag the user chose to skip, if any.
    pub fn skipped_update_tag(&self) -> Option<String> {
        self.store()
            .settings()
            .extra
            .get(SKIP_UPDATE_TAG_KEY)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
    }

    /// Asks GitHub for the newest stable release (a network request: only
    /// on the user's command, or at startup when
    /// [`Self::update_check_on_startup`] says so).
    ///
    /// # Errors
    /// Network or GitHub errors, no release, a tag that is not a version.
    pub fn check_for_update(
        &self,
        updater: &Updater,
        program: Option<&Path>,
    ) -> Result<UpdateView, ServiceError> {
        let work = Work::start("check for updates");
        let outcome = updater.check()?;
        tracing::info!(
            "Check for updates: this is {}, the newest is {}{} ({})",
            outcome.current,
            outcome.latest.tag_name,
            if outcome.newer {
                ", newer"
            } else {
                ", nothing newer"
            },
            work.took()
        );
        let skipped = self
            .skipped_update_tag()
            .is_some_and(|tag| tag == outcome.latest.tag_name);
        Ok(UpdateView {
            current: outcome.current,
            newer: outcome.newer,
            skipped,
            release_name: outcome.latest.name.clone(),
            release_url: outcome.latest.html_url.clone(),
            notes: outcome.latest.body.clone(),
            published_at: outcome.latest.published_at.clone(),
            latest: outcome.latest.tag_name,
            install: install_view(updater, program),
        })
    }

    /// The updater of this build; with a sandbox only the fake GitHub of
    /// [`SANDBOX_UPDATE_FILE_NAME`], never the real one.
    ///
    /// # Errors
    /// [`ServiceError::NotWithSandbox`]: a sandbox without a fake GitHub.
    pub fn updater(&self) -> Result<Updater, ServiceError> {
        match self.sandbox() {
            None => Ok(Updater::new(UpdaterConfig::release())),
            Some(sandbox) => sandbox_config(sandbox.root())
                .map(Updater::new)
                .ok_or(ServiceError::NotWithSandbox("updates")),
        }
    }

    /// "Skip this version": the automatic check no longer shows `tag`;
    /// `None` shows every release again.
    ///
    /// # Errors
    /// Outside the sandbox, or `settings.json` cannot be saved.
    pub fn skip_update(&self, tag: Option<&str>) -> Result<(), ServiceError> {
        let mut store = self.store();
        self.before_change(&store)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        store.update_settings(&ZonedDateTime::now(), |settings| {
            // 3.x keeps the key, empty.
            settings.extra.insert(
                SKIP_UPDATE_TAG_KEY.to_owned(),
                Value::String(tag.unwrap_or_default().to_owned()),
            );
        })?;
        tracing::info!("Skipped release: {}", tag.unwrap_or("none"));
        Ok(())
    }

    /// The first of the two steps of the window: downloads the newest
    /// release and checks it exactly as [`AppService::install_update`].
    /// Nothing is replaced. `None`: nothing newer.
    ///
    /// # Errors
    /// See [`AppService::install_update`].
    pub fn download_update(
        &self,
        updater: &Updater,
        program: Option<&Path>,
        progress: &mut dyn FnMut(Progress),
        cancel: &CancelToken,
    ) -> Result<Option<DownloadedUpdate>, ServiceError> {
        let path = program_path(program)?;
        check(self.sandbox(), &path)?;
        let target = detect(&path, &SystemView::real()).map_err(UpdateError::from)?;
        let outcome = updater.check()?;
        if !outcome.newer {
            return Ok(None);
        }
        let tag = &outcome.latest.tag_name;
        tracing::info!("Update {tag}: downloading for {}", path.display());
        let work = Work::start(format!("download of the update {tag}"));
        let prepared = updater.prepare(&outcome.latest, &target, progress, cancel)?;
        tracing::info!(
            "Update {tag}: downloaded in {}, signature valid",
            work.took()
        );
        Ok(Some(DownloadedUpdate { prepared }))
    }

    /// The second step: checks the downloaded files once more (they waited
    /// on the disk), puts the new program in place and starts it.
    ///
    /// # Errors
    /// See [`AppService::install_update`]; the caller holds
    /// [`AppService::hold_jobs`].
    pub fn install_downloaded(
        &self,
        updater: &Updater,
        update: DownloadedUpdate,
        restart: &Restart,
    ) -> Result<UpdateInstalledView, ServiceError> {
        let program = update.prepared.program().to_path_buf();
        check(self.sandbox(), &program)?;
        detect(&program, &SystemView::real()).map_err(UpdateError::from)?;
        let tag = update.tag().to_owned();
        updater.check_again(&update.prepared)?;
        tracing::info!("Update {tag}: replacing {}", program.display());
        let swapped = updater.install(update.prepared, restart)?;
        tracing::info!("Update {tag}: installed");
        Ok(UpdateInstalledView {
            updated: true,
            tag,
            program: swapped.program.display().to_string(),
            previous: Some(swapped.backup.display().to_string()),
        })
    }

    /// [`finish_update`] for this program, unless a sandbox does not hold
    /// it (a development build).
    pub fn finish_update(&self, wait: Duration) {
        let Ok(program) = program_path(None) else {
            return;
        };
        if check(self.sandbox(), &program).is_err() {
            return;
        }
        for left in finish_update(Some(&program), wait) {
            tracing::warn!("Still there after the update: {}", left.display());
        }
    }

    /// Checks, downloads, verifies and puts the newer release in place of
    /// `program` (default: this SaveState). With `restart`, starts it and
    /// puts the old one back if it does not start. Nothing changes when no
    /// newer release exists.
    ///
    /// # Errors
    /// Every failure leaves the old program working (see `ss_updater`),
    /// except `updateRollbackFailed`, whose message says where it is.
    pub fn install_update(
        &self,
        updater: &Updater,
        program: Option<&Path>,
        progress: &mut dyn FnMut(Progress),
        cancel: &CancelToken,
        restart: &Restart,
    ) -> Result<UpdateInstalledView, ServiceError> {
        let path = program_path(program)?;
        check(self.sandbox(), &path)?;
        let target = detect(&path, &SystemView::real()).map_err(ss_updater::UpdateError::from)?;
        let outcome = updater.check()?;
        if !outcome.newer {
            return Ok(UpdateInstalledView {
                updated: false,
                tag: outcome.latest.tag_name,
                program: path.display().to_string(),
                previous: None,
            });
        }
        let prepared = updater.prepare(&outcome.latest, &target, progress, cancel)?;
        let swapped = updater.install(prepared, restart)?;
        Ok(UpdateInstalledView {
            updated: true,
            tag: outcome.latest.tag_name,
            program: swapped.program.display().to_string(),
            previous: Some(swapped.backup.display().to_string()),
        })
    }
}

#[cfg(feature = "local-test-server")]
fn sandbox_config(root: &Path) -> Option<UpdaterConfig> {
    let text = std::fs::read_to_string(root.join(SANDBOX_UPDATE_FILE_NAME)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut config = UpdaterConfig::release();
    // The feature makes ss-updater refuse any address but this computer.
    config.api_base = text("api")?;
    config.public_key = text("publicKey");
    config.check_authenticode = false;
    if let Some(version) = text("version") {
        config.current_version = version;
    }
    Some(config)
}

#[cfg(not(feature = "local-test-server"))]
fn sandbox_config(_root: &Path) -> Option<UpdaterConfig> {
    None
}

/// The program a restart starts: this SaveState (`$APPIMAGE` on Linux).
///
/// # Errors
/// It cannot be found.
pub fn program_to_start() -> Result<PathBuf, ServiceError> {
    program_path(None)
}

/// Call once the (new) program runs, in the background: removes the
/// previous program and other update leftovers next to `program`
/// (default: this SaveState). Returns what could not be removed yet.
pub fn finish_update(program: Option<&Path>, wait: Duration) -> Vec<PathBuf> {
    match program_path(program) {
        Ok(path) => ss_updater::cleanup_after_update(&path, wait),
        Err(_) => Vec::new(),
    }
}
