//! Emulators dropped on the window (3.x `drop_event_logic.py`, emulator
//! branch, and `dialogs/emulator_selection_dialog.py` without the window):
//! the game list of a recognized emulator (`ss-emulators`) and the profiles
//! of the games the user picked.
//!
//! The rows of the list are made by `ss_emulators::list`, the same for
//! every emulator; the page only writes the texts.

use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ss_emulators::list::{self, Choice, Row};
use ss_emulators::toolbox::places::same_folder_key;
use ss_emulators::{EmulatorGame, EmulatorScan, Emulators, Place, PlaceKind};
use ss_log::{Work, count};
use ss_model::{
    EmulatorSave, FolderName, Profile, ProfileId, ProfileKind, SaveProfile, SaveSource,
};

use crate::drop::{DropView, free_backup_folder, save_path};
use crate::error::ServiceError;
use crate::guard::check;
use crate::log_games;
use crate::service::AppService;

/// 3.x profile fields of an emulator game (copied from the game, as 3.x
/// `_add_emulator_profiles` does).
const GAME_ID: &str = "id";
const TITLE_ID: &str = "title_id";
const FOLDER_LABEL: &str = "label";
pub(crate) const EMULATOR_EXECUTABLE: &str = "emulator_executable";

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
    /// Where the save is, for a game with more than one to choose from.
    #[serde(default)]
    pub place: Option<PlaceView>,
    /// The name of the profile when another one, with other saves, has
    /// `name` already: written by the page, with the place. Empty: none.
    #[serde(default)]
    pub other_name: String,
    /// Newest change of a file in the save, in seconds since 1970; `None`
    /// when the folder has no files (3.x "no save files").
    #[serde(default)]
    pub last_saved: Option<i64>,
}

/// [`Place`] for the page, which writes the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceView {
    /// `emulator`, `newer`, `older` or `named` ([`PlaceKind`]).
    pub kind: String,
    pub name: String,
    pub profile: Option<u32>,
    pub user: Option<String>,
    pub folder: Option<String>,
    /// The English text, for the log and the command line.
    pub text: String,
}

impl From<&Place> for PlaceView {
    fn from(place: &Place) -> Self {
        let kind = match place.kind {
            PlaceKind::Emulator => "emulator",
            PlaceKind::Newer => "newer",
            PlaceKind::Older => "older",
            PlaceKind::Named => "named",
        };
        Self {
            kind: kind.to_owned(),
            name: place.name.clone(),
            profile: place.profile,
            user: place.user.clone(),
            folder: place.folder.clone(),
            text: place.to_string(),
        }
    }
}

/// One row of the game list: a game and the folders it has saves in, the
/// most recently saved first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorGameGroup {
    pub name: String,
    /// `RetroArch`: the core; ares: the console. The list is then chosen in
    /// two steps. `None` for the other emulators.
    pub page: Option<String>,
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
    /// The profiles made earlier that got saves of the same game they did
    /// not have (a second memory card). Their backups, settings and name
    /// are as before; the new saves are in no backup yet.
    pub joined: Vec<JoinedProfile>,
    /// Games skipped because a profile has their saves already, or has
    /// that name.
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JoinedProfile {
    pub id: String,
    pub name: String,
}

/// What the profiles made earlier say about the saves of a picked game.
#[derive(Debug, PartialEq, Eq)]
enum Known {
    /// No profile has any of them.
    New,
    /// Profiles have them all.
    Already,
    /// This profile has some; these paths are in no profile.
    Partly {
        profile: ProfileId,
        paths: Vec<PathBuf>,
    },
}

