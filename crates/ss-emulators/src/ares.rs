//! ares (many systems: NES, SNES, Game Boy, GBA, Nintendo 64, Mega Drive,
//! `PlayStation`, PC Engine, Neo Geo, `WonderSwan`, ...).
//!
//! What ares itself does (github.com/ares-emulator/ares, `master` of
//! 2026-12-02, `99a40a4`, read on 2026-12-20):
//! - the settings are `settings.bml` (`desktop-ui/desktop-ui.cpp`,
//!   `locate`): the first that exists of the executable's folder, the user
//!   data folder `<user data>/ares` (Windows `%LOCALAPPDATA%\ares`, Linux
//!   `$XDG_DATA_HOME/ares`, default `~/.local/share/ares`, the Flatpak
//!   `dev.ares.ares` in its own `~/.var/app/.../data/ares`, macOS
//!   `~/Library/Application Support/ares`), the shared data folders
//!   (`%PROGRAMDATA%\ares`, `/usr/share/ares`, ...: never written by ares,
//!   not looked at) and on macOS the `Resources` of `ares.app`. None: ares
//!   creates it next to the executable on Windows, in the user data
//!   folder elsewhere. On macOS the "executable's folder" is the folder of
//!   `ares.app` (`nall/path.cpp`, `program`). A `--settings-file` given on
//!   the command line is not followed;
//! - the file is BML (`toolbox::bml`), read as a whole: a broken file is
//!   ignored and ares runs with its defaults (`Settings::load`). The saves
//!   folder is `Paths/Saves` (`settings.cpp`), chosen in Settings → Paths
//!   → Saves; ares writes it with a final `/`. Empty (the default, shown
//!   as "same as game path"): ares writes every save **next to the ROM**
//!   (`mia/pak/pak.cpp`, `Pak::saveLocation`);
//! - with a saves folder, a save is `<Saves><system>/<ROM name><ext>`:
//!   `<system>` is the name of the system ares gives the game (`mia/medium`,
//!   `saveName`: "Super Famicom", "Game Boy" also for Game Boy Color
//!   games, ...) or of the console itself for its own memory
//!   (`mia/system`: "Mega CD", "Neo Geo Pocket", ...: the file is then
//!   `<system>.<ext>`, shared by all games of that console); the ROM name
//!   is the file name without its last extension (`Location::prefix`). The
//!   value is joined as written: without the final `/` the folder is
//!   `<Saves>Super Famicom` next to it. Save states (`.bs1`..., `.bsu`,
//!   `.blu`, `desktop-ui/program/states.cpp`) and screenshots go in the
//!   same kind of folders.
//!
//! A game in the list is every save file with the same ROM name in one
//! system folder (`Zelda (USA).ram`, `Zelda (USA).rtc`), backed up as plain
//! files. Save states are not saved, as in 3.x. Name: the ROM name cleaned
//! as in 3.x (`sanitize_display_name`), the name 3.x gave the profile (its
//! second step, the game list of one system); when two games get the same
//! name the whole ROM name, then the system after it. Id: the 3.x id
//! `ares_<system>_<rom>`.
//!
//! **Saves next to the ROMs** (no saves folder): ROM folders are never
//! scanned (with melonDS in 3.x that froze the PC; this is being redesigned
//! with Matteo). The answer is [`EmulatorScan::SavesNextToRoms`], and the
//! GUI asks the user to set the saves folder in ares, as 3.x did.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::consoles::Console;
use crate::toolbox::{bml, names, notes, places, rom_folder};
use crate::{EmuContext, EmulatorAdapter, EmulatorGame, EmulatorScan, RomSaves, Roms};

/// The ares adapter of the registry.
pub struct Ares;

pub static ARES: Ares = Ares;

/// The settings file.
pub const SETTINGS: &str = "settings.bml";
/// The Flatpak app id (Flathub).
const FLATPAK_ID: &str = "dev.ares.ares";

