//! Emulators dropped on the window (3.x `drop_event_logic.py`, emulator
//! branch, and `dialogs/emulator_selection_dialog.py` without the window):
//! the game list of a recognized emulator (`ss-emulators`) and the profiles
//! of the games the user picked.
//!
//! The grouping and order of the list are the ones of 3.x
//! `_group_profiles` and `_folder_choices`; the page only writes the texts.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ss_emulators::{EmulatorGame, EmulatorScan, Emulators};
use ss_model::{FolderName, Profile, ProfileId, ProfileKind, SaveProfile, SaveSource};

use crate::drop::{DropView, save_path};
use crate::error::ServiceError;
use crate::guard::check;
use crate::service::AppService;

/// 3.x profile fields of an emulator game (copied from the game, as 3.x
/// `_add_emulator_profiles` does).
const GAME_ID: &str = "id";
const TITLE_ID: &str = "title_id";
const FOLDER_LABEL: &str = "label";
const EMULATOR_EXECUTABLE: &str = "emulator_executable";

/// One save of one game (3.x profile dict of the emulator game list).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorGameView {
    /// 3.x `id`: title id plus folder label.
    pub id: String,
    /// The name shown and used for the profile (3.x `name`).
    pub name: String,
    pub title_id: String,
    /// Which data folder the save comes from (`Yuzu Folder`, ...).
    pub label: String,
    pub save_path: String,
    /// More folders of the same save, backed up in the same profile (PSP
    /// and PS3 games keep one folder per save slot). Usually empty.
    #[serde(default)]
    pub extra_paths: Vec<String>,
    /// The folder above the save (the Switch user), to tell apart two
    /// saves of the same game in the same data folder.
    #[serde(default)]
    pub user: String,
    /// Newest change of a file in the save, in seconds since 1970; `None`
    /// when the folder has no files (3.x "no save files").
    #[serde(default)]
    pub last_saved: Option<i64>,
}

/// One row of the game list: a game and the folders it has saves in, the
/// most recently saved first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorGameGroup {
    pub name: String,
    pub options: Vec<EmulatorGameView>,
}

/// The games the user picked (one folder each), sent back by the page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorProfiles {
    /// The emulator key (`yuzu`, `eden`, ...): also the profile name prefix.
    pub key: String,
    /// The dropped emulator program, stored for later (3.x
    /// `emulator_executable`).
    #[serde(default)]
    pub executable: Option<String>,
    pub games: Vec<EmulatorGameView>,
}

/// What `create_emulator_profiles` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorProfilesAdded {
    /// Ids of the new profiles, in the order of the request.
    pub added: Vec<String>,
    /// Games skipped because a profile with that name exists.
    pub skipped: usize,
}

/// The view of a dropped emulator: its games, or the message to show.
pub(crate) fn emulator_view(emulators: &Emulators, key: String, target: &str) -> DropView {
    match emulators.find_profiles(&key, target) {
        // Recognized, but its games cannot be read by 4.0 yet: the page
        // says "Not Implemented" with the emulator's name.
        EmulatorScan::NotPorted => DropView::Message {
            code: "emulatorNotPorted",
            values: vec![
                ss_emulators::registry::info(&key)
                    .map_or(key.clone(), |info| info.display_name.to_string()),
            ],
        },
        // The emulator saves next to the ROMs (ares without a saves
        // folder, RetroArch with "Save File: Write to Content Directory"): the
        // page asks to change it in the emulator.
        EmulatorScan::SavesNextToRoms => DropView::Message {
            code: "emulatorSavesNextToRoms",
            values: vec![key],
        },
        EmulatorScan::Games(games) if games.is_empty() => DropView::Message {
            code: "emulatorNoGames",
            values: vec![key],
        },
        EmulatorScan::Games(games) => DropView::Emulator {
            // 3.x `_resolve_emulator_executable`: the shortcut target when
            // it exists.
            executable: Path::new(target).is_file().then(|| target.to_string()),
            games: group_games(&games),
            key,
        },
    }
}

/// 3.x `_group_profiles`: saves with the same title id are one game with
/// several folders; games sorted by name. Then 3.x `_folder_choices`: the
/// folders of a game from the most recently saved (same time: list order).
fn group_games(games: &[EmulatorGame]) -> Vec<EmulatorGameGroup> {
    let mut groups: Vec<(String, EmulatorGameGroup)> = Vec::new();
    for game in games {
        let view = game_view(game);
        let grouped = !game.title_id.is_empty() && !game.folder_label.is_empty();
        if grouped && let Some((_, group)) = groups.iter_mut().find(|(id, _)| *id == game.title_id)
        {
            group.options.push(view);
            continue;
        }
        let name = if grouped {
            game.game_name.clone()
        } else {
            view.name.clone()
        };
        let id = if grouped {
            game.title_id.clone()
        } else {
            String::new()
        };
        groups.push((
            id,
            EmulatorGameGroup {
                name,
                options: vec![view],
            },
        ));
    }
    let mut groups: Vec<EmulatorGameGroup> = groups.into_iter().map(|(_, group)| group).collect();
    groups.sort_by_key(|group| group.name.to_lowercase());
    for group in &mut groups {
        group
            .options
            .sort_by_key(|option| std::cmp::Reverse(option.last_saved.unwrap_or(0)));
    }
    groups
}