/// Looks for the saves `save` of a game called `name` in the profiles made
/// earlier, by where the saves are: a profile the user renamed, or made
/// when the game had another name in the list, is the same profile.
///
/// Counted are the profiles of the same emulator `key` (for `RetroArch`: of
/// the same core `prefix`), and a plain profile only with the same name.
fn known_saves<'a>(
    profiles: impl Iterator<Item = &'a Profile>,
    key: &str,
    prefix: &str,
    name: &str,
    save: &EmulatorSave,
) -> Known {
    let EmulatorSave::Plain { paths, .. } = save else {
        // One save inside a container: the same container and save.
        let mut holders = profiles.filter_map(|p| p.as_saves()).filter(|saves| {
            matches!(&saves.source, SaveSource::Emulator(other) if same_inner_save(other, save))
        });
        return if holders.next().is_some() {
            Known::Already
        } else {
            Known::New
        };
    };
    let mut rest: Vec<(PathBuf, &PathBuf)> = paths
        .iter()
        .map(|path| (same_folder_key(path), path))
        .collect();
    let mut first: Option<(bool, ProfileId)> = None;
    for profile in profiles {
        let Some(saves) = profile.as_saves() else {
            continue;
        };
        let own = match &saves.source {
            SaveSource::Files { paths } if profile.name == name => paths,
            SaveSource::Emulator(EmulatorSave::Plain { emulator, paths })
                if emulator.as_str().eq_ignore_ascii_case(key)
                    && prefix_of(profile, key, paths) == prefix =>
            {
                paths
            }
            _ => continue,
        };
        let own: Vec<PathBuf> = own.iter().map(|path| same_folder_key(path)).collect();
        let before = rest.len();
        // A profile of the folder above has the save too, and a path above
        // one of the profile could not be restored next to it.
        rest.retain(|(at, _)| {
            !own.iter()
                .any(|own| at.starts_with(own) || own.starts_with(at))
        });
        if rest.len() < before {
            let same_name = profile.name == name;
            if first.is_none_or(|(named, _)| same_name && !named) {
                first = Some((same_name, profile.id));
            }
        }
    }
    match first {
        None => Known::New,
        Some(_) if rest.is_empty() => Known::Already,
        Some((_, profile)) => Known::Partly {
            profile,
            paths: rest.into_iter().map(|(_, path)| path.clone()).collect(),
        },
    }
}

fn prefix_of(profile: &Profile, key: &str, paths: &[PathBuf]) -> String {
    let label = profile
        .extra
        .get(FOLDER_LABEL)
        .and_then(Value::as_str)
        .unwrap_or_default();
    ss_emulators::profile_prefix(key, label, paths.first().map_or(Path::new(""), |p| p))
}

fn same_inner_save(a: &EmulatorSave, b: &EmulatorSave) -> bool {
    let same = |a: &Path, b: &Path| same_folder_key(a) == same_folder_key(b);
    match (a, b) {
        (
            EmulatorSave::Pcsx2Memcard { card, save_dir },
            EmulatorSave::Pcsx2Memcard {
                card: other,
                save_dir: dir,
            },
        ) => save_dir == dir && same(card, other),
        (
            EmulatorSave::YmirBup {
                backup_ram,
                save_id,
            },
            EmulatorSave::YmirBup {
                backup_ram: other,
                save_id: id,
            },
        ) => save_id == id && same(backup_ram, other),
        (
            EmulatorSave::XemuTitle { hdd, title_id },
            EmulatorSave::XemuTitle {
                hdd: other,
                title_id: id,
            },
        ) => title_id == id && same(hdd, other),
        _ => false,
    }
}

/// 3.x settings key that holds folders chosen by the user, one key per
/// use (`sameboy_rom_dir`, read by 3.x `sameboy_manager`).
const CUSTOM_PATHS: &str = "custom_paths";

/// The key of the ROM folder of emulator `key` in [`CUSTOM_PATHS`]
/// (`mgba_rom_dir`, `melonds_rom_dir`, ...: 3.x's own `sameboy_rom_dir`
/// for `SameBoy`).
fn rom_dir_key(key: &str) -> String {
    format!("{key}_rom_dir")
}

/// The user chose a ROM folder for an emulator that writes saves next to
/// the ROMs (sent back by the page after the [`DropView::RomFolder`]
/// question, or "Change ROM Folder" in the game list).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RomFolderRequest {
    /// The emulator key.
    pub key: String,
    /// What was dropped (the emulator program or folder).
    pub target: String,
    /// The ROM folder chosen.
    pub folder: String,
}

