//! The profile editor and the settings panel (3.x `show_profile_editor`,
//! `handle_profile_edit_save`, `show_settings_panel` and
//! `handle_settings_save`, without the widgets).
//!
//! Each screen has two calls: one gives the page the values to show, one
//! checks and saves what the user changed. Only what the 4.0 engine
//! already uses is saved; the rest is shown as it is in the file and never
//! changed here, so 3.x keeps working with it. Portable mode moves files:
//! it has its own call, `switch_portable`.

use std::fs;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ss_archive::{is_inside, physical_path};
use ss_model::{
    AutoBackup, AutoBackupMode, CompressionMode, DEFAULT_AUTO_BACKUP_INTERVAL_MINUTES,
    EmulatorSave, INVALID_NAME_FALLBACK, Profile, ProfileId, ProfileKind, SaveSource, Settings,
    SizeLimit,
};
use ss_sources::names::sanitize_profile_name;

use crate::controller::rename_shortcut_target;
use crate::drop::save_path;
use crate::error::ServiceError;
use crate::game_process::detected_process;
use crate::guard::check;
use crate::icons::{
    IconChange, custom_icon, remove_custom_icon, set_custom_icon, store_custom_icon,
};
use crate::library::rename_profile_entries;
use crate::service::{AppService, profile_id};

/// Languages with a `lang/<code>.json` file, plus `auto` (system language).
pub const LANGUAGE_CHOICES: [&str; 10] = [
    "auto", "en", "it", "de", "fr", "es", "pt", "ru", "ja", "zh_CN",
];

/// Keys of `settings.json` not typed by `ss-model` yet (3.x names).
const SHORTEN_PATHS: &str = "shorten_paths_enabled";
const GLOBAL_DRAG: &str = "enable_global_drag_effect";
const CHECK_UPDATES: &str = "check_updates_on_startup";
const SHOW_ICONS: &str = "show_profile_icons";
const MINIMIZE_TO_TRAY: &str = "minimize_to_tray_on_close";
const LANGUAGE: &str = "language";

/// Backup settings of a profile as the editor shows them: the profile's own
/// values when they are on, else the global values the backup really uses
/// (3.x does the same).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverridesView {
    pub enabled: bool,
    pub max_backups: u32,
    /// `standard`, `maximum`, `stored` (or the old `fast`).
    pub compression: String,
    /// MB, `-1` = no limit (the 3.x number).
    pub max_source_size_mb: i64,
    pub check_free_space: bool,
}

/// The shortest interval with "Sync backups online" (3.x
/// `MIN_AUTO_BACKUP_INTERVAL_WITH_SYNC_MINUTES`).
pub const MIN_INTERVAL_WITH_SYNC_MINUTES: u32 = 15;
/// The longest interval the editor can write: 9999 days.
const MAX_INTERVAL_MINUTES: u32 = 9999 * 1440;

/// The automatic backup of a profile. A profile without one shows the 3.x
/// defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoBackupView {
    pub enabled: bool,
    /// `process_close`, `interval_changed` or `interval_fixed`.
    pub mode: &'static str,
    pub interval_minutes: u32,
    pub process_names: Vec<String>,
    pub sync_online: bool,
}

/// The automatic backup the user saves.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoBackupEdit {
    pub enabled: bool,
    /// See [`AutoBackupView::mode`].
    pub mode: String,
    pub interval_minutes: u32,
    /// Used by `process_close`; empty = the game found by itself.
    pub process_names: Vec<String>,
    pub sync_online: bool,
}

/// What the "Edit Profile" panel shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileEditView {
    pub id: String,
    pub name: String,
    /// The first save path (the one the editor changes, as 3.x).
    pub path: String,
    /// `insideBackup` (red frame) or `missing` (orange frame), as 3.x.
    pub path_warning: Option<&'static str>,
    pub overrides: OverridesView,
    pub auto_backup: AutoBackupView,
    /// The program name of the game, when the profile says which it is.
    pub detected_process: Option<String>,
    pub has_custom_icon: bool,
}

