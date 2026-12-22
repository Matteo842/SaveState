//! melonDS (Nintendo DS).
//!
//! What melonDS itself does (github.com/melonDS-emu/melonDS, `master` at
//! commit `068ef39` of 2026-12-10, read on 2026-12-20; the 0.9.x settings
//! from tag `0.9.5`):
//! - the battery save of a game is `<ROM name without extension>.sav`
//!   (`EmuInstance.cpp`, `getAssetPath`: the folder of `SaveFilePath`, or
//!   the ROM's own folder when it is empty, + the ROM name up to its last
//!   `.` + `.sav`). A ROM inside an archive (`Games.zip|Pokemon.nds`)
//!   saves next to the archive, named after the file inside it; a
//!   `Pokemon.nds.zst` saves as `Pokemon.sav`. A second, third, ...
//!   melonDS window (instance) writes `<name>.sav.2`, `<name>.sav.3`, ...
//!   (`instanceFileSuffix`): kept together with the game's `.sav`;
//! - the settings folder (`main.cpp`, `pathInit`): a `portable` folder
//!   next to the executable (macOS: next to `melonDS.app`) when it exists;
//!   else the executable's folder for the Windows builds (`PORTABLE` is on
//!   by default in `CMakeLists.txt`), else Qt's `ConfigLocation` +
//!   `melonDS`: `%LOCALAPPDATA%\melonDS\melonDS` (Windows builds made
//!   without `PORTABLE`), `$XDG_CONFIG_HOME/melonDS` (default
//!   `~/.config/melonDS`; the Flatpak `net.kuribo64.melonDS` has
//!   `~/.var/app/net.kuribo64.melonDS/config/melonDS`),
//!   `~/Library/Preferences/melonDS` on macOS. 0.9.x used the same folders
//!   (Windows: the executable's folder);
//! - the settings file (`Config.cpp`): `melonDS.toml` (1.0, written by
//!   toml11): `[Instance0] SaveFilePath` (the save folder of the first
//!   window; empty = next to the ROM), root `RecentROM` (array, newest
//!   first, at most 10) and root `LastROMFolder` (the folder of the last
//!   "Open ROM"). Without `melonDS.toml`, 1.0 reads the 0.9.x
//!   `melonDS.ini` (`Key=value` lines, no sections): `SaveFilePath`,
//!   `RecentROM_0` ... `RecentROM_9`, `LastROMFolder`;
//! - a relative `SaveFilePath` is opened from the working folder: here the
//!   executable's folder (where Windows starts a program opened from
//!   Explorer); unknown without an executable.
//!
//! Where 4.0 looks (approved with Matteo on 2026-12-20; the 3.x search
//! guessed ROM folders on every drive and froze the PC):
//! 1. a save folder is set: the `.sav` files of that folder only, not its
//!    sub-folders;
//! 2. else (saves next to the ROMs): for every recent ROM the one file
//!    `<name>.sav` beside it, and the `.sav` files of the last ROM folder
//!    (that folder only);
//! 3. nothing found while the saves go next to the ROMs (also when melonDS
//!    has no settings file yet, its default): [`EmulatorScan::SavesNextToRoms`].
//!
//! No other folder is looked at. Names are cleaned as for the other
//! emulators that name saves after the ROM (mGBA, Snes9x, `DeSmuME`); two
//! saves that would get the same name keep their whole ROM name.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ss_sources::py::Os;

use crate::toolbox::consoles::Console;
use crate::toolbox::{ini::Ini, names, notes, places, rom_folder, rom_saves, saves, toml};
use crate::{EmuContext, EmulatorAdapter, EmulatorScan, RomSaves, Roms};

/// The melonDS adapter of the registry.
pub struct Melonds;

pub static MELONDS: Melonds = Melonds;

