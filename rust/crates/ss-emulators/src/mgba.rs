//! mGBA (Game Boy Advance, Game Boy).
//!
//! mGBA writes a battery save next to the ROM (`Pokemon Emerald.gba` →
//! `Pokemon Emerald.sav`), or in the save folder chosen in its settings.
//! Where it keeps its settings (`src/core/config.c`,
//! `mCoreConfigDirectory`): the executable's folder when `portable.ini` is
//! there, else `%APPDATA%\mGBA` (Linux `$XDG_CONFIG_HOME/mgba`, default
//! `~/.config/mgba`, also the Flatpak `io.mgba.mGBA`; macOS
//! `~/.config/mgba`, plus 3.x's `~/Library/Application Support/mgba`).
//!
//! In that folder, the folders that hold saves, best first:
//! - `config.ini`, `[ports.qt] savegamePath`: the save folder chosen in
//!   the settings (empty = next to the ROM);
//! - `qt.ini`, `[mru]` `0`, `1`, ...: the recent ROMs (their folders);
//! - `config.ini`, `[ports.qt] lastDirectory`: the folder of the last
//!   "Open ROM" (3.x);
//! - `saves` (3.x default).
//!
//! `config.ini` is written by mGBA's own writer (`key=value`, no escaping,
//! see [`ini`]); `qt.ini` by Qt's `QSettings` ([`QtIni`]). Every `.sav` of
//! those folders is a game (3.x looked in one folder only); a save name
//! found in two folders is listed from the first.

use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::consoles::Console;
use crate::toolbox::ini::Ini;
use crate::toolbox::qt_ini::QtIni;
use crate::toolbox::{names, places, rom_folder, rom_saves, saves};
use crate::{EmuContext, EmulatorAdapter, EmulatorScan, RomSaves, Roms};

/// The mGBA adapter of the registry.
pub struct Mgba;

pub static MGBA: Mgba = Mgba;

/// Flathub id of mGBA.
const FLATPAK_ID: &str = "io.mgba.mGBA";
/// The section of `config.ini` the Qt frontend writes its settings in.
const PORT: &str = "ports.qt";
/// mGBA keeps at most this many recent ROMs (`MRU_LIST_SIZE`); a few more
/// keys are read in case a build keeps more.
const MRU_KEYS: usize = 32;

impl Mgba {
    /// The settings folders mGBA may use, in its own order.
    fn config_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Some(dir) = exe_dir
            && dir.join("portable.ini").is_file()
        {
            out.push(dir.to_path_buf());
        }
        let home = places::home(ctx);
        match ctx.os {
            Os::Windows => out.extend(
                ctx.environ
                    .get_non_empty("APPDATA")
                    .map(|a| PathBuf::from(a).join("mGBA")),
            ),
            Os::Linux => {
                out.extend(places::xdg_config_home(ctx).map(|p| p.join("mgba")));
                out.extend(home.map(|h| {
                    h.join(".var")
                        .join("app")
                        .join(FLATPAK_ID)
                        .join("config")
                        .join("mgba")
                }));
            }
            Os::MacOs => {
                out.extend(places::xdg_config_home(ctx).map(|p| p.join("mgba")));
                out.extend(
                    home.map(|h| h.join("Library").join("Application Support").join("mgba")),
                );
            }
        }
        out
    }

    /// The folders that may hold saves, from the settings in `config_dir`,
    /// best first (see the module notes).
    fn save_dirs(config_dir: &Path, ctx: &EmuContext) -> Vec<PathBuf> {
        let config = Ini::read(&config_dir.join("config.ini")).unwrap_or_default();
        let setting = |key: &str| {
            config
                .get(PORT, key)
                .or_else(|| config.get("", key))
                .and_then(|value| places::path_from_config(ctx, value))
        };
        let mut out = Vec::new();
        out.extend(setting("savegamePath"));
        if let Some(qt) = QtIni::read(&config_dir.join("qt.ini")) {
            for index in 0..MRU_KEYS {
                let Some(rom) = qt.get("mru", &index.to_string()) else {
                    continue;
                };
                out.extend(
                    places::path_from_config(ctx, &rom)
                        .and_then(|rom| rom.parent().map(Path::to_path_buf)),
                );
            }
        }
        out.extend(setting("lastDirectory").and_then(|p| rom_saves::folder_of(&p)));
        out.push(config_dir.join("saves"));
        out
    }

    /// True when the settings in `config_dir` name a save folder (mGBA
    /// then writes every save there, not next to the ROMs).
    fn save_folder_set(config_dir: &Path) -> bool {
        Ini::read(&config_dir.join("config.ini")).is_some_and(|config| {
            config
                .get(PORT, "savegamePath")
                .or_else(|| config.get("", "savegamePath"))
                .is_some_and(|value| !value.trim().is_empty())
        })
    }

    /// The games found for mGBA. None found while the saves go next to
    /// the ROMs (no save folder set): [`EmulatorScan::SavesNextToRoms`].
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let configs = places::existing(Self::config_dirs(exe_dir, ctx));
        let folders = places::existing(
            configs
                .iter()
                .flat_map(|config| Self::save_dirs(config, ctx)),
        );
        let files = folders
            .iter()
            .flat_map(|folder| saves::files_with_extensions(folder, &["sav"]));
        let scan = rom_saves::games(MGBA.key(), files, names::sanitize_display_name);
        match scan {
            EmulatorScan::Games(games)
                if games.is_empty() && !configs.iter().any(|c| Self::save_folder_set(c)) =>
            {
                EmulatorScan::SavesNextToRoms
            }
            scan => scan,
        }
    }
}