/// The folders ares makes in the saves folder: the names of its systems
/// (`mia/medium` `name`/`saveName` and `mia/system` `name`). 3.x had a
/// hand-made list with names ares does not use (`GameBoy`, `Mega32X`) and
/// without some it uses (`Atari 2600`, `Mega CD`, `Nintendo 64DD`,
/// `Arcade`, ...).
pub const SYSTEMS: [&str; 45] = [
    "Arcade",
    "Atari 2600",
    "Atari 5200",
    "BS Memory",
    "ColecoVision",
    "Famicom",
    "Famicom Disk System",
    "Game Boy",
    "Game Boy Advance",
    "Game Boy Color",
    "Game Gear",
    "LaserActive (NEC PAC)",
    "LaserActive (SEGA PAC)",
    "MSX",
    "MSX2",
    "Master System",
    "Mega 32X",
    "Mega CD",
    "Mega CD 32X",
    "Mega Drive",
    "Mega LD",
    "MyVision",
    "Neo Geo",
    "Neo Geo AES",
    "Neo Geo MVS",
    "Neo Geo Pocket",
    "Neo Geo Pocket Color",
    "Nintendo 64",
    "Nintendo 64DD",
    "PC Engine",
    "PC Engine CD",
    "PC Engine LD",
    "PlayStation",
    "Pocket Challenge V2",
    "SC-3000",
    "SG-1000",
    "Saturn",
    "Sufami Turbo",
    "Super Famicom",
    "SuperGrafx",
    "Tape",
    "WonderSwan",
    "WonderSwan Color",
    "ZX Spectrum",
    "ZX Spectrum 128",
];

/// The consoles of [`SYSTEMS`]: a save next to a ROM of another one (a
/// Nintendo DS game), or alone in its folder, is not of ares.
const CONSOLES: [Console; 18] = [
    Console::Arcade,
    Console::Atari,
    Console::ColecoVision,
    Console::GameBoy,
    Console::GameBoyAdvance,
    Console::MasterSystem,
    Console::MegaDrive,
    Console::Msx,
    Console::NeoGeo,
    Console::NeoGeoPocket,
    Console::Nes,
    Console::Nintendo64,
    Console::PcEngine,
    Console::PlayStation,
    Console::Saturn,
    Console::Snes,
    Console::WonderSwan,
    Console::ZxSpectrum,
];

/// The endings of save files, longest first (`.external.eeprom` before
/// `.eeprom`). What ares writes (`mia/medium`, `mia/system`,
/// `desktop-ui/emulator`): cartridge memory `.ram` `.eeprom` `.flash`
/// `.rtc` (SNES also `.iram` `.bsx` `.dram`), Famicom `.external.eeprom`,
/// Nintendo 64 Controller Pak `.pak`, 64DD `.disk`, Famicom Disk System
/// sides `.d1a` `.d1b` `.d2a` `.d2b`, `PlayStation` memory card `.card`,
/// console memory `.bram` `.cram` `.aram`, BS Memory / Neo Geo Pocket /
/// tapes `.sav`, tapes saved by a game `.wav`. Then the ones 3.x took
/// that ares does not write (a file put there by hand or by an old
/// version): `.srm` `.eep` `.fla` `.sra` `.mpk` `.nv` `.bak` `.mcd`
/// `.mcr`. Not saves: the DIP switch settings `.dip` (Arcade, Neo Geo),
/// save states, screenshots.
pub const SAVE_ENDINGS: [&str; 30] = [
    ".external.eeprom",
    ".eeprom",
    ".flash",
    ".card",
    ".bram",
    ".cram",
    ".aram",
    ".disk",
    ".iram",
    ".dram",
    ".ram",
    ".rtc",
    ".bsx",
    ".pak",
    ".d1a",
    ".d1b",
    ".d2a",
    ".d2b",
    ".sav",
    ".wav",
    ".srm",
    ".eep",
    ".fla",
    ".sra",
    ".mpk",
    ".bak",
    ".mcd",
    ".mcr",
    ".nv",
    ".dip",
];

/// How many of [`SAVE_ENDINGS`] are saves (the last one, `.dip`, is
/// listed only so that `Game.dip` is not read as `Game.dip` + nothing).
const SAVES: usize = SAVE_ENDINGS.len() - 1;

/// How many of [`SAVE_ENDINGS`] ares itself writes next to a ROM, without
/// `.wav` (tapes): in a ROM folder only these are read, since a folder of
/// ROMs may hold any `.wav`, `.bak`, ... of other programs.
const WRITTEN_NEXT_TO_ROMS: usize = 19;

