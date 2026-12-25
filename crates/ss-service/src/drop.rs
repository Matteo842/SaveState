//! Drops and new profiles (3.x `drop_event_logic.py`, `drag_drop_handler.py`
//! and `profile_creation_manager.py`, without the windows).
//!
//! The flow has three steps, each one a call from the GUI:
//!
//! 1. [`AppService::identify_drop`]: what was dropped (`ss-sources`). The
//!    answer is a game to add, a list of games (`batch.rs`), or a message to
//!    show.
//! 2. [`AppService::detect_save_paths`]: the save-folder search
//!    (`ss-detect`, in `detect.rs`).
//! 3. [`AppService::create_profile`]: checks the folder and saves the
//!    profile.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ss_emulators::Emulators;
use ss_log::Work;
use ss_model::{
    FolderName, INVALID_NAME_FALLBACK, Profile, ProfileId, ProfileKind, ProfileSet, SaveProfile,
    SaveSource,
};
use ss_sources::drop::{
    DetectionRequest, DropContext, DropOutcome, DropPayload, handle_drop, launcher_items,
};
use ss_sources::names::sanitize_profile_name;
use ss_sources::py::Os;
use ss_sources::steam::installed_games_for;

use crate::batch::{GameItem, comparable};
use crate::emulators::EmulatorGameGroup;
use crate::error::ServiceError;
use crate::guard::check;
use crate::log_games;
use crate::service::AppService;

/// 3.x profile fields for the game icon (kept for 3.x and for the icons of
/// a later 4.0 step).
pub(crate) const GAME_EXECUTABLE: &str = "game_executable";
pub(crate) const GAME_INSTALL_DIR: &str = "game_install_dir";

/// One game to add: the input of the save-folder search and of the new
/// profile (`DetectionRequest` of `ss-sources`, sent to the page and back).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRequest {
    pub profile_name: String,
    pub install_dir: Option<String>,
    pub steam_app_id: Option<String>,
    /// The game's program (for its icon), or the dropped file.
    pub executable: Option<String>,
    /// The search also uses the Steam game list (Steam links).
    pub with_steam_games: bool,
}

impl From<DetectionRequest> for GameRequest {
    fn from(request: DetectionRequest) -> Self {
        Self {
            profile_name: request.profile_name,
            install_dir: request.game_install_dir,
            steam_app_id: request.steam_app_id,
            executable: request.game_executable,
            with_steam_games: request.with_steam_games,
        }
    }
}

/// What the page does after a drop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DropView {
    /// Nothing to do, nothing to say.
    Ignored,
    /// Show a message. `code` picks the translated text (see
    /// `message_code`), `values` fill its `{0}`, `{1}`.
    Message {
        code: &'static str,
        values: Vec<String>,
    },
    /// One game: search its saves, then create the profile.
    /// `existing` is `profile` or `group` when the name is taken.
    Game {
        request: GameRequest,
        existing: Option<&'static str>,
    },
    /// Several games: the "Manage Profiles" list, then `analyze_games` and
    /// `create_profiles`. `launcher` names the library they come from;
    /// `None` = several dropped files.
    Games {
        launcher: Option<String>,
        items: Vec<GameItem>,
    },
    /// A supported emulator with games: the game selection dialog, then
    /// `create_emulator_profiles`. `key` is the emulator (`yuzu`, ...),
    /// `name` its name (`melonDS`), `executable` the dropped program when
    /// it exists, `target` what was
    /// dropped. `asks_rom_folder`: the emulator can write saves next to
    /// the ROMs, so the dialog offers to choose the ROM folder
    /// (`emulator_rom_folder`); `rom_folder` is the one that was read.
    Emulator {
        key: String,
        name: String,
        executable: Option<String>,
        games: Vec<EmulatorGameGroup>,
        target: String,
        asks_rom_folder: bool,
        rom_folder: Option<String>,
    },
    /// An emulator that writes its saves next to the ROMs, and none were
    /// found: ask the user for the ROM folder, then `emulator_rom_folder`.
    /// `name` is the emulator's name; `searched` the ROM folder just read
    /// (remembered or chosen) where no save was found.
    RomFolder {
        key: String,
        name: String,
        executable: Option<String>,
        target: String,
        searched: Option<String>,
    },
}