/// "Forget" next to the ROM folder under the game list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForgetRomFolder {
    /// The emulator key.
    pub key: String,
    /// What was dropped (the emulator program or folder).
    pub target: String,
}

fn display_name(key: &str) -> String {
    ss_emulators::registry::info(key)
        .map_or(key, |info| info.display_name)
        .to_owned()
}

/// The emulator's games after a drop, or the question or message to show.
/// `rom_folder`: the remembered ROM folder that was read too.
fn games_view(
    key: String,
    target: &str,
    games: &[EmulatorGame],
    next_to_roms: bool,
    rom_folder: Option<String>,
) -> DropView {
    let executable = Path::new(target).is_file().then(|| target.to_string());
    let asks = ss_emulators::asks_for_rom_folder(&key);
    let name = display_name(&key);
    if !games.is_empty() {
        return DropView::Emulator {
            name,
            // 3.x `_resolve_emulator_executable`: the shortcut target when
            // it exists.
            executable,
            games: list::rows(&key, games).into_iter().map(row_view).collect(),
            target: target.to_string(),
            asks_rom_folder: asks,
            rom_folder,
            key,
        };
    }
    if next_to_roms && asks {
        // Saves next to the ROMs, none found: ask for the ROM folder
        // (again, when the remembered one has none).
        return DropView::RomFolder {
            name,
            executable,
            target: target.to_string(),
            searched: rom_folder,
            key,
        };
    }
    DropView::Message {
        code: "emulatorNoGames",
        values: vec![name],
    }
}

impl AppService {
    /// The ROM folder remembered for emulator `key` (see [`CUSTOM_PATHS`]),
    /// when it is still a folder.
    fn remembered_rom_folder(&self, key: &str) -> Option<PathBuf> {
        let store = self.store();
        let value = store
            .settings()
            .extra
            .get(CUSTOM_PATHS)?
            .get(rom_dir_key(key))?
            .as_str()?
            .trim()
            .to_string();
        let folder = PathBuf::from(value);
        (folder.is_absolute() && folder.is_dir()).then_some(folder)
    }

    /// The view of a dropped emulator: its games, or the message or
    /// question to show. For an emulator that writes saves next to the
    /// ROMs, the remembered ROM folder is read too.
    pub(crate) fn emulator_view(
        &self,
        emulators: &Emulators,
        key: String,
        target: &str,
    ) -> DropView {
        tracing::info!(
            "Recognised as the emulator {}: {target}",
            display_name(&key)
        );
        let (mut games, next_to_roms) = match emulators.find_profiles(&key, target) {
            // Recognized, but its games cannot be read by 4.0 yet: the page
            // says "Not Implemented" with the emulator's name.
            EmulatorScan::NotPorted => {
                return DropView::Message {
                    code: "emulatorNotPorted",
                    values: vec![display_name(&key)],
                };
            }
            // ares without a saves folder, RetroArch with "Save File:
            // Write to Content Directory", mGBA, melonDS, ...
            EmulatorScan::SavesNextToRoms => (Vec::new(), true),
            EmulatorScan::Games(games) => (games, false),
        };
        let remembered = if ss_emulators::asks_for_rom_folder(&key) {
            self.remembered_rom_folder(&key)
        } else {
            None
        };
        if let Some(folder) = &remembered {
            tracing::info!(
                "The ROM folder chosen before is read too: {}",
                folder.display()
            );
            let more = ss_emulators::find_in_rom_folder(&key, folder).unwrap_or_default();
            ss_emulators::toolbox::rom_folder::add_new_games(&mut games, more);
        }
        let shown = remembered.map(|folder| folder.display().to_string());
        let next_to_roms = next_to_roms || shown.is_some();
        games_view(key, target, &games, next_to_roms, shown)
    }