/// A save ares writes next to the ROM (`Zelda (USA).ram`).
fn rom_folder_save_stem(name: &str) -> Option<&str> {
    rom_folder::strip_ending(name, &SAVE_ENDINGS[..WRITTEN_NEXT_TO_ROMS])
}

/// The folders `settings.bml` is looked for in, best first (see the
/// module notes; 3.x also looked in `%APPDATA%\ares` and
/// `~/.config/ares`, kept last).
fn settings_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    match ctx.os {
        Os::Windows => {
            out.extend(exe_dir.map(Path::to_path_buf));
            for var in ["LOCALAPPDATA", "APPDATA"] {
                out.extend(
                    ctx.environ
                        .get_non_empty(var)
                        .map(|dir| Path::new(dir).join("ares")),
                );
            }
        }
        Os::Linux => {
            out.extend(exe_dir.map(Path::to_path_buf));
            out.extend(places::xdg_data_home(ctx).map(|p| p.join("ares")));
            out.extend(places::home(ctx).map(|home| {
                home.join(".var")
                    .join("app")
                    .join(FLATPAK_ID)
                    .join("data")
                    .join("ares")
            }));
            out.extend(places::xdg_config_home(ctx).map(|p| p.join("ares")));
        }
        Os::MacOs => {
            // The executable's folder is the one of `ares.app`.
            let bundle = exe_dir.and_then(|dir| {
                dir.ancestors()
                    .find(|a| a.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
            });
            match bundle {
                Some(app) => out.extend(app.parent().map(Path::to_path_buf)),
                None => out.extend(exe_dir.map(Path::to_path_buf)),
            }
            out.extend(
                places::home(ctx)
                    .map(|h| h.join("Library").join("Application Support").join("ares")),
            );
            out.extend(bundle.map(|app| app.join("Contents").join("Resources")));
        }
    }
    out
}

/// The `settings.bml` ares uses: the first that exists.
fn settings_file(exe_dir: Option<&Path>, ctx: &EmuContext) -> Option<PathBuf> {
    settings_dirs(exe_dir, ctx)
        .into_iter()
        .map(|dir| dir.join(SETTINGS))
        .find(|file| file.is_file())
}

/// `Paths/Saves` of a `settings.bml` text; `None` when empty, missing, or
/// the file is not BML (ares then keeps its default: next to the ROMs).
pub fn saves_setting(text: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    bml::parse(text)?
        .get("Paths/Saves")
        .map(|node| node.value.clone())
        .filter(|value| !value.trim().is_empty())
}

/// The folder of `system` for the saves folder `value` as ares joins
/// them (see the module notes). A relative value (written by hand) is
/// relative to the folder ares starts in, the executable's; `None` when
/// that is unknown.
fn system_dir(
    ctx: &EmuContext,
    value: &str,
    exe_dir: Option<&Path>,
    system: &str,
) -> Option<PathBuf> {
    let base = places::path_from_config(ctx, value)
        .or_else(|| exe_dir.map(|dir| places::join_rel(dir, &value.trim().replace('\\', "/"))))?;
    if value.trim_end().ends_with(['/', '\\']) {
        return Some(base.join(system));
    }
    // `C:/Saves` + `Game Boy` is `C:/SavesGame Boy`.
    let mut name = base.file_name()?.to_os_string();
    name.push(system);
    Some(base.with_file_name(name))
}

/// The ROM name of a save file name (`Zelda (USA).ram` → `Zelda (USA)`)
/// and whether it is a save; `None` for other files.
pub fn save_stem(file_name: &str) -> Option<(&str, bool)> {
    let lower = file_name.to_ascii_lowercase();
    SAVE_ENDINGS
        .iter()
        .enumerate()
        .find(|(_, ending)| lower.ends_with(*ending) && lower.len() > ending.len())
        .map(|(index, ending)| (&file_name[..file_name.len() - ending.len()], index < SAVES))
}

/// The save files of one system folder grouped by ROM name, in name
/// order.
fn games_in(dir: &Path) -> BTreeMap<String, Vec<PathBuf>> {
    let mut out: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    ss_log::looking_in(dir);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if let Some((stem, true)) = save_stem(&name)
            && path.is_file()
        {
            out.entry(stem.to_owned()).or_default().push(path);
        }
    }
    for files in out.values_mut() {
        files.sort();
    }
    out
}