fn game_view(game: &EmulatorGame) -> EmulatorGameView {
    let user = game
        .save_folder
        .parent()
        .and_then(Path::file_name)
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    EmulatorGameView {
        id: game.id(),
        name: game.display_name(),
        title_id: game.title_id.clone(),
        label: game.folder_label.clone(),
        save_path: game.save_folder.display().to_string(),
        extra_paths: game
            .extra_folders
            .iter()
            .map(|folder| folder.display().to_string())
            .collect(),
        user,
        last_saved: game.folders().filter_map(|f| latest_save_time(f)).max(),
    }
}

/// 3.x `_latest_save_time`: the newest change of any file in the folder.
/// A save that is one file (mGBA `.sav`, Dolphin `.gci`) gives its own
/// time.
fn latest_save_time(folder: &Path) -> Option<i64> {
    if folder.is_file() {
        let modified = fs::metadata(folder).and_then(|meta| meta.modified()).ok()?;
        return Some(
            modified
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| i64::try_from(time.as_secs()).unwrap_or(i64::MAX)),
        );
    }
    let mut latest: Option<i64> = None;
    let mut pending: Vec<PathBuf> = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else if let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) {
                let seconds = modified
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |time| i64::try_from(time.as_secs()).unwrap_or(i64::MAX));
                latest = Some(latest.map_or(seconds, |known| known.max(seconds)));
            }
        }
    }
    latest
}

impl AppService {
    /// The profiles of the picked emulator games, saved at once (3.x
    /// `_add_emulator_profiles`). The name is `<key> - <game name>`, as in
    /// 3.x (`RetroArch`: `<core> - <game name>`); a game whose name is
    /// taken is skipped, not overwritten.
    ///
    /// # Errors
    /// An emulator that is not ported, a save folder that does not exist,
    /// outside the sandbox, a game that cannot be a save of the emulator
    /// (a PCSX2 save without its folder name, an xemu title id that is not
    /// 8 characters), or the file cannot be saved.
    pub fn create_emulator_profiles(
        &self,
        request: &EmulatorProfiles,
    ) -> Result<EmulatorProfilesAdded, ServiceError> {
        let ported =
            ss_emulators::registry::info(&request.key).is_some_and(|info| info.adapter.is_some());
        if !ported {
            return Err(ServiceError::InvalidValue("emulator"));
        }
        let executable = request
            .executable
            .as_deref()
            .filter(|path| Path::new(path).exists());
        let mut store = self.store();
        check(self.sandbox(), &store.location().dir)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;

        let mut new_profiles: Vec<Profile> = Vec::new();
        let mut skipped = 0;
        for game in &request.games {
            // `<key> - <game>`; RetroArch: `<core> - <game>` (3.x).
            let prefix =
                ss_emulators::profile_prefix(&request.key, &game.label, Path::new(&game.save_path));
            let name = format!("{prefix} - {}", game.name);
            let taken = store.profiles().find_by_name(&name).is_some()
                || new_profiles.iter().any(|profile| profile.name == name);
            if taken {
                skipped += 1;
                continue;
            }
            let paths = std::iter::once(&game.save_path)
                .chain(&game.extra_paths)
                .map(|path| save_path(path))
                .collect::<Result<Vec<_>, _>>()?;
            let mut extra = Map::new();
            extra.insert(GAME_ID.into(), Value::String(game.id.clone()));
            extra.insert(TITLE_ID.into(), Value::String(game.title_id.clone()));
            extra.insert(FOLDER_LABEL.into(), Value::String(game.label.clone()));
            if let Some(exe) = executable {
                extra.insert(EMULATOR_EXECUTABLE.into(), Value::String(exe.to_string()));
            }
            new_profiles.push(Profile {
                id: ProfileId::random(),
                name: name.clone(),
                kind: ProfileKind::Saves(SaveProfile {
                    backup_folder: FolderName::from_profile_name(&name),
                    // Plain files, or one save inside a PCSX2 memory card
                    // or the xemu disk (the emulator decides).
                    source: SaveSource::Emulator(
                        ss_emulators::profile_save(&request.key, &game.title_id, paths)
                            .ok_or(ServiceError::InvalidValue("game"))?,
                    ),
                    overrides: ss_model::Overrides::default(),
                    auto_backup: None,
                }),
                extra,
            });
        }
        let added: Vec<String> = new_profiles
            .iter()
            .map(|profile| profile.id.to_string())
            .collect();
        if !new_profiles.is_empty() {
            store.update_profiles(&ZonedDateTime::now(), |profiles| {
                profiles.profiles.extend(new_profiles);
            })?;
        }
        Ok(EmulatorProfilesAdded { added, skipped })
    }
}