    /// The user chose the ROM folder of an emulator that writes saves next
    /// to the ROMs: its saves there (read within the limits of
    /// `ss_emulators::toolbox::rom_folder`) together with the ones its
    /// settings point at. When saves are found the folder is remembered
    /// for the next drop (`custom_paths`, `<key>_rom_dir`, as 3.x's
    /// `sameboy_rom_dir`); when none are, the question comes back.
    ///
    /// # Errors
    /// An emulator that never saves next to the ROMs, a folder that is
    /// empty, not absolute or missing, outside the sandbox, or the
    /// settings cannot be saved.
    pub fn emulator_rom_folder(
        &self,
        request: &RomFolderRequest,
    ) -> Result<DropView, ServiceError> {
        self.emulator_rom_folder_with(request, &self.emulators())
    }

    /// [`Self::emulator_rom_folder`] with the emulator rules given (tests).
    ///
    /// # Errors
    /// See [`Self::emulator_rom_folder`].
    pub fn emulator_rom_folder_with(
        &self,
        request: &RomFolderRequest,
        emulators: &Emulators,
    ) -> Result<DropView, ServiceError> {
        if !ss_emulators::asks_for_rom_folder(&request.key) {
            return Err(ServiceError::InvalidValue("emulator"));
        }
        let text = request.folder.trim();
        if text.is_empty() {
            return Err(ServiceError::PathEmpty);
        }
        let folder: PathBuf = Path::new(text).components().collect();
        if !folder.is_absolute() || !folder.is_dir() {
            return Err(ServiceError::PathNotFound(folder));
        }
        let work = Work::start(format!("reading the ROM folder {}", folder.display()));
        tracing::info!(
            "The user chose the ROM folder of {}: {}",
            display_name(&request.key),
            folder.display()
        );
        let found = ss_emulators::find_in_rom_folder(&request.key, &folder).unwrap_or_default();
        let shown = folder.display().to_string();
        if !found.is_empty() {
            let mut store = self.store();
            self.before_change(&store)?;
            check(self.sandbox(), &store.settings().backup_base_dir)?;
            let entry = rom_dir_key(&request.key);
            store.update_settings(&ZonedDateTime::now(), |settings| {
                let paths = settings
                    .extra
                    .entry(CUSTOM_PATHS)
                    .or_insert_with(|| Value::Object(Map::new()));
                if !paths.is_object() {
                    *paths = Value::Object(Map::new());
                }
                if let Value::Object(paths) = paths {
                    paths.insert(entry, Value::String(shown.clone()));
                }
            })?;
        }
        let mut games = match emulators.find_profiles(&request.key, &request.target) {
            EmulatorScan::Games(games) => games,
            EmulatorScan::SavesNextToRoms | EmulatorScan::NotPorted => Vec::new(),
        };
        if found.is_empty() {
            // Nothing in the chosen folder: ask again, saying where.
            games.clear();
        }
        ss_emulators::toolbox::rom_folder::add_new_games(&mut games, found);
        let view = games_view(
            request.key.clone(),
            &request.target,
            &games,
            true,
            Some(shown),
        );
        log_games::recognised(&view, work.elapsed());
        Ok(view)
    }

    /// Forgets the ROM folder remembered for an emulator and returns what
    /// the next drop of `target` shows. Only that entry of `custom_paths`
    /// goes: no file, save or profile is touched, and the other entries
    /// stay for 3.x. A folder that is gone from the disk is forgotten too.
    ///
    /// # Errors
    /// An emulator that never saves next to the ROMs, outside the sandbox,
    /// or the settings cannot be saved.
    pub fn forget_rom_folder(&self, request: &ForgetRomFolder) -> Result<DropView, ServiceError> {
        self.forget_rom_folder_with(request, &self.emulators())
    }