/// 3.x `re.sub(pattern, '_', text).lower()`: every character that is not
/// kept becomes `_`.
fn id_part(text: &str, keep: impl Fn(char) -> bool) -> String {
    text.chars()
        .map(|c| if keep(c) { c.to_ascii_lowercase() } else { '_' })
        .collect()
}

/// The 3.x profile id of the game `stem` of `system`.
pub fn game_id(system: &str, stem: &str) -> String {
    let system = id_part(system, |c| c.is_ascii_alphanumeric());
    let game = id_part(stem, |c| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
    });
    format!("ares_{system}_{game}")
}

/// Makes the names of `games` (`(system, stem, game)`) unique: the cleaned
/// ROM name, else the whole ROM name, else the system after it.
fn unique_names(games: &mut [(&str, String, EmulatorGame)]) {
    let count = |games: &[(&str, String, EmulatorGame)]| {
        let mut count: HashMap<String, usize> = HashMap::new();
        for (_, _, game) in games {
            *count.entry(game.game_name.to_lowercase()).or_default() += 1;
        }
        count
    };
    let seen = count(games);
    for (_, stem, game) in games.iter_mut() {
        if seen[&game.game_name.to_lowercase()] > 1 {
            game.game_name.clone_from(stem);
        }
    }
    let seen = count(games);
    for (system, _, game) in games.iter_mut() {
        if seen[&game.game_name.to_lowercase()] > 1 {
            game.game_name = format!("{} ({system})", game.game_name);
        }
    }
}

impl Ares {
    /// The games found for ares.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let value = settings_file(exe_dir, ctx)
            .inspect(|file| notes::settings(file))
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| saves_setting(&String::from_utf8_lossy(&bytes)));
        let Some(value) = value else {
            return EmulatorScan::SavesNextToRoms;
        };
        let mut games: Vec<(&str, String, EmulatorGame)> = Vec::new();
        for system in SYSTEMS {
            let Some(dir) = system_dir(ctx, &value, exe_dir, system) else {
                return EmulatorScan::SavesNextToRoms;
            };
            // One folder per console: only those that exist are told.
            if dir.is_dir() {
                notes::looked(&dir, true);
            }
            for (stem, files) in games_in(&dir) {
                let mut files = files.into_iter();
                let game = EmulatorGame {
                    emulator: ARES.key(),
                    title_id: game_id(system, &stem),
                    game_name: names::sanitize_display_name(&stem),
                    folder_label: String::new(),
                    label_in_name: false,
                    save_folder: files.next().unwrap_or_default(),
                    extra_folders: files.collect(),
                };
                games.push((system, stem, game));
            }
        }
        unique_names(&mut games);
        let mut games: Vec<EmulatorGame> = games.into_iter().map(|(_, _, game)| game).collect();
        games.sort_by(|a, b| {
            (a.game_name.to_lowercase(), &a.title_id)
                .cmp(&(b.game_name.to_lowercase(), &b.title_id))
        });
        EmulatorScan::Games(games)
    }
}

