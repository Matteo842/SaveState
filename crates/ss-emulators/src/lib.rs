//! Emulators: which emulator a dropped file belongs to, where its data
//! lives, and the games with their save folders.
//!
//! Layout:
//! - [`registry`]: every emulator 3.x knows, in the 3.x recognition order,
//!   with the 3.x keywords (deliberate choices, kept identical);
//! - [`probe`]: [`Emulators`], the `ss_sources::drop::EmulatorProbe` used by
//!   the drop flow, and [`Emulators::find_profiles`] for the games found;
//! - [`list`]: the rows the user sees, made of the games found: one per
//!   game and user, never two with the same text;
//! - [`toolbox`]: what every emulator needs, written once (data folders,
//!   config files, save folders, title names, Switch `control.nacp`);
//! - one file per emulator family ([`yuzu`]: yuzu and all its forks;
//!   [`shadps4`]: PS4; [`kyty`]: PS5; [`ppsspp`]: PSP; [`rpcs3`]: PS3;
//!   [`vita3k`]: PS Vita; [`ryujinx`]: Switch; [`citra`]: 3DS, Citra and
//!   Azahar; [`dolphin`]: `GameCube` and Wii; [`cemu`]: Wii U; [`mgba`]:
//!   GBA and Game Boy; [`sameboy`]: Game Boy; [`snes9x`]: SNES; [`pcsx2`]:
//!   PS2; [`xemu`]: Xbox; [`xbased`]: Xbox; [`duckstation`]: PS1; [`xenia`]: Xbox 360, Xenia
//!   and Xenia Canary; [`gopher64`]: Nintendo 64; [`mednafen`]: many
//!   systems; [`desmume`]: Nintendo DS; [`ares`]: many systems;
//!   [`retroarch`]: `RetroArch`, every system; [`flycast`]: Dreamcast,
//!   Naomi, Atomiswave; [`ymir`]: Sega Saturn; [`melonds`]: Nintendo DS),
//!   which says only what is special about that family.

pub mod ares;
pub mod cemu;
pub mod citra;
pub mod desmume;
pub mod dolphin;
pub mod duckstation;
pub mod flycast;
pub mod gopher64;
pub mod kyty;
pub mod list;
pub mod mednafen;
pub mod melonds;
pub mod mgba;
pub mod pcsx2;
pub mod ppsspp;
pub mod probe;
pub mod registry;
pub mod retroarch;
pub mod rpcs3;
pub mod ryujinx;
pub mod sameboy;
pub mod shadps4;
pub mod snes9x;
pub mod toolbox;
pub mod vita3k;
pub mod xbased;
pub mod xemu;
pub mod xenia;
pub mod ymir;
pub mod yuzu;

#[doc(hidden)]
pub mod fixture;

use std::path::{Path, PathBuf};

use ss_model::{EmulatorKey, EmulatorSave};
use ss_sources::py::{Environ, Os};

pub use list::{Place, PlaceKind};
pub use probe::Emulators;
pub use registry::{EMULATORS, EmulatorInfo, UNSUPPORTED_EMULATORS};
pub use toolbox::rom_folder::{RomFolder, RomSaves, Roms};

/// The system the search runs for: which OS rules apply and the
/// environment variables (`APPDATA`, `HOME`, `XDG_*`, ...). Tests and the
/// parity runs give their own; the app uses [`EmuContext::from_process`].
#[derive(Debug, Clone)]
pub struct EmuContext {
    pub os: Os,
    pub environ: Environ,
}

impl EmuContext {
    /// The running system. On Windows the registry values emulators need
    /// are added to the variables (see [`toolbox::win_registry`]).
    pub fn from_process() -> Self {
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut environ = Environ::from_process();
        #[cfg(windows)]
        toolbox::win_registry::read_into(&mut environ);
        Self {
            os: Os::HOST,
            environ,
        }
    }
}

/// One emulator family (or a single emulator). The registry maps each
/// emulator key to the adapter that lists its games.
pub trait EmulatorAdapter: Sync {
    /// The registry key (`yuzu`, `eden`, ...).
    fn key(&self) -> &'static str;
    /// The name shown to the user (`Yuzu`, `Eden`, ...).
    fn display_name(&self) -> &'static str;
    /// The games found. `exe_dir` is the folder of the dropped executable
    /// (or the dropped folder); `None` searches only the standard places.
    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan;