/// A profile to create (the page sends it after the user chose the folder).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProfile {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub executable: Option<String>,
    #[serde(default)]
    pub install_dir: Option<String>,
    /// The user answered Yes to "already exists. Overwrite it?".
    #[serde(default)]
    pub overwrite: bool,
}

fn message(code: &'static str, values: Vec<String>) -> DropView {
    DropView::Message { code, values }
}

impl AppService {
    /// Step 1: what was dropped. `steam_path` is the Steam folder (read from
    /// the registry by the GUI on Windows); its game list is read again at
    /// each drop, so a game installed after start-up is found (3.x read it
    /// once at start-up).
    pub fn identify_drop(&self, payload: &DropPayload, steam_path: Option<&str>) -> DropView {
        self.identify_drop_with(payload, steam_path, &self.emulators())
    }

    /// [`Self::identify_drop`] with the emulator rules given (tests use
    /// their own environment, so they never look at the real emulator
    /// folders).
    pub fn identify_drop_with(
        &self,
        payload: &DropPayload,
        steam_path: Option<&str>,
        emulators: &Emulators,
    ) -> DropView {
        let work = Work::start("recognising what was dropped");
        let environ = self.environ();
        log_games::dropped(payload, &environ);
        let steam_games = installed_games_for(steam_path);
        log_games::steam_list(&steam_games, steam_path, work.elapsed());
        let ctx = DropContext {
            steam_games: &steam_games,
            emulators,
            environ: &environ,
            os: Os::HOST,
        };
        let view = self.dropped_view(handle_drop(payload, &ctx), emulators);
        log_games::recognised(&view, work.elapsed());
        view
    }

    fn dropped_view(&self, outcome: DropOutcome, emulators: &Emulators) -> DropView {
        match outcome {
            DropOutcome::Emulator { key, target, .. } => {
                self.emulator_view(emulators, key, &target)
            }
            DropOutcome::Detect(request) => {
                let existing = self
                    .context()
                    .profiles
                    .find_by_name(&request.profile_name)
                    .map(|profile| match profile.kind {
                        ProfileKind::Saves(_) => "profile",
                        ProfileKind::Group(_) => "group",
                    });
                DropView::Game {
                    request: request.into(),
                    existing,
                }
            }
            DropOutcome::MultiProfile { items } => DropView::Games {
                launcher: None,
                items: self.game_items(items),
            },
            DropOutcome::LauncherLibrary(library) if library.games.is_empty() => {
                message("libraryEmpty", vec![library.launcher.to_string()])
            }
            DropOutcome::LauncherLibrary(library) => DropView::Games {
                launcher: Some(library.launcher.to_string()),
                items: self.game_items(launcher_items(&library)),
            },
            other => outcome_view(other),
        }
    }

    /// "New Profile..." (3.x `NewProfileDialog._on_accept`): the typed name
    /// cleaned as 3.x does (`sanitize_profile_name`), or why it is refused.
    ///
    /// # Errors
    /// Empty name, nothing usable left after cleaning, or the name is taken.
    pub fn check_new_profile_name(&self, typed: &str) -> Result<String, ServiceError> {
        let typed = typed.trim();
        if typed.is_empty() {
            return Err(ServiceError::ProfileNameEmpty);
        }
        let name = sanitize_profile_name(typed);
        if name.is_empty() || name == INVALID_NAME_FALLBACK {
            return Err(ServiceError::InvalidProfileName(typed.to_string()));
        }
        if self.context().profiles.find_by_name(&name).is_some() {
            return Err(ServiceError::ProfileExists(name));
        }
        Ok(name)
    }