/// What the user saves in the editor.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileEdit {
    pub id: String,
    pub name: String,
    pub path: String,
    pub overrides: OverridesView,
    /// `None` = the automatic backup stays as it is.
    #[serde(default)]
    pub auto_backup: Option<AutoBackupEdit>,
    /// `None` = the icon stays as it is.
    #[serde(default)]
    pub icon: Option<IconChange>,
}

/// What the settings panel shows.
#[allow(
    clippy::struct_excessive_bools,
    reason = "the 3.x check boxes, one each"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub backup_base_dir: String,
    pub portable: bool,
    /// The check box can be used (see [`AppService::portable_available`]).
    pub portable_available: bool,
    pub max_source_size_mb: i64,
    pub max_backups: u32,
    pub compression: String,
    pub check_free_space: bool,
    pub check_updates: bool,
    pub global_drag: bool,
    pub shorten_paths: bool,
    pub minimize_to_tray: bool,
    /// Names of the profiles whose automatic backup needs the tray.
    pub auto_backup_profiles: Vec<String>,
    /// The periodic cloud sync is on: it needs the tray too.
    pub periodic_sync: bool,
    pub show_profile_icons: bool,
    /// `auto` or a language code.
    pub language: String,
}

/// What the user saves in the settings panel (only what 4.0 uses).
#[allow(
    clippy::struct_excessive_bools,
    reason = "the 3.x check boxes, one each"
)]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsEdit {
    pub backup_base_dir: String,
    /// The user answered Yes to "Create Directory?".
    #[serde(default)]
    pub create_dir: bool,
    pub max_backups: u32,
    pub max_source_size_mb: i64,
    pub compression: String,
    pub check_free_space: bool,
    pub shorten_paths: bool,
    pub show_profile_icons: bool,
    pub check_updates: bool,
    pub minimize_to_tray: bool,
    /// The user answered Yes to "Disable automatic backup?": without the
    /// tray it cannot work, so it is turned off on every profile.
    #[serde(default)]
    pub disable_auto_backup: bool,
}