    /// What the profile of one of its games stores, from the game's
    /// `title_id` and its paths as the list gave them (`save_folder`
    /// first). Plain files and folders unless the save lives inside a
    /// container file (PCSX2 memory card, xemu disk image). `None` when
    /// the values cannot be a save of this emulator.
    fn save(&self, title_id: &str, paths: Vec<PathBuf>) -> Option<EmulatorSave> {
        let _ = title_id;
        Some(EmulatorSave::Plain {
            emulator: EmulatorKey::new(self.key()),
            paths,
        })
    }

    /// The start of the profile name of one of its games, before
    /// ` - <game name>` (3.x `_add_emulator_profiles` `profile_prefix`),
    /// from the game's folder label and first path. `None`: the registry
    /// key (`yuzu - Zelda`).
    fn profile_prefix(&self, label: &str, first_path: &Path) -> Option<String> {
        let _ = (label, first_path);
        None
    }

    /// The part of the emulator's game list `game` belongs to, for the
    /// emulators whose list is chosen in two steps (3.x
    /// `retroarch_dialog.py`, `ares_dialog.py`): the core, the console.
    /// `None` (the default): one list.
    fn list_page(&self, game: &EmulatorGame) -> Option<String> {
        let _ = game;
        None
    }

    /// The folder label of its games is the user who saved them (a PS3 or
    /// PS4 user), not a folder to choose from: the saves of two users are
    /// two games in the list, each with its own profile. The saves of one
    /// user in two folders are one game, as for the other emulators.
    fn label_is_user(&self) -> bool {
        false
    }

    /// The user chooses the folder of a game with saves in more than one.
    /// `false` (the default): the list is the only question, and [`list`]
    /// takes the save of this emulator that was written last.
    fn asks_folder(&self) -> bool {
        false
    }

    /// Where the save of `game` is, in words that tell the folders of one
    /// game apart (`games`: all the games found). By default the folder
    /// label, else the emulator's own data folder; [`list`] adds the user or
    /// the folder on the disk when two saves of a game get the same place.
    fn place(&self, game: &EmulatorGame, games: &[EmulatorGame]) -> Place {
        let _ = games;
        if game.folder_label.is_empty() || self.label_is_user() {
            Place::emulator(self.display_name())
        } else {
            Place::from_label(&game.folder_label)
        }
    }

    /// What the emulator writes next to its ROMs, for the emulators that
    /// can keep saves there: then, when nothing is found, the GUI asks the
    /// user for the ROM folder ([`find_in_rom_folder`]). `None` (the
    /// default): the emulator never saves next to the ROMs.
    fn rom_folder_saves(&self) -> Option<RomSaves> {
        None
    }
}

/// True when emulator `key` can write its saves next to the ROMs, so the
/// GUI may ask the user for the ROM folder (see
/// [`EmulatorAdapter::rom_folder_saves`]).
pub fn asks_for_rom_folder(key: &str) -> bool {
    rom_saves_of(key).is_some()
}

fn rom_saves_of(key: &str) -> Option<RomSaves> {
    registry::info(key)?.adapter?.rom_folder_saves()
}

/// The saves of emulator `key` in the ROM folder `folder` the user chose,
/// read within [`toolbox::rom_folder::LIMIT`] (never a folder the user
/// did not choose). `None` for an emulator that never saves next to the
/// ROMs. Reads the disk: call it off the UI thread.
pub fn find_in_rom_folder(key: &str, folder: &Path) -> Option<Vec<EmulatorGame>> {
    let rule = rom_saves_of(key)?;
    let emulator = registry::info(key)?.adapter?.key();
    let read = RomFolder::read(folder);
    let games = toolbox::rom_folder::games(emulator, &read, &rule);
    let files: usize = read.folders().iter().map(|f| f.files.len()).sum();
    tracing::info!(
        "ROM folder {}: {} and {} read, {} with saves{}",
        folder.display(),
        ss_log::count(read.folders().len(), "folder"),
        ss_log::count(files, "file"),
        ss_log::count(games.len(), "game"),
        if read.is_complete() {
            String::new()
        } else {
            format!(
                "; stopped at the limit of {}, the rest was not read",
                ss_log::count(toolbox::rom_folder::LIMIT.entries, "file")
            )
        }
    );
    Some(games)
}

/// The start of the profile name of a game of emulator `key` (see
/// [`EmulatorAdapter::profile_prefix`]): the key unless the emulator
/// names it otherwise (`RetroArch`: the core, `Snes9x - Zelda`).
pub fn profile_prefix(key: &str, label: &str, first_path: &Path) -> String {
    registry::info(key)
        .and_then(|info| info.adapter)
        .and_then(|adapter| adapter.profile_prefix(label, first_path))
        .unwrap_or_else(|| key.to_owned())
}

