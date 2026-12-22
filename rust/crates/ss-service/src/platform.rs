//! What the profile menu asks of the operating system (3.x
//! `gui_handlers.py`: "Create desktop shortcut", "Playnite script",
//! "Heroic script", Settings "Start with Windows", "Open folder"). The
//! work is in `ss-platform`; this layer finds the profile, checks the
//! sandbox and picks the program the shortcuts launch.

use std::path::{Path, PathBuf};

use serde::Serialize;
use ss_platform::autostart::{Autostart, AutostartStatus};
use ss_platform::exe::current_app_exe;
use ss_platform::scripts::{
    ScriptOs, heroic_script, playnite_script, scripts_dir, write_heroic_script,
};
use ss_platform::shortcut::{
    BackupShortcut, ShortcutIcon, ShortcutKind, create_backup_shortcut, default_description,
    desktop_dir,
};

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::{AppService, profile_id};

/// The folder that stands for the desktop in a sandbox.
const SANDBOX_DESKTOP: &str = "Desktop";

/// Where a new shortcut goes and what it says.
#[derive(Debug, Clone, Default)]
pub struct ShortcutRequest {
    /// `None` = the desktop. With a sandbox that is `Desktop` inside the
    /// sandbox folder, never the real one.
    pub folder: Option<PathBuf>,
    /// `None` = this SaveState (see `ss_platform::exe::app_exe`).
    pub exe: Option<PathBuf>,
    /// The translated tooltip; `None` = the English 3.x text.
    pub description: Option<String>,
}

/// The start-with-the-system option, for the Settings page and the
/// command line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutostartView {
    /// On for this program and not turned off by the system.
    pub on: bool,
    /// The command found, when there is an entry.
    pub entry: Option<String>,
    /// There is an entry, but it starts another program (an older copy).
    pub other_program: bool,
    /// There is an entry for this program, but Task Manager or the desktop
    /// settings turned it off.
    pub turned_off_by_system: bool,
    pub location: String,
}

impl From<AutostartStatus> for AutostartView {
    fn from(status: AutostartStatus) -> Self {
        Self {
            on: status.is_on(),
            other_program: status.entry.is_some() && !status.this_program,
            turned_off_by_system: status.turned_off_by_system,
            entry: status.entry,
            location: status.location,
        }
    }
}

fn program(exe: Option<&Path>) -> Result<PathBuf, ServiceError> {
    match exe {
        Some(exe) => Ok(std::path::absolute(exe).unwrap_or_else(|_| exe.to_path_buf())),
        None => Ok(current_app_exe()?),
    }
}