    /// [`Self::forget_rom_folder`] with the emulator rules given (tests).
    ///
    /// # Errors
    /// See [`Self::forget_rom_folder`].
    pub fn forget_rom_folder_with(
        &self,
        request: &ForgetRomFolder,
        emulators: &Emulators,
    ) -> Result<DropView, ServiceError> {
        if !ss_emulators::asks_for_rom_folder(&request.key) {
            return Err(ServiceError::InvalidValue("emulator"));
        }
        let name = display_name(&request.key);
        let work = Work::start(format!("listing the games of {name} again"));
        {
            let mut store = self.store();
            self.before_change(&store)?;
            check(self.sandbox(), &store.settings().backup_base_dir)?;
            let entry = rom_dir_key(&request.key);
            let mut forgotten = None;
            store.update_settings(&ZonedDateTime::now(), |settings| {
                if let Some(Value::Object(paths)) = settings.extra.get_mut(CUSTOM_PATHS) {
                    forgotten = paths.remove(&entry);
                }
            })?;
            if let Some(folder) = forgotten {
                tracing::info!(
                    "The user made SaveState forget the ROM folder of {name}: {}. No file was \
                     touched",
                    folder.as_str().unwrap_or_default()
                );
            } else {
                tracing::info!("No ROM folder of {name} to forget");
            }
        }
        let view = self.emulator_view(emulators, request.key.clone(), &request.target);
        log_games::recognised(&view, work.elapsed());
        Ok(view)
    }
}

fn row_view(row: Row) -> EmulatorGameGroup {
    EmulatorGameGroup {
        name: row.name,
        page: row.page,
        options: row.choices.iter().map(game_view).collect(),
    }
}

fn game_view(choice: &Choice) -> EmulatorGameView {
    let game = &choice.game;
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
        place: choice.place.as_ref().map(PlaceView::from),
        other_name: String::new(),
        last_saved: choice.last_saved,
    }
}

/// The profile of a picked game.
fn new_profile(
    name: String,
    game: &EmulatorGameView,
    executable: Option<&str>,
    save: EmulatorSave,
) -> Profile {
    let mut extra = Map::new();
    extra.insert(GAME_ID.into(), Value::String(game.id.clone()));
    extra.insert(TITLE_ID.into(), Value::String(game.title_id.clone()));
    extra.insert(FOLDER_LABEL.into(), Value::String(game.label.clone()));
    if let Some(exe) = executable {
        extra.insert(EMULATOR_EXECUTABLE.into(), Value::String(exe.to_string()));
    }
    Profile {
        id: ProfileId::random(),
        kind: ProfileKind::Saves(SaveProfile {
            // Chosen for good when the profile is saved.
            backup_folder: FolderName::from_profile_name(&name),
            source: SaveSource::Emulator(save),
            overrides: ss_model::Overrides::default(),
            auto_backup: None,
        }),
        name,
        extra,
    }
}

/// Adds save paths to a profile made earlier; nothing else of it changes.
///
/// The profile was read again from the file: another program may have added
/// the same save meanwhile, and a path in it twice would block its restores.
fn add_paths(profile: &mut Profile, more: Vec<PathBuf>) {
    if let ProfileKind::Saves(saves) = &mut profile.kind
        && let SaveSource::Files { paths } | SaveSource::Emulator(EmulatorSave::Plain { paths, .. }) =
            &mut saves.source
    {
        for path in more {
            let key = same_folder_key(&path);
            if !paths.iter().any(|own| same_folder_key(own) == key) {
                paths.push(path);
            }
        }
    }
}

impl AppService {
    /// The profiles of the picked emulator games, saved at once (3.x
    /// `_add_emulator_profiles`). The name is `<key> - <game name>`, as in
    /// 3.x (`RetroArch`: `<core> - <game name>`); a game whose name is
    /// taken is skipped, not overwritten.
    ///
    /// A game whose saves are in a profile already gets no second one,
    /// whatever the profile is called now. A game whose profile has the
    /// saves of another folder gets a second one, called
    /// [`EmulatorGameView::other_name`]. When that profile has only some
    /// of them (made when the game had one memory card), the others join
    /// it.
    ///
    /// # Errors
    /// An emulator that is not ported, a save folder that does not exist,
    /// outside the sandbox, a game that cannot be a save of the emulator
    /// (a PCSX2 save without its folder name, an xemu title id that is not
    /// 8 characters), or the file cannot be saved.
    #[allow(clippy::too_many_lines)] // One write: check, merge, add, tell.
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
        self.before_change(&store)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;