impl AppService {
    /// The values of the "Edit Profile" panel.
    ///
    /// # Errors
    /// Unknown profile, or a group (groups have their own dialog).
    pub fn profile_for_edit(&self, profile: &str) -> Result<ProfileEditView, ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        let (found, saves) = ctx
            .profiles
            .get(id)
            .and_then(|found| Some((found, found.as_saves()?)))
            .ok_or_else(|| ServiceError::UnknownProfile(profile.to_string()))?;
        let settings = &ctx.settings;
        let own = &saves.overrides;
        let on = own.enabled;
        let overrides = OverridesView {
            enabled: own.enabled,
            max_backups: pick(on, own.max_backups, settings.max_backups),
            compression: pick(on, own.compression, settings.compression)
                .as_str()
                .to_string(),
            max_source_size_mb: pick(on, own.max_source_size, settings.max_source_size).to_3x(),
            check_free_space: pick(on, own.check_free_space, settings.check_free_space),
        };
        let auto_backup = saves.auto_backup.as_ref().map_or(
            AutoBackupView {
                enabled: false,
                mode: AutoBackupMode::ProcessClose.as_str(),
                interval_minutes: DEFAULT_AUTO_BACKUP_INTERVAL_MINUTES,
                process_names: Vec::new(),
                sync_online: false,
            },
            |auto| AutoBackupView {
                enabled: auto.enabled,
                mode: auto.mode.as_str(),
                interval_minutes: auto.interval_minutes,
                process_names: auto.process_names.clone(),
                sync_online: auto.sync_online,
            },
        );
        let path = first_path(&saves.source);
        let path_warning = path.as_deref().and_then(|path| {
            if inside_backup_folder(path, &settings.backup_base_dir) {
                Some("insideBackup")
            } else if !path.exists() {
                Some("missing")
            } else {
                None
            }
        });
        Ok(ProfileEditView {
            id: id.to_string(),
            name: found.name.clone(),
            path: path.map_or_else(String::new, |path| path.display().to_string()),
            path_warning,
            overrides,
            auto_backup,
            detected_process: detected_process(found),
            has_custom_icon: custom_icon(&found.extra).is_some(),
        })
    }

    /// "Save" in the editor (3.x `handle_profile_edit_save`): name, first
    /// save path, the profile's own backup settings and its icon. Returns the saved
    /// name. A renamed profile keeps its id, its backup folder, its group,
    /// its favorite star, note and locked backup.
    ///
    /// The path is checked as for a new profile, and is never inside the
    /// backup folder. An unchanged path that no longer exists is accepted:
    /// 3.x refused every save until the path was fixed, so the settings of
    /// an uninstalled game could not be changed (test
    /// `differs_from_3x_unchanged_missing_path_can_be_saved`). With the
    /// profile's settings off, the stored values stay as they are.
    ///
    /// Automatic backup "when the game is closed" needs a program to watch:
    /// 3.x saved it without one and then never made a backup (test
    /// `differs_from_3x_game_close_without_a_process_is_refused`).
    ///
    /// # Errors
    /// Unknown profile or a group, an invalid or taken name, an invalid
    /// path, no program to watch, a value out of range, outside the sandbox, or a file cannot
    /// be saved.
    pub fn update_profile(&self, edit: &ProfileEdit) -> Result<String, ServiceError> {
        let typed = edit.name.trim();
        let name = sanitize_profile_name(typed);
        if name.is_empty() || name == INVALID_NAME_FALLBACK {
            return Err(ServiceError::InvalidProfileName(typed.to_string()));
        }
        let overrides = checked_overrides(&edit.overrides)?;
        let mut store = self.store();
        check(self.sandbox(), &store.location().dir)?;
        let backup_dir = store.settings().backup_base_dir.clone();
        check(self.sandbox(), &backup_dir)?;
        let profiles = store.profiles();
        let (old, saves) = ProfileId::parse(&edit.id)
            .and_then(|id| profiles.get(id))
            .and_then(|old| Some((old, old.as_saves()?)))
            .ok_or_else(|| ServiceError::UnknownProfile(edit.id.clone()))?;
        let (id, old_name, old_path) = (old.id, old.name.clone(), first_path(&saves.source));
        let auto_backup = match &edit.auto_backup {
            Some(auto) => checked_auto_backup(auto, old, saves.auto_backup.as_ref())?,
            None => saves.auto_backup.clone(),
        };
        if profiles
            .find_by_name(&name)
            .is_some_and(|other| other.id != id)
        {
            return Err(ServiceError::ProfileExists(name));
        }
        let typed_path = edit.path.trim();
        let (path, unchanged) = match old_path {
            Some(old) if Path::new(typed_path).components().eq(old.components()) => (old, true),
            _ => (save_path(typed_path)?, false),
        };
        if inside_backup_folder(&path, &backup_dir) {
            return Err(ServiceError::PathInsideBackupFolder(path));
        }

        let config_dir = store.location().dir.clone();
        let icon = edit
            .icon
            .as_ref()
            .map(|change| store_custom_icon(&config_dir, &name, change))
            .transpose()?;
        let mut old_icon = None;
        store.update_profiles(&ZonedDateTime::now(), |profiles| {
            // Ids are the same on every read, also for a 3.x file
            // (`ProfileId::from_name`).
            let Some(profile) = profiles.profiles.iter_mut().find(|p| p.id == id) else {
                return;
            };
            profile.name.clone_from(&name);
            if let Some(icon) = &icon {
                old_icon = set_custom_icon(&mut profile.extra, icon.as_deref());
            }
            if let ProfileKind::Saves(saves) = &mut profile.kind {
                if !unchanged {
                    set_first_path(&mut saves.source, path.clone());
                }
                saves.auto_backup = auto_backup;
                saves.overrides.enabled = overrides.enabled;
                if let Some(values) = overrides.values {
                    saves.overrides.max_backups = Some(values.0);
                    saves.overrides.compression = Some(values.1);
                    saves.overrides.max_source_size = Some(values.2);
                    saves.overrides.check_free_space = Some(values.3);
                }
            }
        })?;
        if let Some(old_icon) = old_icon {
            remove_custom_icon(&config_dir, store.profiles(), &old_icon);
        }
        tracing::info!("Profile '{old_name}' changed, now '{name}'");
        if old_name != name {
            rename_profile_entries(&config_dir, &old_name, &name)?;
            rename_shortcut_target(&mut store, &old_name, &name);
        }
        Ok(name)
    }

    /// The values of the settings panel (3.x `show_settings_panel`, with
    /// the same defaults for keys missing from the file).
    pub fn settings_for_edit(&self) -> SettingsView {
        let background = self.background();
        let portable_available = self.portable_available();
        let store = self.store();
        let settings = store.settings();
        let flag = |key: &str, default: bool| {
            settings
                .extra
                .get(key)
                .and_then(Value::as_bool)
                .unwrap_or(default)
        };
        let language = settings
            .extra
            .get(LANGUAGE)
            .and_then(Value::as_str)
            .filter(|code| LANGUAGE_CHOICES.contains(code))
            .unwrap_or("auto");
        SettingsView {
            backup_base_dir: settings.backup_base_dir.display().to_string(),
            portable: settings.portable_config_only,
            portable_available,
            max_source_size_mb: settings.max_source_size.to_3x(),
            max_backups: settings.max_backups,
            compression: settings.compression.as_str().to_string(),
            check_free_space: settings.check_free_space,
            check_updates: flag(CHECK_UPDATES, crate::update::CHECK_UPDATES_DEFAULT),
            global_drag: flag(GLOBAL_DRAG, true),
            shorten_paths: flag(SHORTEN_PATHS, true),
            minimize_to_tray: background.minimize_to_tray,
            auto_backup_profiles: background.auto_backup,
            periodic_sync: background.periodic_sync,
            show_profile_icons: flag(SHOW_ICONS, true),
            language: language.to_string(),
        }
    }

    /// "Save" in the settings panel (3.x `handle_settings_save`): backup
    /// folder, limits, compression, space check, shortened paths, game
    /// icons, the check for updates, the tray.
    ///
    /// A missing backup folder is an error (`pathNotFound`) unless
    /// `create_dir` says the user agreed to create it. An empty folder is
    /// refused: 3.x turned it into `.` (the folder SaveState started from).
    /// In portable mode the configuration follows the backup folder, and
    /// [`AppService::restart_needed`] is true after it.
    ///
    /// # Errors
    /// Invalid folder or values, outside the sandbox, the folder cannot be
    /// created, or `settings.json` cannot be saved.
    pub fn update_settings(&self, edit: &SettingsEdit) -> Result<(), ServiceError> {
        let text = edit.backup_base_dir.trim();
        if text.is_empty() {
            return Err(ServiceError::PathEmpty);
        }
        let typed: PathBuf = Path::new(text).components().collect();
        if !typed.is_absolute() {
            return Err(ServiceError::PathNotFound(typed));
        }
        if edit.max_backups == 0 {
            return Err(ServiceError::InvalidValue("max_backups"));
        }
        let size = SizeLimit::from_3x(edit.max_source_size_mb)
            .ok_or(ServiceError::InvalidValue("max_source_size_mb"))?;
        let compression = CompressionMode::parse(&edit.compression)
            .ok_or(ServiceError::InvalidValue("compression_mode"))?;
        let mut store = self.store();
        check(self.sandbox(), &store.location().dir)?;
        // The backups and the mirror of settings.json go into the new folder.
        check(self.sandbox(), &typed)?;
        if !typed.is_dir() {
            if !edit.create_dir {
                return Err(ServiceError::PathNotFound(typed));
            }
            fs::create_dir_all(&typed).map_err(|source| ServiceError::Io {
                path: typed.clone(),
                source,
            })?;
        }
        let folder = save_path(text)?;
        store.update_settings(&ZonedDateTime::now(), |settings: &mut Settings| {
            settings.backup_base_dir = folder;
            settings.max_backups = edit.max_backups;
            settings.max_source_size = size;
            settings.compression = compression;
            settings.check_free_space = edit.check_free_space;
            settings
                .extra
                .insert(SHORTEN_PATHS.to_string(), Value::Bool(edit.shorten_paths));
            settings
                .extra
                .insert(SHOW_ICONS.to_string(), Value::Bool(edit.show_profile_icons));
            settings
                .extra
                .insert(CHECK_UPDATES.to_string(), Value::Bool(edit.check_updates));
            settings.extra.insert(
                MINIMIZE_TO_TRAY.to_string(),
                Value::Bool(edit.minimize_to_tray),
            );
        })?;
        tracing::info!("Settings saved");
        if edit.disable_auto_backup && !edit.minimize_to_tray {
            store.update_profiles(&ZonedDateTime::now(), |profiles| {
                for profile in &mut profiles.profiles {
                    if let ProfileKind::Saves(saves) = &mut profile.kind
                        && let Some(auto) = &mut saves.auto_backup
                    {
                        auto.enabled = false;
                    }
                }
            })?;
        }
        drop(store);
        self.follow_backup_folder()
    }

    /// "Minimize to tray on close", as it is in the file.
    pub(crate) fn minimize_to_tray(&self) -> bool {
        self.store()
            .settings()
            .extra
            .get(MINIMIZE_TO_TRAY)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Changes only "Minimize to tray on close" (the profile editor offers
    /// it when automatic backup is turned on).
    ///
    /// # Errors
    /// Outside the sandbox, or `settings.json` cannot be saved.
    pub fn set_minimize_to_tray(&self, on: bool) -> Result<(), ServiceError> {
        let mut store = self.store();
        check(self.sandbox(), &store.location().dir)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        store.update_settings(&ZonedDateTime::now(), |settings| {
            settings
                .extra
                .insert(MINIMIZE_TO_TRAY.to_string(), Value::Bool(on));
        })?;
        Ok(())
    }

    /// The language chosen in the language selector (used at the next
    /// start, as 3.x).
    ///
    /// # Errors
    /// Unknown code, outside the sandbox, or `settings.json` cannot be saved.
    pub fn set_language(&self, code: &str) -> Result<(), ServiceError> {
        if !LANGUAGE_CHOICES.contains(&code) {
            return Err(ServiceError::InvalidValue("language"));
        }
        let mut store = self.store();
        check(self.sandbox(), &store.location().dir)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        store.update_settings(&ZonedDateTime::now(), |settings| {
            settings
                .extra
                .insert(LANGUAGE.to_string(), Value::String(code.to_string()));
        })?;
        Ok(())
    }
}

/// The profile's own value when its settings are on, else the global one.
fn pick<T>(enabled: bool, value: Option<T>, global: T) -> T {
    if enabled {
        value.unwrap_or(global)
    } else {
        global
    }
}

/// The overrides to save: `values` only when they are on.
struct CheckedOverrides {
    enabled: bool,
    values: Option<(u32, CompressionMode, SizeLimit, bool)>,
}

fn checked_overrides(view: &OverridesView) -> Result<CheckedOverrides, ServiceError> {
    if !view.enabled {
        return Ok(CheckedOverrides {
            enabled: false,
            values: None,
        });
    }
    // 1-999: the range of the 3.x spin box.
    if !(1..=999).contains(&view.max_backups) {
        return Err(ServiceError::InvalidValue("max_backups"));
    }
    let compression = CompressionMode::parse(&view.compression)
        .ok_or(ServiceError::InvalidValue("compression_mode"))?;
    let size = SizeLimit::from_3x(view.max_source_size_mb)
        .ok_or(ServiceError::InvalidValue("max_source_size_mb"))?;
    Ok(CheckedOverrides {
        enabled: true,
        values: Some((view.max_backups, compression, size, view.check_free_space)),
    })
}

/// The automatic backup to store. A profile that never had one and does not
/// turn it on stays without (3.x wrote its defaults into every edited
/// profile).
fn checked_auto_backup(
    edit: &AutoBackupEdit,
    profile: &Profile,
    old: Option<&AutoBackup>,
) -> Result<Option<AutoBackup>, ServiceError> {
    if !edit.enabled && old.is_none() {
        return Ok(None);
    }
    let mode = AutoBackupMode::parse(&edit.mode).ok_or(ServiceError::InvalidValue("mode"))?;
    if !(1..=MAX_INTERVAL_MINUTES).contains(&edit.interval_minutes) {
        return Err(ServiceError::InvalidValue("interval_minutes"));
    }
    let mut process_names: Vec<String> = Vec::new();
    if mode == AutoBackupMode::ProcessClose {
        for name in edit.process_names.iter().map(|name| name.trim()) {
            if !name.is_empty() && !process_names.iter().any(|known| known == name) {
                process_names.push(name.to_string());
            }
        }
        if process_names.is_empty() {
            process_names.extend(detected_process(profile));
        }
        if process_names.is_empty() && edit.enabled {
            return Err(ServiceError::NoGameProcess);
        }
    }
    let shortest = if edit.sync_online {
        MIN_INTERVAL_WITH_SYNC_MINUTES
    } else {
        1
    };
    Ok(Some(AutoBackup {
        enabled: edit.enabled,
        mode,
        interval_minutes: edit.interval_minutes.max(shortest),
        process_names,
        sync_online: edit.sync_online,
        extra: old.map_or_default(|old| old.extra.clone()),
    }))
}

/// The path the editor shows and changes: the first one (3.x `path`, or
/// `paths[0]`); for emulator files, the file.
fn first_path(source: &SaveSource) -> Option<PathBuf> {
    source.paths().first().map(|path| (*path).clone())
}

fn set_first_path(source: &mut SaveSource, path: PathBuf) {
    match source {
        SaveSource::Files { paths } | SaveSource::Emulator(EmulatorSave::Plain { paths, .. }) => {
            match paths.first_mut() {
                Some(first) => *first = path,
                None => paths.push(path),
            }
        }
        SaveSource::Emulator(EmulatorSave::Pcsx2Memcard { card, .. }) => *card = path,
        SaveSource::Emulator(EmulatorSave::YmirBup { backup_ram, .. }) => *backup_ram = path,
        SaveSource::Emulator(EmulatorSave::XemuTitle { hdd, .. }) => *hdd = path,
    }
}

/// The save path is the backup folder or below it. Links are resolved and
/// whole folder names compared: 3.x compared the start of the text, so
/// `D:\Backups2` counted as inside `D:\Backups` (test
/// `differs_from_3x_inside_backup_compares_folder_names`).
fn inside_backup_folder(path: &Path, backup_dir: &Path) -> bool {
    if backup_dir.as_os_str().is_empty() {
        return false;
    }
    let real = |p: &Path| physical_path(p).unwrap_or_else(|_| p.to_path_buf());
    is_inside(&real(path), &real(backup_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differs_from_3x_inside_backup_compares_folder_names() {
        let dir = tempfile::tempdir().expect("temp dir");
        let backups = dir.path().join("Backups");
        fs::create_dir_all(backups.join("Game")).expect("mkdir");
        fs::create_dir_all(dir.path().join("Backups2")).expect("mkdir");
        assert!(inside_backup_folder(&backups.join("Game"), &backups));
        assert!(inside_backup_folder(&backups, &backups));
        // 3.x: "...\backups2".startswith("...\backups") was true.
        assert!(!inside_backup_folder(
            &dir.path().join("Backups2"),
            &backups
        ));
    }

    #[test]
    fn overrides_off_keep_nothing_and_values_are_checked() {
        let mut view = OverridesView {
            enabled: false,
            max_backups: 0,
            compression: "nonsense".into(),
            max_source_size_mb: 0,
            check_free_space: true,
        };
        assert!(checked_overrides(&view).expect("off").values.is_none());
        view.enabled = true;
        assert!(checked_overrides(&view).is_err());
        view.max_backups = 10;
        view.compression = "fast".into();
        view.max_source_size_mb = -1;
        let checked = checked_overrides(&view).expect("valid");
        assert_eq!(
            checked.values,
            Some((10, CompressionMode::Fast, SizeLimit::Unlimited, true))
        );
    }

    #[test]
    fn the_first_path_of_every_kind_can_be_changed() {
        let mut source = SaveSource::Emulator(EmulatorSave::Pcsx2Memcard {
            card: PathBuf::from("a.ps2"),
            save_dir: "BASLUS".into(),
        });
        set_first_path(&mut source, PathBuf::from("b.ps2"));
        assert_eq!(first_path(&source), Some(PathBuf::from("b.ps2")));
        let mut empty = SaveSource::Files { paths: Vec::new() };
        set_first_path(&mut empty, PathBuf::from("c"));
        assert_eq!(first_path(&empty), Some(PathBuf::from("c")));
    }
}
