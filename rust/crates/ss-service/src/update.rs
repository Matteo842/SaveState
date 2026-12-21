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

use serde::Serialize;
use serde_json::Value;
use ss_model::Settings;
use ss_platform::exe::current_app_exe;
use ss_updater::install::{SystemView, detect};
use ss_updater::{CancelToken, NotInstallable, Progress, Restart, Updater};

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::AppService;

/// `settings.json`: check GitHub at startup (3.x key).
pub const CHECK_UPDATES_KEY: &str = "check_updates_on_startup";
/// `settings.json`: the release tag the user chose to skip (3.x key).
pub const SKIP_UPDATE_TAG_KEY: &str = "skip_update_tag";
/// The automatic check when the key is missing (see the module text).
pub const CHECK_UPDATES_DEFAULT: bool = true;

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

fn install_view(program: Option<&Path>) -> InstallView {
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
        Ok(_) => InstallView {
            can_install: true,
            program: shown,
            problem_code: None,
            problem: None,
            manager_command: None,
        },
        Err(problem) => {
            let manager_command = match &problem {
                NotInstallable::Managed { manager } => Some(manager.update_command()),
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
    pub fn update_check_on_startup(&self) -> bool {
        flag(self.store().settings(), CHECK_UPDATES_KEY).unwrap_or(CHECK_UPDATES_DEFAULT)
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
        let outcome = updater.check()?;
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
            install: install_view(program),
        })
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

/// Call once the (new) program runs, in the background: removes the
/// previous program and other update leftovers next to `program`
/// (default: this SaveState). Returns what could not be removed yet.
pub fn finish_update(program: Option<&Path>, wait: Duration) -> Vec<PathBuf> {
    match program_path(program) {
        Ok(path) => ss_updater::cleanup_after_update(&path, wait),
        Err(_) => Vec::new(),
    }
}