/// Flathub id of melonDS.
const FLATPAK_ID: &str = "net.kuribo64.melonDS";
/// The settings file of melonDS 1.0.
const CONFIG_FILE: &str = "melonDS.toml";
/// The settings file of melonDS 0.9.x (read by 1.0 when there is no
/// `melonDS.toml`).
const LEGACY_CONFIG_FILE: &str = "melonDS.ini";
/// The extension of a melonDS battery save.
pub const SAVE_EXTENSION: &str = "sav";
/// melonDS keeps at most 10 recent ROMs (`kMaxRecentROMs`).
const MAX_RECENT_ROMS: usize = 10;
/// melonDS opens at most 16 windows (`kMaxEmuInstances`); window `n`
/// (from 2) writes `<name>.sav.<n>`.
const MAX_INSTANCES: u32 = 16;

/// What one melonDS settings file says about the saves.
#[derive(Debug, Default, PartialEq, Eq)]
struct Settings {
    /// `SaveFilePath` of the first window, when not empty.
    save_dir: Option<String>,
    /// `RecentROM`, newest first, empty entries left out.
    recent_roms: Vec<String>,
    /// `LastROMFolder`, when not empty.
    last_rom_folder: Option<String>,
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty())
}

impl Settings {
    /// The settings in `config_dir`: `melonDS.toml`, else `melonDS.ini`.
    /// `None` when neither exists (melonDS has not saved its settings
    /// there).
    fn read(config_dir: &Path) -> Option<Self> {
        if let Ok(bytes) = std::fs::read(config_dir.join(CONFIG_FILE)) {
            notes::settings(&config_dir.join(CONFIG_FILE));
            return Some(Self::from_toml(&String::from_utf8_lossy(&bytes)));
        }
        Ini::read(&config_dir.join(LEGACY_CONFIG_FILE)).map(|ini| Self::from_ini(&ini))
    }

    fn from_toml(text: &str) -> Self {
        Self {
            save_dir: non_empty(toml::string(text, "Instance0", "SaveFilePath")),
            recent_roms: toml::string_array(text, "", "RecentROM")
                .unwrap_or_default()
                .into_iter()
                .take(MAX_RECENT_ROMS)
                .filter(|rom| !rom.trim().is_empty())
                .collect(),
            last_rom_folder: non_empty(toml::string(text, "", "LastROMFolder")),
        }
    }

    fn from_ini(ini: &Ini) -> Self {
        let get = |key: &str| non_empty(ini.get("", key).map(str::to_owned));
        Self {
            save_dir: get("SaveFilePath"),
            recent_roms: (0..MAX_RECENT_ROMS)
                .filter_map(|index| get(&format!("RecentROM_{index}")))
                .collect(),
            last_rom_folder: get("LastROMFolder"),
        }
    }
}

/// The settings folders melonDS may use, in its own order (see the module
/// notes).
fn config_dirs(exe_dir: Option<&Path>, ctx: &EmuContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = exe_dir {
        out.push(dir.join("portable"));
        // A dropped `melonDS.app`: its `portable` folder is beside it.
        if dir.extension().is_some_and(|ext| ext == "app")
            && let Some(parent) = dir.parent()
        {
            out.push(parent.join("portable"));
        }
        out.push(dir.to_path_buf());
    }
    match ctx.os {
        Os::Windows => out.extend(
            ctx.environ
                .get_non_empty("LOCALAPPDATA")
                .map(|local| Path::new(local).join("melonDS").join("melonDS")),
        ),
        Os::Linux => {
            out.extend(places::xdg_config_home(ctx).map(|p| p.join("melonDS")));
            out.extend(places::home(ctx).map(|h| {
                h.join(".var")
                    .join("app")
                    .join(FLATPAK_ID)
                    .join("config")
                    .join("melonDS")
            }));
        }
        Os::MacOs => out.extend(
            places::home(ctx).map(|h| h.join("Library").join("Preferences").join("melonDS")),
        ),
    }
    out
}