    /// Step 3: checks the folder (3.x `validate_save_path`) and saves the
    /// profile. Returns the id of the profile.
    ///
    /// With `overwrite`, the profile with that name keeps its id, backup
    /// folder and settings, and gets the new folder and game. 3.x replaced
    /// the whole entry, losing the profile's own settings and auto-backup
    /// (test `differs_from_3x_overwrite_keeps_profile_settings`).
    ///
    /// # Errors
    /// Empty name or path, a drive root, a path that does not exist, the
    /// name is taken (and `overwrite` is false, or it is a group), outside
    /// the sandbox, or the file cannot be saved.
    pub fn create_profile(&self, new: &NewProfile) -> Result<String, ServiceError> {
        let name = new.name.trim();
        if name.is_empty() {
            return Err(ServiceError::ProfileNameEmpty);
        }
        let path = save_path(&new.path)?;
        let extra = game_fields(new.executable.as_deref(), new.install_dir.as_deref());
        let mut store = self.store();
        self.before_change(&store)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        match store.profiles().find_by_name(name) {
            Some(profile) if !new.overwrite || profile.as_group().is_some() => {
                return Err(ServiceError::ProfileExists(name.to_string()));
            }
            _ => {}
        }
        let mut id = String::new();
        store.update_profiles(&ZonedDateTime::now(), |profiles| {
            let existing = profiles
                .profiles
                .iter_mut()
                .find(|profile| profile.name == name);
            if let Some(profile) = existing {
                set_save_folder(profile, path, extra);
                id = profile.id.to_string();
                return;
            }
            let profile = new_profile(profiles, name, path, extra);
            id = profile.id.to_string();
            profiles.profiles.push(profile);
        })?;
        Ok(id)
    }
}

/// The backup folder of a new profile called `name`: a folder no other
/// profile of `profiles` uses, whatever its capital letters.
///
/// A renamed profile keeps its folder ("Foo" renamed to "Bar" still backs up
/// in `Foo`), and two names can give the same folder. 3.x then put two
/// games in one folder, where the rotation of one deletes the backups of
/// the other (test `differs_from_3x_two_profiles_never_share_a_backup_folder`).
pub(crate) fn free_backup_folder(profiles: &ProfileSet, name: &str) -> FolderName {
    let used: HashSet<String> = profiles
        .profiles
        .iter()
        .filter_map(|profile| match &profile.kind {
            ProfileKind::Saves(saves) => Some(saves.backup_folder.as_str().to_lowercase()),
            ProfileKind::Group(_) => None,
        })
        .collect();
    let first = FolderName::from_profile_name(name);
    let mut folder = first.clone();
    let mut number = 2;
    while used.contains(&folder.as_str().to_lowercase()) {
        folder = FolderName::from_profile_name(&format!("{first} ({number})"));
        number += 1;
    }
    folder
}

/// A new profile for `profiles`, with one save folder and the global
/// settings.
pub(crate) fn new_profile(
    profiles: &ProfileSet,
    name: &str,
    path: PathBuf,
    extra: Map<String, Value>,
) -> Profile {
    Profile {
        id: ProfileId::random(),
        name: name.to_string(),
        kind: ProfileKind::Saves(SaveProfile {
            backup_folder: free_backup_folder(profiles, name),
            source: SaveSource::Files { paths: vec![path] },
            overrides: ss_model::Overrides::default(),
            auto_backup: None,
        }),
        extra,
    }
}

/// Gives an existing profile a new save folder and game; its id, backup
/// folder and settings stay. A profile that already saves this folder keeps
/// all its folders: it may have more than this one. Does nothing to a group.
pub(crate) fn set_save_folder(profile: &mut Profile, path: PathBuf, extra: Map<String, Value>) {
    let ProfileKind::Saves(saves) = &mut profile.kind else {
        return;
    };
    let wanted = comparable(&path.display().to_string());
    let has_it = saves
        .source
        .paths()
        .iter()
        .any(|known| comparable(&known.display().to_string()) == wanted);
    if !has_it {
        saves.source = SaveSource::Files { paths: vec![path] };
    }
    profile.extra.remove(GAME_EXECUTABLE);
    profile.extra.remove(GAME_INSTALL_DIR);
    profile.extra.extend(extra);
}