/// The first step of the game list for `game` (see
/// [`EmulatorAdapter::list_page`]): a `RetroArch` core, an ares console.
pub fn list_page(key: &str, game: &EmulatorGame) -> Option<String> {
    registry::info(key)?.adapter?.list_page(game)
}

/// See [`EmulatorAdapter::label_is_user`].
pub fn label_is_user(key: &str) -> bool {
    registry::info(key)
        .and_then(|info| info.adapter)
        .is_some_and(EmulatorAdapter::label_is_user)
}

/// What the profile of a game of emulator `key` stores (see
/// [`EmulatorAdapter::save`]). `None` for an emulator that is not ported
/// or values that are not a save of it.
pub fn profile_save(key: &str, title_id: &str, paths: Vec<PathBuf>) -> Option<EmulatorSave> {
    if paths.is_empty() {
        return None;
    }
    registry::info(key)?.adapter?.save(title_id, paths)
}

/// What an emulator search gives back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmulatorScan {
    /// The games found (empty: the emulator has no saves here).
    Games(Vec<EmulatorGame>),
    /// The emulator is recognized but not ported to 4.0 yet.
    NotPorted,
    /// The emulator writes the saves next to the ROMs (no saves folder is
    /// set in its settings) and none was found where its settings point:
    /// no game is listed, since 4.0 never looks for ROM folders on its
    /// own. The GUI asks the user for the ROM folder
    /// ([`find_in_rom_folder`]).
    SavesNextToRoms,
}

/// One save of one game, as shown in the emulator game list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmulatorGame {
    /// Registry key of the emulator that was dropped.
    pub emulator: &'static str,
    /// The game's id in the emulator (Switch: 16 hex digits, upper case;
    /// PCSX2: the save folder on the memory card; xemu: the Xbox title id,
    /// 8 hex digits, lower case).
    pub title_id: String,
    /// The game name, without the folder label.
    pub game_name: String,
    /// Which data folder the save comes from (`Yuzu Folder`, ...). The GUI
    /// groups saves of the same game by this label (3.x `label`); 3.x shows
    /// it translated for yuzu and Citron ("Cartella Yuzu"), in English for
    /// the Eden family.
    pub folder_label: String,
    /// The label is part of the shown name (`Zelda (Yuzu Folder)`); false
    /// for the emulator's own folder in the Eden family (Matteo's choice).
    pub label_in_name: bool,
    /// The save folder to back up (or the save file; for PCSX2 and xemu the
    /// memory card or disk image that holds the save).
    pub save_folder: PathBuf,
    /// More folders of the same save, backed up together with
    /// `save_folder` in one profile (PSP and PS3 games keep one folder per
    /// save slot: `ULUS10041DATA00`, `ULUS10041PROFILE00`). Usually empty.
    pub extra_folders: Vec<PathBuf>,
}

impl EmulatorGame {
    /// The name shown in the list (3.x `name`).
    pub fn display_name(&self) -> String {
        if self.label_in_name && !self.folder_label.is_empty() {
            format!("{} ({})", self.game_name, self.folder_label)
        } else {
            self.game_name.clone()
        }
    }

    /// The 3.x `id`: the title id plus the folder label, so the same game
    /// in two folders gives two entries.
    pub fn id(&self) -> String {
        if self.folder_label.is_empty() {
            self.title_id.clone()
        } else {
            format!("{}_{}", self.title_id, self.folder_label.replace(' ', "_"))
        }
    }

    /// What the new profile stores (see [`EmulatorAdapter::save`]): the
    /// save folders as plain files, or the save inside a memory card or
    /// disk image.
    pub fn to_save(&self) -> EmulatorSave {
        let paths: Vec<PathBuf> = self.folders().cloned().collect();
        profile_save(self.emulator, &self.title_id, paths.clone()).unwrap_or_else(|| {
            EmulatorSave::Plain {
                emulator: EmulatorKey::new(self.emulator),
                paths,
            }
        })
    }

    /// The start of its profile name (see [`profile_prefix`]).
    pub fn profile_prefix(&self) -> String {
        profile_prefix(self.emulator, &self.folder_label, &self.save_folder)
    }

    /// Every folder of the save: `save_folder`, then `extra_folders`.
    pub fn folders(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.save_folder).chain(&self.extra_folders)
    }
}