/// The save folder of a `SaveFilePath` value: an absolute path as it is,
/// a relative one from the executable's folder (see the module notes).
/// `None` when the folder cannot be known.
fn save_dir_of(value: &str, exe_dir: Option<&Path>, ctx: &EmuContext) -> Option<PathBuf> {
    let value = value.trim();
    if let Some(path) = places::path_from_config(ctx, value) {
        return Some(path);
    }
    // Rooted without a drive (`\Saves`) or `~`: not relative to the
    // executable.
    if value.starts_with(['/', '\\', '~']) {
        return None;
    }
    Some(places::join_rel(exe_dir?, &value.replace('\\', "/")))
}

/// The one save melonDS writes for the recent ROM `rom` (`path`, or
/// `archive|file inside`): `<name>.sav` beside the ROM or the archive.
fn save_beside_rom(rom: &str, ctx: &EmuContext) -> Option<PathBuf> {
    let (file, inner) = match rom.split_once('|') {
        Some((archive, inner)) => (archive, Some(inner)),
        None => (rom, None),
    };
    let path = places::path_from_config(ctx, file)?;
    let folder = path.parent()?;
    let name = if let Some(inner) = inner {
        inner.rsplit(['/', '\\']).next().unwrap_or(inner).to_owned()
    } else {
        let name = path.file_name()?.to_string_lossy().into_owned();
        match name.strip_suffix(".zst") {
            Some(rest) if !rest.is_empty() => rest.to_owned(),
            _ => name,
        }
    };
    let stem = name.rfind('.').map_or(name.as_str(), |dot| &name[..dot]);
    (!stem.is_empty()).then(|| folder.join(format!("{stem}.{SAVE_EXTENSION}")))
}

/// The saves of the other melonDS windows beside `save`: `<save>.2` to
/// `<save>.16`, those that exist.
fn instance_saves(save: &Path) -> Vec<PathBuf> {
    (2..=MAX_INSTANCES)
        .map(|n| {
            let mut name = OsString::from(save.as_os_str());
            name.push(format!(".{n}"));
            PathBuf::from(name)
        })
        .filter(|path| path.is_file())
        .collect()
}

/// The ROMs melonDS opens (`EmuInstance.cpp` and the archives it reads
/// with libarchive; `.zst` packed ROMs).
const ROMS: [&str; 10] = [
    "nds", "dsi", "srl", "ids", "nds.zst", "dsi.zst", "zip", "7z", "rar", "tar",
];

/// `<name>.sav`, and the saves of the other windows `<name>.sav.2` to
/// `<name>.sav.16` (kept with the game's `.sav`).
fn save_stem(name: &str) -> Option<&str> {
    if let Some(stem) = rom_folder::strip_ending(name, &[".sav"]) {
        return Some(stem);
    }
    let (rest, number) = name.rsplit_once('.')?;
    let n: u32 = number.parse().ok()?;
    if !(2..=MAX_INSTANCES).contains(&n) || number.starts_with('0') {
        return None;
    }
    rom_folder::strip_ending(rest, &[".sav"])
}

impl Melonds {
    /// The games found for melonDS.
    pub fn find_games(exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        let mut files: Vec<PathBuf> = Vec::new();
        let mut any_settings = false;
        let mut next_to_roms = false;
        for config_dir in places::existing(config_dirs(exe_dir, ctx)) {
            let Some(settings) = Settings::read(&config_dir) else {
                continue;
            };
            any_settings = true;
            if let Some(value) = &settings.save_dir {
                // A save folder is set: melonDS writes every save there.
                if let Some(folder) = save_dir_of(value, exe_dir, ctx) {
                    notes::looked(&folder, folder.is_dir());
                    files.extend(saves::files_with_extensions(&folder, &[SAVE_EXTENSION]));
                }
                continue;
            }
            next_to_roms = true;
            files.extend(
                settings
                    .recent_roms
                    .iter()
                    .filter_map(|rom| save_beside_rom(rom, ctx))
                    .filter(|save| save.is_file()),
            );
            if let Some(folder) = settings
                .last_rom_folder
                .as_deref()
                .and_then(|value| places::path_from_config(ctx, value))
            {
                notes::looked(&folder, folder.is_dir());
                files.extend(saves::files_with_extensions(&folder, &[SAVE_EXTENSION]));
            }
        }
        let scan = rom_saves::games(MELONDS.key(), files, names::sanitize_display_name);
        let EmulatorScan::Games(mut games) = scan else {
            return scan;
        };
        if games.is_empty() && (next_to_roms || !any_settings) {
            return EmulatorScan::SavesNextToRoms;
        }
        rom_saves::keep_rom_name_on_clash(&mut games);
        for game in &mut games {
            let extra = instance_saves(&game.save_folder);
            game.extra_folders.extend(extra);
        }
        EmulatorScan::Games(games)
    }
}