        let mut new_profiles: Vec<Profile> = Vec::new();
        let mut more_paths: Vec<(ProfileId, Vec<PathBuf>)> = Vec::new();
        let mut skipped = 0;
        let mut already: Vec<String> = Vec::new();
        for game in &request.games {
            // `<key> - <game>`; RetroArch: `<core> - <game>` (3.x).
            let prefix =
                ss_emulators::profile_prefix(&request.key, &game.label, Path::new(&game.save_path));
            let mut name = format!("{prefix} - {}", game.name);
            let paths = std::iter::once(&game.save_path)
                .chain(&game.extra_paths)
                .map(|path| save_path(path));
            let is_taken = |name: &str| {
                store.profiles().find_by_name(name).is_some()
                    || new_profiles.iter().any(|profile| profile.name == name)
            };
            let taken = is_taken(&name);
            let paths = match paths.collect::<Result<Vec<_>, _>>() {
                Ok(paths) => paths,
                // The list is old and the save is gone: nothing to add.
                Err(_) if taken => {
                    skipped += 1;
                    continue;
                }
                Err(error) => return Err(error),
            };
            // Plain files, or one save inside a PCSX2 memory card or the
            // xemu disk (the emulator decides).
            let save = ss_emulators::profile_save(&request.key, &game.title_id, paths)
                .ok_or(ServiceError::InvalidValue("game"))?;
            let all = store.profiles().profiles.iter().chain(&new_profiles);
            match known_saves(all, &request.key, &prefix, &name, &save) {
                Known::Partly { profile, paths }
                    if store.profiles().get(profile).is_some()
                        && !more_paths.iter().any(|(id, _)| *id == profile) =>
                {
                    more_paths.push((profile, paths));
                    continue;
                }
                Known::New if !taken => {}
                // The game has a profile for another of its folders: this
                // one was picked, and is in no backup yet.
                Known::New
                    if !game.other_name.is_empty()
                        && !is_taken(&format!("{prefix} - {}", game.other_name)) =>
                {
                    let other = format!("{prefix} - {}", game.other_name);
                    tracing::info!(
                        "The profile '{name}' has the saves of another folder: the new one is \
                         called '{other}'"
                    );
                    name = other;
                }
                _ => {
                    already.push(name);
                    skipped += 1;
                    continue;
                }
            }
            new_profiles.push(new_profile(name, game, executable, save));
        }
        let added: Vec<String> = new_profiles
            .iter()
            .map(|profile| profile.id.to_string())
            .collect();
        let joined: Vec<JoinedProfile> = more_paths
            .iter()
            .filter_map(|(id, _)| store.profiles().get(*id))
            .map(|profile| JoinedProfile {
                id: profile.id.to_string(),
                name: profile.name.clone(),
            })
            .collect();
        if !new_profiles.is_empty() || !more_paths.is_empty() {
            store.update_profiles(&ZonedDateTime::now(), |profiles| {
                for (id, more) in more_paths {
                    if let Some(profile) = profiles.profiles.iter_mut().find(|p| p.id == id) {
                        add_paths(profile, more);
                    }
                }
                for mut profile in new_profiles {
                    let folder = free_backup_folder(profiles, &profile.name);
                    if let ProfileKind::Saves(saves) = &mut profile.kind {
                        saves.backup_folder = folder;
                    }
                    profiles.profiles.push(profile);
                }
            })?;
        }
        tracing::info!(
            "Emulator {}: {} added, {} left out",
            request.key,
            count(added.len(), "profile"),
            count(skipped, "game")
        );
        if !already.is_empty() {
            tracing::info!(
                "Left out, a profile has these saves or this name: {}",
                already.join(", ")
            );
        }
        for profile in &joined {
            tracing::info!("Emulator: more saves in the profile '{}'", profile.name);
        }
        Ok(EmulatorProfilesAdded {
            added,
            joined,
            skipped,
        })
    }
}