/// The ROMs mGBA runs (`src/core/core.c`, `_filters`; plus the archives
/// its builds open).
const ROMS: [&str; 9] = ["gba", "agb", "gb", "gbc", "cgb", "sgb", "mb", "zip", "7z"];

fn save_stem(name: &str) -> Option<&str> {
    rom_folder::strip_ending(name, &[".sav"])
}

impl EmulatorAdapter for Mgba {
    fn key(&self) -> &'static str {
        "mgba"
    }

    fn display_name(&self) -> &'static str {
        "mGBA"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }

    /// `<ROM name>.sav` next to the ROM.
    fn rom_folder_saves(&self) -> Option<RomSaves> {
        Some(RomSaves {
            save_stem,
            roms: Roms::Extensions(&ROMS),
            consoles: &[Console::GameBoy, Console::GameBoyAdvance],
            name: names::sanitize_display_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                ("APPDATA", root.join("appdata").to_str().expect("utf-8")),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    fn shown(scan: &EmulatorScan) -> Vec<(String, String, usize)> {
        let EmulatorScan::Games(games) = scan else {
            panic!("not ported");
        };
        games
            .iter()
            .map(|g| (g.title_id.clone(), g.game_name.clone(), g.folders().count()))
            .collect()
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn saves_from_settings_recent_roms_and_portable() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let config = root.join("appdata").join("mGBA");
        let chosen = root.join("GBA Saves");
        let roms = root.join("roms");
        write(
            &config.join("config.ini"),
            &format!(
                "[ports.qt]\nsavegamePath={}\nlastDirectory={}\n",
                chosen.display(),
                roms.join("Zelda.gba").display()
            ),
        );
        write(
            &config.join("qt.ini"),
            &format!(
                "[mru]\n0={}\n1=Z:/gone/Gone.gba\n",
                roms.join("Kirby.gba")
                    .display()
                    .to_string()
                    .replace('\\', "/")
            ),
        );
        write(
            &chosen.join("Pokemon - Emerald Version (USA, Europe).sav"),
            "a",
        );
        write(&roms.join("Kirby.sav"), "b");
        write(&roms.join("Kirby.gba"), "rom");
        write(&roms.join("Zelda.gba"), "rom");
        // Portable copy: `portable.ini` next to the executable, its own
        // `config.ini` without a save folder (saves next to the ROMs).
        let exe = root.join("emus").join("mGBA");
        write(&exe.join("portable.ini"), "");
        write(&exe.join("saves").join("Metroid_Fusion.sav"), "c");
        let games = shown(&Mgba::find_games(Some(&exe), &windows(root)));
        assert_eq!(
            games,
            [
                ("Metroid_Fusion".into(), "Metroid Fusion".into(), 1),
                (
                    "Pokemon - Emerald Version (USA, Europe)".into(),
                    "Pokemon - Emerald Version".into(),
                    1
                ),
                ("Kirby".into(), "Kirby".into(), 1),
            ]
        );
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn differs_from_3x_save_folder_key_is_savegame_path() {
        // 3.x read `[ports.qt] savedir`, a key mGBA never writes (the save
        // folder is `savegamePath`, `src/core/config.c`), so a chosen save
        // folder was never found; and `configparser` failed on any `%` in
        // a path. 4.0 reads the real key, written as mGBA writes it.
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let chosen = root.join("100% saves");
        write(
            &root.join("appdata").join("mGBA").join("config.ini"),
            &format!("[ports.qt]\nsavegamePath={}\n", chosen.display()),
        );
        write(&chosen.join("Golden Sun.sav"), "a");
        let games = shown(&Mgba::find_games(None, &windows(root)));
        assert_eq!(games, [("Golden Sun".into(), "Golden Sun".into(), 1)]);
    }

    #[test]
    fn nothing_found_next_to_the_roms_asks_for_the_rom_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        // No settings: mGBA saves next to the ROMs.
        assert_eq!(
            Mgba::find_games(None, &windows(root)),
            EmulatorScan::SavesNextToRoms
        );
        // A save folder is set and empty: nothing to ask, no games.
        let chosen = root.join("GBA Saves");
        fs::create_dir_all(&chosen).expect("mkdir");
        write(
            &root.join("appdata").join("mGBA").join("config.ini"),
            &format!("[ports.qt]\nsavegamePath={}\n", chosen.display()),
        );
        assert_eq!(
            Mgba::find_games(None, &windows(root)),
            EmulatorScan::Games(Vec::new())
        );
    }
}