impl EmulatorAdapter for Melonds {
    fn key(&self) -> &'static str {
        "melonds"
    }

    fn display_name(&self) -> &'static str {
        "melonDS"
    }

    fn find(&self, exe_dir: Option<&Path>, ctx: &EmuContext) -> EmulatorScan {
        Self::find_games(exe_dir, ctx)
    }

    /// `<ROM name>.sav` next to the ROM (see the module notes).
    fn rom_folder_saves(&self) -> Option<RomSaves> {
        Some(RomSaves {
            save_stem,
            roms: Roms::Extensions(&ROMS),
            consoles: &[Console::NintendoDs],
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

    fn fwd(path: &Path) -> String {
        path.to_str().expect("utf-8").replace('\\', "/")
    }

    fn windows(root: &Path) -> EmuContext {
        EmuContext {
            os: Os::Windows,
            environ: Environ::from_pairs([
                (
                    "LOCALAPPDATA",
                    root.join("localappdata").to_str().expect("utf-8"),
                ),
                ("USERPROFILE", root.join("home").to_str().expect("utf-8")),
            ]),
        }
    }

    /// `(title id, name, files)` of every game.
    fn shown(scan: &EmulatorScan) -> Vec<(String, String, Vec<PathBuf>)> {
        let EmulatorScan::Games(games) = scan else {
            panic!("no games: {scan:?}");
        };
        games
            .iter()
            .map(|g| {
                (
                    g.title_id.clone(),
                    g.game_name.clone(),
                    g.folders().cloned().collect(),
                )
            })
            .collect()
    }

    #[test]
    fn settings_of_toml_and_legacy_ini() {
        let toml_text = "LastROMFolder = \"D:/DS\"\nRecentROM = [\n    \"D:/DS/a.nds\",\n    \
                         \"\",\n    \"D:/DS/b.zip|b.nds\",\n]\n\n[Instance0]\nSaveFilePath = \"\"\n\
                         \n[Instance1]\nSaveFilePath = \"E:/Saves\"\n";
        assert_eq!(
            Settings::from_toml(toml_text),
            Settings {
                save_dir: None,
                recent_roms: vec!["D:/DS/a.nds".into(), "D:/DS/b.zip|b.nds".into()],
                last_rom_folder: Some("D:/DS".into()),
            }
        );
        let ini = Ini::parse(
            "SaveFilePath=E:\\Saves\r\nRecentROM_0=D:\\DS\\a.nds\r\nRecentROM_1=\r\n\
             RecentROM_2=D:\\DS\\c.nds\r\nLastROMFolder=D:\\DS\r\n",
        );
        assert_eq!(
            Settings::from_ini(&ini),
            Settings {
                save_dir: Some(r"E:\Saves".into()),
                recent_roms: vec![r"D:\DS\a.nds".into(), r"D:\DS\c.nds".into()],
                last_rom_folder: Some(r"D:\DS".into()),
            }
        );
        // `melonDS.toml` wins over `melonDS.ini` (1.0 reads the old file
        // only when the new one is missing).
        let tmp = tempfile::tempdir().expect("tempdir");
        write(
            &tmp.path().join(LEGACY_CONFIG_FILE),
            "SaveFilePath=E:\\Old\n",
        );
        assert_eq!(
            Settings::read(tmp.path()).and_then(|s| s.save_dir),
            Some(r"E:\Old".into())
        );
        write(
            &tmp.path().join(CONFIG_FILE),
            "[Instance0]\nSaveFilePath = \"\"\n",
        );
        assert_eq!(Settings::read(tmp.path()), Some(Settings::default()));
        assert_eq!(Settings::read(&tmp.path().join("missing")), None);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn save_names_beside_recent_roms() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let ds = tmp.path().join("DS");
        let ds_fwd = fwd(&ds);
        let save = |rom: &str| save_beside_rom(&rom.replace("{DS}", &ds_fwd), &ctx);
        assert_eq!(
            save("{DS}/Pokemon Platinum (USA).nds"),
            Some(ds.join("Pokemon Platinum (USA).sav"))
        );
        // Inside an archive: next to the archive, named after the file
        // inside it.
        assert_eq!(
            save("{DS}/Pokemon.zip|roms/Pokemon Black (USA).nds"),
            Some(ds.join("Pokemon Black (USA).sav"))
        );
        // Zstandard: `.zst`, then the extension, removed.
        assert_eq!(save("{DS}/Zelda.nds.zst"), Some(ds.join("Zelda.sav")));
        // Only the last extension goes; no extension: the whole name.
        assert_eq!(save("{DS}/Game.v1.1.nds"), Some(ds.join("Game.v1.1.sav")));
        assert_eq!(save("{DS}/Homebrew"), Some(ds.join("Homebrew.sav")));
        // A relative path (from the command line): unknown folder.
        assert_eq!(save("roms/Game.nds"), None);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn save_folder_absolute_or_relative_to_the_executable() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ctx = windows(tmp.path());
        let exe = tmp.path().join("melonDS");
        let abs = tmp.path().join("Saves");
        assert_eq!(save_dir_of(&fwd(&abs), Some(&exe), &ctx), Some(abs.clone()));
        assert_eq!(save_dir_of(&fwd(&abs), None, &ctx), Some(abs));
        assert_eq!(
            save_dir_of(r"saves\nds", Some(&exe), &ctx),
            Some(exe.join("saves").join("nds"))
        );
        assert_eq!(save_dir_of("saves", None, &ctx), None);
        assert_eq!(save_dir_of(r"\Saves", Some(&exe), &ctx), None);
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn save_folder_set_reads_only_that_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("melonDS");
        let saves = root.join("saves");
        let roms = root.join("roms");
        write(
            &exe.join(CONFIG_FILE),
            &format!(
                "LastROMFolder = \"{}\"\nRecentROM = [\"{}/Kirby (USA).nds\"]\n\n\
                 [Instance0]\nSaveFilePath = \"{}\"\n",
                fwd(&roms),
                fwd(&roms),
                fwd(&saves)
            ),
        );
        write(&saves.join("Mario Kart DS (USA).sav"), "x");
        write(&saves.join("old/Tetris DS (USA).sav"), "x");
        write(&roms.join("Kirby (USA).nds"), "x");
        write(&roms.join("Kirby (USA).sav"), "x");
        let scan = Melonds::find_games(Some(&exe), &windows(root));
        assert_eq!(
            shown(&scan),
            [(
                "Mario Kart DS (USA)".to_owned(),
                "Mario Kart DS".to_owned(),
                vec![saves.join("Mario Kart DS (USA).sav")]
            )]
        );
        // The folder is set but empty: no games, not "next to the ROMs".
        fs::remove_file(saves.join("Mario Kart DS (USA).sav")).expect("rm");
        assert_eq!(
            Melonds::find_games(Some(&exe), &windows(root)),
            EmulatorScan::Games(Vec::new())
        );
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
    fn next_to_roms_recent_roms_last_folder_and_instances() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let exe = root.join("melonDS");
        let ctx = windows(root);
        // No settings file: melonDS's default, next to the ROMs.
        assert_eq!(
            Melonds::find_games(Some(&exe), &ctx),
            EmulatorScan::SavesNextToRoms
        );
        let recent = root.join("recent");
        let last = root.join("last");
        write(
            &root.join("localappdata/melonDS/melonDS").join(CONFIG_FILE),
            &format!(
                "LastROMFolder = \"{}\"\nRecentROM = [\"{}/Pokemon Platinum (USA).nds\", \
                 \"{}/Pokemon Platinum (Europe).nds\"]\n",
                fwd(&last),
                fwd(&recent),
                fwd(&recent)
            ),
        );
        // Recent ROMs whose saves do not exist yet, empty last folder.
        assert_eq!(
            Melonds::find_games(Some(&exe), &ctx),
            EmulatorScan::SavesNextToRoms
        );
        write(&recent.join("Pokemon Platinum (USA).sav"), "x");
        write(&recent.join("Pokemon Platinum (USA).sav.2"), "x");
        write(&recent.join("Pokemon Platinum (Europe).sav"), "x");
        // Not a recent ROM, not the last folder: not looked at.
        write(&recent.join("Other (USA).sav"), "x");
        write(&last.join("Chrono Trigger (USA).sav"), "x");
        write(&last.join("sub/Deep (USA).sav"), "x");
        let scan = Melonds::find_games(Some(&exe), &ctx);
        assert_eq!(
            shown(&scan),
            [
                (
                    "Pokemon Platinum (USA)".to_owned(),
                    "Pokemon Platinum (USA)".to_owned(),
                    vec![
                        recent.join("Pokemon Platinum (USA).sav"),
                        recent.join("Pokemon Platinum (USA).sav.2"),
                    ]
                ),
                (
                    "Pokemon Platinum (Europe)".to_owned(),
                    "Pokemon Platinum (Europe)".to_owned(),
                    vec![recent.join("Pokemon Platinum (Europe).sav")]
                ),
                (
                    "Chrono Trigger (USA)".to_owned(),
                    "Chrono Trigger".to_owned(),
                    vec![last.join("Chrono Trigger (USA).sav")]
                ),
            ]
        );
    }

    #[test]
    fn linux_and_macos_settings_folders() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().join("home");
        let roms = tmp.path().join("roms");
        let settings = format!("LastROMFolder = \"{}\"\n", fwd(&roms));
        write(&roms.join("Picross DS (Europe).sav"), "x");
        let home_text = home.to_str().expect("utf-8");
        let linux = EmuContext {
            os: Os::Linux,
            environ: Environ::from_pairs([("HOME", home_text)]),
        };
        let macos = EmuContext {
            os: Os::MacOs,
            environ: Environ::from_pairs([("HOME", home_text)]),
        };
        for (ctx, folder) in [
            (&linux, ".config/melonDS"),
            (&linux, ".var/app/net.kuribo64.melonDS/config/melonDS"),
            (&macos, "Library/Preferences/melonDS"),
        ] {
            let config = home.join(folder).join(CONFIG_FILE);
            write(&config, &settings);
            let names: Vec<String> = shown(&Melonds::find_games(None, ctx))
                .into_iter()
                .map(|(_, name, _)| name)
                .collect();
            assert_eq!(names, ["Picross DS"], "{folder}");
            fs::remove_file(&config).expect("rm");
        }
        // The `portable` folder next to the executable (or `melonDS.app`).
        let app = tmp.path().join("Apps/melonDS.app");
        write(
            &tmp.path().join("Apps/portable").join(CONFIG_FILE),
            &settings,
        );
        assert_eq!(shown(&Melonds::find_games(Some(&app), &macos)).len(), 1);
    }
}