impl AppService {
    /// The name the shortcuts and scripts pass with `--backup`.
    fn profile_name_for_launch(&self, profile: &str) -> Result<String, ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        Ok(ctx.profiles.get(id).map_or_default(|p| p.name.clone()))
    }

    /// Writes the desktop shortcut that backs up `profile` (an id; a
    /// group works too) and returns its path.
    ///
    /// # Errors
    /// Unknown profile, no desktop folder, no SaveState program found,
    /// outside the sandbox, or the file cannot be written.
    pub fn create_backup_shortcut(
        &self,
        profile: &str,
        request: &ShortcutRequest,
    ) -> Result<PathBuf, ServiceError> {
        let name = self.profile_name_for_launch(profile)?;
        let folder = match &request.folder {
            Some(folder) => folder.clone(),
            None => match self.sandbox() {
                Some(sandbox) => {
                    let folder = sandbox.root().join(SANDBOX_DESKTOP);
                    std::fs::create_dir_all(&folder).map_err(|source| ServiceError::Io {
                        path: folder.clone(),
                        source,
                    })?;
                    folder
                }
                None => desktop_dir().ok_or(ServiceError::NoDesktopFolder)?,
            },
        };
        let folder = std::path::absolute(&folder).unwrap_or(folder);
        check(self.sandbox(), &folder)?;
        let shortcut = BackupShortcut {
            exe: program(request.exe.as_deref())?,
            description: request
                .description
                .clone()
                .unwrap_or_else(|| default_description(&name)),
            profile: name,
            // The game's icon when there is one, else SaveState's (3.x
            // always used its own).
            icon: self
                .shortcut_icon_file(profile)
                .map_or_else(ss_platform::icon::shortcut_icon, ShortcutIcon::File),
        };
        let made = create_backup_shortcut(&folder, &shortcut, ShortcutKind::current())?;
        tracing::info!(
            "Desktop shortcut for the backup of '{}' made: {}",
            shortcut.profile,
            made.display()
        );
        Ok(made)
    }

    /// The Playnite line for `profile` (nothing is written).
    ///
    /// # Errors
    /// Unknown profile, or no SaveState program found.
    pub fn playnite_script(
        &self,
        profile: &str,
        exe: Option<&Path>,
    ) -> Result<String, ServiceError> {
        let name = self.profile_name_for_launch(profile)?;
        Ok(playnite_script(&program(exe)?, &name))
    }

    /// Writes the Heroic script of `profile` into
    /// `<backup folder>/.savestate/scripts/` and returns its path.
    ///
    /// The backup folder must exist: 3.x created it (`os.makedirs`), so
    /// with the backup drive unplugged a new empty backup folder appeared
    /// on another disk (test `differs_from_3x_heroic_script_needs_the_backup_folder`).
    ///
    /// # Errors
    /// Unknown profile, no backup folder, no SaveState program found,
    /// outside the sandbox, or the file cannot be written.
    pub fn write_heroic_script(
        &self,
        profile: &str,
        exe: Option<&Path>,
    ) -> Result<PathBuf, ServiceError> {
        let name = self.profile_name_for_launch(profile)?;
        let root = self.context().settings.backup_base_dir.clone();
        check(self.sandbox(), &root)?;
        if !root.is_dir() {
            return Err(ServiceError::BackupFolderMissing(root));
        }
        let script = heroic_script(&program(exe)?, &name, ScriptOs::current());
        let dir = scripts_dir(&root);
        let written = write_heroic_script(&dir, &script).map_err(|source| ServiceError::Io {
            path: dir.join(&script.file_name),
            source,
        })?;
        tracing::info!("Heroic script for '{name}' written: {}", written.display());
        Ok(written)
    }

    /// Shows the folder of the Heroic scripts in the file manager.
    ///
    /// # Errors
    /// No script was made yet, or no file manager could open it.
    pub fn open_scripts_folder(&self) -> Result<(), ServiceError> {
        let root = self.context().settings.backup_base_dir.clone();
        Ok(ss_platform::open::open_folder(&scripts_dir(&root))?)
    }

    /// Shows the folder of the log in the file manager.
    ///
    /// # Errors
    /// The configuration keeps no log (a 3.x folder that is only read), or
    /// no file manager could open it.
    pub fn open_log_folder(&self) -> Result<(), ServiceError> {
        let folder = self.config_dir().join(ss_log::LOG_DIR_NAME);
        if !folder.is_dir() {
            return Err(ServiceError::PathNotFound(folder));
        }
        ss_platform::open::open_folder(&folder)?;
        tracing::info!("Opened the folder of the log");
        Ok(())
    }

    /// Whether SaveState starts with the system.
    ///
    /// # Errors
    /// The entry cannot be read, or no SaveState program found.
    pub fn autostart_status(
        &self,
        autostart: &dyn Autostart,
        exe: Option<&Path>,
    ) -> Result<AutostartView, ServiceError> {
        Ok(autostart.status(&program(exe)?)?.into())
    }

    /// Whether [`AppService::set_autostart`] may change this entry: with a
    /// sandbox only a file inside it.
    ///
    /// # Errors
    /// The entry is outside the sandbox.
    pub fn check_autostart(&self, autostart: &dyn Autostart) -> Result<(), ServiceError> {
        if let Some(sandbox) = self.sandbox() {
            let file = autostart
                .file()
                .ok_or(ServiceError::NotWithSandbox("the start with the system"))?;
            sandbox.check(&file)?;
        }
        Ok(())
    }

    /// Turns the start with the system on (for this program, with
    /// `--minimized`) or off. With a sandbox only a file entry inside it
    /// can be changed (never the registry).
    ///
    /// # Errors
    /// Not in the sandbox, the entry cannot be written, or no SaveState
    /// program found.
    pub fn set_autostart(
        &self,
        autostart: &dyn Autostart,
        on: bool,
        exe: Option<&Path>,
    ) -> Result<AutostartView, ServiceError> {
        self.check_autostart(autostart)?;
        let exe = program(exe)?;
        if on {
            autostart.enable(&exe)?;
        } else {
            autostart.disable()?;
        }
        tracing::info!(
            "Start with the system turned {}",
            if on { "on" } else { "off" }
        );
        Ok(autostart.status(&exe)?.into())
    }

    /// The folder "Open folder" shows: the profile's backups (the whole
    /// backup folder without a profile), or with `saves` the profile's save
    /// folder.
    ///
    /// # Errors
    /// Unknown profile, or (for `saves`) none of its save paths exists.
    pub fn folder_to_open(
        &self,
        profile: Option<&str>,
        saves: bool,
    ) -> Result<PathBuf, ServiceError> {
        if let Some(profile) = profile {
            profile_id(&self.context(), profile)?;
        }
        match (profile, saves) {
            (Some(profile), true) => self
                .save_folder(profile)
                .ok_or_else(|| ServiceError::SaveFolderMissing(profile.to_string())),
            (profile, _) => Ok(self.backup_folder(profile)),
        }
    }

    /// Shows [`AppService::folder_to_open`] in the file manager.
    ///
    /// # Errors
    /// See [`AppService::folder_to_open`], or no file manager could open it.
    pub fn open_folder(&self, profile: Option<&str>, saves: bool) -> Result<PathBuf, ServiceError> {
        let folder = self.folder_to_open(profile, saves)?;
        ss_platform::open::open_folder(&folder)?;
        tracing::info!("Opened the folder {}", folder.display());
        Ok(folder)
    }
}