impl EmulatorAdapter for Ares {
    fn key(&self) -> &'static str {
        "ares"
    }

    fn display_name(&self) -> &'static str {
        "ares"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }

    /// The console: the folder of the save. Without a final `/` in the
    /// setting ares names it `<Saves>Super Famicom`, so the system's own
    /// name is shown. Saves next to the ROMs: the ROM folder, usually one
    /// per console.
    fn list_page(&self, game: &EmulatorGame) -> Option<String> {
        let folder = game.save_folder.parent()?.file_name()?.to_string_lossy();
        let system = SYSTEMS
            .iter()
            .filter(|system| {
                folder.ends_with(**system) && game.title_id.starts_with(&game_id(system, ""))
            })
            .max_by_key(|system| system.len());
        Some(system.map_or_else(|| folder.clone().into_owned(), |s| (*s).to_string()))
    }

    /// `<ROM name><ending>` next to the ROM; ares runs ROMs of many
    /// systems: only the saves of the others are left out.
    fn rom_folder_saves(&self) -> Option<RomSaves> {
        Some(RomSaves {
            save_stem: rom_folder_save_stem,
            roms: Roms::Any,
            consoles: &CONSOLES,
            name: names::sanitize_display_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ss_sources::py::Environ;

    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
    }

    fn ctx(os: Os, pairs: &[(&str, &Path)]) -> EmuContext {
        EmuContext {
            os,
            environ: Environ::from_pairs(
                pairs.iter().map(|(k, v)| (*k, v.to_str().expect("utf-8"))),
            ),
        }
    }

    /// A `settings.bml` as ares writes it, with `saves` as the saves folder.
    fn settings(saves: &str) -> Vec<u8> {
        format!(
            "Video\n  Driver: Direct3D 11\nPaths\n  Home\n  Firmware\n  Saves: {saves}\n  Screenshots\n"
        )
        .into_bytes()
    }

    fn found(scan: EmulatorScan) -> Vec<(String, String, Vec<PathBuf>)> {
        let EmulatorScan::Games(games) = scan else {
            panic!("no game list: {scan:?}");
        };
        games
            .into_iter()
            .map(|g| {
                let files = g.folders().cloned().collect();
                (g.game_name, g.title_id, files)
            })
            .collect()
    }

    #[test]
    fn the_console_of_a_game_is_its_save_folder() {
        let page = |folder: &str, title_id: &str| {
            Ares.list_page(&EmulatorGame {
                emulator: "ares",
                title_id: title_id.into(),
                game_name: "x".into(),
                folder_label: String::new(),
                label_in_name: false,
                save_folder: Path::new("saves").join(folder).join("x.ram"),
                extra_folders: Vec::new(),
            })
            .expect("page")
        };
        // A Neo Geo game whose name starts with "Pocket".
        assert_eq!(page("Neo Geo", "ares_neo_geo_pocket_x"), "Neo Geo");
        assert_eq!(
            page("Neo Geo Pocket", "ares_neo_geo_pocket_x"),
            "Neo Geo Pocket"
        );
        assert_eq!(
            page("savesSuper Famicom", "ares_super_famicom_zelda"),
            "Super Famicom"
        );
        // Saves next to the ROMs.
        assert_eq!(page("My SNES ROMs", "Zelda (USA)"), "My SNES ROMs");
    }

    #[test]
    fn save_stems() {
        assert_eq!(save_stem("Zelda (USA).ram"), Some(("Zelda (USA)", true)));
        assert_eq!(save_stem("Mario.external.EEPROM"), Some(("Mario", true)));
        assert_eq!(save_stem("Mega CD.bram"), Some(("Mega CD", true)));
        assert_eq!(save_stem("Metal Slug.dip"), Some(("Metal Slug", false)));
        assert_eq!(save_stem("Zelda (USA).bs1"), None);
        assert_eq!(save_stem("Zelda (USA).bsu"), None);
        assert_eq!(save_stem(".ram"), None);
    }

    #[test]
    fn ids_as_3x() {
        assert_eq!(
            game_id("Super Famicom", "Super Mario World (USA)"),
            "ares_super_famicom_super_mario_world__usa_"
        );
        assert_eq!(
            game_id("SG-1000", "Pokémon v1.1"),
            "ares_sg_1000_pok_mon_v1.1"
        );
    }

    #[test]
    fn saves_setting_as_ares_reads_it() {
        assert_eq!(
            saves_setting(&String::from_utf8(settings("D:/ares/Saves/")).expect("utf-8")),
            Some("D:/ares/Saves/".to_owned())
        );
        assert_eq!(saves_setting("Paths\n  Saves\n"), None);
        assert_eq!(saves_setting("Paths\n  Home\n"), None);
        // `Saves` outside `Paths` is not the setting.
        assert_eq!(saves_setting("Saves: D:/x/\n"), None);
        // A broken file: ares ignores it.
        assert_eq!(saves_setting("Paths\n  Saves: D:/x/\n  ?\n"), None);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn system_folders_joined_as_ares_does() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let c = ctx(Os::Windows, &[]);
        let saves = root.join("Saves");
        let value = format!("{}/", saves.display());
        assert_eq!(
            system_dir(&c, &value, None, "Game Boy"),
            Some(saves.join("Game Boy"))
        );
        // No final `/`: next to it, as ares concatenates.
        let value = saves.display().to_string();
        assert_eq!(
            system_dir(&c, &value, None, "Game Boy"),
            Some(root.join("SavesGame Boy"))
        );
        // Relative: from the executable's folder.
        let exe = root.join("ares");
        assert_eq!(
            system_dir(&c, "saves/", Some(&exe), "MSX"),
            Some(exe.join("saves").join("MSX"))
        );
        assert_eq!(system_dir(&c, "saves/", None, "MSX"), None);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn games_of_the_saves_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("ares-v147");
        let saves = root.join("Saves");
        write(
            &exe.join(SETTINGS),
            &settings(&format!("{}/", saves.display())),
        );
        let gb = saves.join("Game Boy");
        write(&gb.join("Zelda (USA).ram"), b"x");
        write(&gb.join("Zelda (USA).rtc"), b"x");
        write(&gb.join("Zelda (USA).bs1"), b"state");
        write(&saves.join("Super Famicom/Zelda (Europe).ram"), b"x");
        write(&saves.join("Famicom/Tetris.ram"), b"x");
        write(&saves.join("Game Boy/Tetris.ram"), b"x");
        write(&saves.join("Mega CD/Mega CD.bram"), b"x");
        write(&saves.join("Neo Geo/Metal Slug.dip"), b"x");
        write(&saves.join("GameBoy/Old.sav"), b"x");
        write(&saves.join("loose.sav"), b"x");
        let got = found(Ares::find_games(Some(&exe), &ctx(Os::Windows, &[])));
        let names: Vec<&str> = got.iter().map(|(n, _, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "Mega CD",
                "Tetris (Famicom)",
                "Tetris (Game Boy)",
                "Zelda (Europe)",
                "Zelda (USA)"
            ]
        );
        let zelda = &got[4];
        assert_eq!(zelda.1, "ares_game_boy_zelda__usa_");
        assert_eq!(
            zelda.2,
            [gb.join("Zelda (USA).ram"), gb.join("Zelda (USA).rtc")]
        );
    }

    #[test]
    fn no_saves_folder_means_next_to_the_roms() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("ares");
        let local = root.join("local");
        let c = ctx(Os::Windows, &[("LOCALAPPDATA", &local)]);
        // No settings at all: ares' default.
        assert_eq!(
            Ares::find_games(Some(&exe), &c),
            EmulatorScan::SavesNextToRoms
        );
        write(&exe.join(SETTINGS), &settings(""));
        assert_eq!(
            Ares::find_games(Some(&exe), &c),
            EmulatorScan::SavesNextToRoms
        );
        // The settings next to the executable win over the user folder.
        let saves = root.join("Saves");
        write(
            &local.join("ares").join(SETTINGS),
            &settings(&format!("{}/", saves.display())),
        );
        assert_eq!(
            Ares::find_games(Some(&exe), &c),
            EmulatorScan::SavesNextToRoms
        );
        // Only the user folder: its saves folder (no saves yet).
        assert_eq!(
            Ares::find_games(Some(&root.join("other")), &c),
            EmulatorScan::Games(Vec::new())
        );
    }

    #[test]
    fn linux_and_macos_settings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let home = root.join("home");
        let saves = root.join("Saves");
        let text = settings(&format!("{}/", saves.display()));
        write(&saves.join("Nintendo 64/Mario Kart 64 (USA).eeprom"), b"x");
        let linux = ctx(Os::Linux, &[("HOME", &home)]);
        assert_eq!(
            Ares::find_games(None, &linux),
            EmulatorScan::SavesNextToRoms
        );
        write(
            &home.join(".var/app/dev.ares.ares/data/ares").join(SETTINGS),
            &text,
        );
        assert_eq!(found(Ares::find_games(None, &linux)).len(), 1);
        let mac = ctx(Os::MacOs, &[("HOME", &home)]);
        let app = root.join("Applications").join("ares.app");
        let inside = app.join("Contents").join("MacOS");
        assert_eq!(
            Ares::find_games(Some(&inside), &mac),
            EmulatorScan::SavesNextToRoms
        );
        // Next to `ares.app`, not inside it.
        write(&root.join("Applications").join(SETTINGS), &text);
        assert_eq!(found(Ares::find_games(Some(&inside), &mac)).len(), 1);
    }
}