/// The checks of 3.x `validate_save_path`: not empty, not a drive root,
/// exists (a folder, or a file for emulators that keep saves in one file).
/// Separators are made uniform (`os.path.normpath`).
pub(crate) fn save_path(text: &str) -> Result<PathBuf, ServiceError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ServiceError::PathEmpty);
    }
    let path: PathBuf = Path::new(text).components().collect();
    let is_root = path
        .components()
        .all(|part| matches!(part, Component::Prefix(_) | Component::RootDir));
    if is_root {
        return Err(ServiceError::PathIsRoot(path));
    }
    // A relative path would depend on the folder SaveState was started
    // from: 3.x accepted it, 4.0 does not.
    if !path.is_absolute() || !path.exists() {
        return Err(ServiceError::PathNotFound(path));
    }
    Ok(path)
}

/// `game_executable` and `game_install_dir` when they exist on disk (3.x
/// `on_detection_finished`).
pub(crate) fn game_fields(
    executable: Option<&str>,
    install_dir: Option<&str>,
) -> Map<String, Value> {
    let mut extra = Map::new();
    if let Some(exe) = executable.filter(|p| Path::new(p).exists()) {
        extra.insert(GAME_EXECUTABLE.into(), Value::String(exe.to_string()));
    }
    if let Some(dir) = install_dir.filter(|p| Path::new(p).is_dir()) {
        extra.insert(GAME_INSTALL_DIR.into(), Value::String(dir.to_string()));
    }
    extra
}

/// Every outcome that is not a game becomes a message code; the page has
/// the 3.x text for each one.
fn outcome_view(outcome: DropOutcome) -> DropView {
    match outcome {
        DropOutcome::SteamInvalidUrl => message("steamInvalidUrl", vec![]),
        DropOutcome::SteamGameNotInstalled { app_id } => {
            message("steamGameNotInstalled", vec![app_id])
        }
        DropOutcome::UnsupportedEmulator { name } => message("unsupportedEmulator", vec![name]),
        DropOutcome::UnsupportedLauncher { name } => message("unsupportedLauncher", vec![name]),
        DropOutcome::LauncherLocked { launcher, db_path } => {
            message("launcherLocked", vec![launcher, db_path])
        }
        DropOutcome::FolderShortcutNotSupported => message("folderShortcutNotSupported", vec![]),
        DropOutcome::NoExecutableInFolder { folder } => {
            message("noExecutableInFolder", vec![folder])
        }
        DropOutcome::NoValidFiles => message("noValidFiles", vec![]),
        DropOutcome::ShortcutUnresolved { target } => message("shortcutUnresolved", vec![target]),
        DropOutcome::ShortcutUnreadable { error } => message("shortcutUnreadable", vec![error]),
        DropOutcome::DesktopExecMissing { exec } => {
            message("desktopExecMissing", vec![exec.unwrap_or_default()])
        }
        DropOutcome::FileTypeNotSupported { file_name } => {
            message("fileTypeNotSupported", vec![file_name])
        }
        DropOutcome::NotALauncherLink { file_name } => message("notALauncherLink", vec![file_name]),
        DropOutcome::OwnShortcut { file_names } => message("ownShortcut", file_names),
        DropOutcome::PathNotFound { path } => message("pathNotFound", vec![path]),
        DropOutcome::ProfileNameEmpty => message("profileNameEmpty", vec![]),
        // The last three are answered by `identify_drop_with`, which knows
        // the profiles.
        DropOutcome::Ignored
        | DropOutcome::LauncherLibrary(_)
        | DropOutcome::Emulator { .. }
        | DropOutcome::MultiProfile { .. } => DropView::Ignored,
        DropOutcome::Detect(request) => DropView::Game {
            request: request.into(),
            existing: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_root_paths_are_refused() {
        assert!(matches!(save_path("  "), Err(ServiceError::PathEmpty)));
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        assert!(matches!(save_path(root), Err(ServiceError::PathIsRoot(_))));
        assert!(matches!(
            save_path("relative/folder"),
            Err(ServiceError::PathNotFound(_))
        ));
    }

    #[test]
    fn separators_are_made_uniform() {
        let dir = tempfile::tempdir().expect("temp dir");
        let text = format!("{}//", dir.path().display());
        assert_eq!(save_path(&text).expect("valid"), dir.path());
    }
}
